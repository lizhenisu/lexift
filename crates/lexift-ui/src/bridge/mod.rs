use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use lexift_core::ports::credential::{CredentialAccessPurpose, CredentialSecret};
use lexift_core::{
    AppEvent, AppState,
    domain::{
        geometry::{Point, Rect},
        language::Language,
        runtime_config::HotkeyConfig,
        settings::{Settings, SettingsChange, SettingsFeedback, SettingsField},
    },
};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::{
    AppWindow, PopupCornerMode, PopupLanguageMenuWindow, SettingsToastData, SettingsWindow,
    TranslationPopup, binding, mapper, placement,
};

const POPUP_GAP_PX: i32 = 12;
const WORK_AREA_MARGIN_PX: i32 = 8;
const CREDENTIAL_REVEAL_DURATION: Duration = Duration::from_secs(30);
const SETTINGS_TOAST_SUCCESS_DURATION: Duration = Duration::from_secs(2);
const SETTINGS_TOAST_ERROR_DURATION: Duration = Duration::from_secs(5);
const SETTINGS_DEFAULT_WIDTH: f32 = 820.0;
const SETTINGS_DEFAULT_HEIGHT: f32 = 680.0;
const RESIZE_BACKGROUND_RETRY_INTERVAL: Duration = Duration::from_millis(16);
const RESIZE_BACKGROUND_RETRY_ATTEMPTS: u32 = 20;
const POPUP_DRAG_FALLBACK_DELAY: Duration = Duration::from_millis(16);
const POPUP_SHOW_RETRY_DELAY: Duration = Duration::from_millis(16);
const POPUP_SHOW_TIMEOUT: Duration = Duration::from_secs(1);
const LANGUAGE_MENU_ROW_HEIGHT: f32 = 40.0;
const LANGUAGE_MENU_VISIBLE_ROWS: usize = 10;
const LANGUAGE_MENU_GAP_PX: i32 = 4;
const POPUP_MIN_WIDTH: f32 = 340.0;
const POPUP_MIN_SOURCE_HEIGHT: f32 = 86.0;
const NO_WINDOW_MEMORY_TRIM_DELAY: Duration = Duration::from_secs(120);
mod clipboard_history;
pub(crate) mod image_history;
use clipboard_history::HISTORY;
mod selection_toolbar;
#[cfg(test)]
use selection_toolbar::toolbar_opacity;
use selection_toolbar::{SELECTION_TOOLBAR_REGISTRY, SelectionToolbarRegistry};

thread_local! {
    static POPUP_REGISTRY: RefCell<Option<PopupRegistry>> = const { RefCell::new(None) };
    static IDLE_TRIM_GENERATION: RefCell<IdleTrimGeneration> = RefCell::new(IdleTrimGeneration::default());
    static IDLE_TRIM_CALLBACK: Cell<Option<fn() -> bool>> = const { Cell::new(None) };
}

#[derive(Default)]
struct IdleTrimGeneration(u64);

impl IdleTrimGeneration {
    fn invalidate(&mut self) {
        self.0 = self.0.wrapping_add(1);
    }

    fn schedule(&mut self) -> u64 {
        self.invalidate();
        self.0
    }

    fn is_current(&self, generation: u64) -> bool {
        self.0 == generation
    }
}

pub(crate) fn cancel_idle_memory_trim() {
    IDLE_TRIM_GENERATION.with(|generation| generation.borrow_mut().invalidate());
}

pub(crate) fn schedule_idle_memory_trim() {
    let generation = IDLE_TRIM_GENERATION.with(|current| current.borrow_mut().schedule());
    slint::Timer::single_shot(NO_WINDOW_MEMORY_TRIM_DELAY, move || {
        let current = IDLE_TRIM_GENERATION.with(|current| current.borrow().is_current(generation));
        if !current || has_live_window_instances() {
            return;
        }
        let Some(trim) = IDLE_TRIM_CALLBACK.with(Cell::get) else {
            return;
        };
        if trim() {
            tracing::info!("trimmed resident memory after two minutes without UI windows");
        } else {
            tracing::warn!("could not trim resident memory after no-window idle period");
        }
    });
}

fn has_live_window_instances() -> bool {
    let app_window_exists = APP_WINDOW_REGISTRY.with(|registry| {
        registry
            .borrow()
            .as_ref()
            .is_some_and(|registry| registry.main.is_some() || registry.settings.is_some())
    });
    app_window_exists
        || HISTORY.with(|s| s.borrow().as_ref().is_some_and(|r| r.window.is_some()))
        || crate::ocr::active()
        || ocr_result::active()
        || screenshot_save_preview::active()
        || text_pin::active()
        || pin_manager::active()
        || screenshot_presets::active()
        || crate::annotation::screenshot::custom::active()
        || crate::annotation::is_open()
        || crate::annotation::screenshot::active()
        || crate::pinned_screenshot::active()
        || crate::tray_menu::is_open()
        || crate::annotation::screenshot::delay::active()
        || image_history::active()
        || SELECTION_TOOLBAR_REGISTRY.with(|registry| {
            registry
                .borrow()
                .as_ref()
                .is_some_and(|r| r.window.is_some())
        })
        || POPUP_REGISTRY.with(|registry| {
            registry.borrow().as_ref().is_some_and(|registry| {
                !registry.windows.is_empty() || registry.language_menu.is_some()
            })
        })
}

mod app_window;
pub(crate) mod ocr_result;
mod pin_manager;
pub(crate) mod screenshot_presets;
pub(crate) mod screenshot_save_preview;
pub(crate) mod text_pin;
pub use app_window::WindowRole;
type PrepareAppWindow = Rc<dyn Fn(&slint::Window, WindowRole) -> PassiveWindowPreparation>;

pub struct Ui {
    credential_generation: Arc<AtomicU64>,
    toast_next_id: Arc<AtomicU64>,
    toast_records: Arc<Mutex<Vec<SettingsToastRecord>>>,
    background_mode: Rc<Cell<bool>>,
    activate_user_requested_window: fn(&slint::Window) -> bool,
}

fn install_resize_background(
    configure: &ConfigureResizeBackground,
    window: &slint::Window,
    color: slint::Color,
) -> bool {
    (configure)(window, [color.red(), color.green(), color.blue()])
}

/// Invalidate all software-rendered pixels after Windows finishes a native move or resize.
pub(crate) fn repair_window_paint(window: &slint::Window) {
    let scale = window.scale_factor().max(f32::EPSILON);
    let logical = window.size().to_logical(scale);
    if logical.width <= 0.0 || logical.height <= 0.0 {
        return;
    }
    let mut region = i_slint_core::partial_renderer::DirtyRegion::default();
    region.add_rect(i_slint_core::lengths::LogicalRect::from_size(
        i_slint_core::lengths::LogicalSize::new(logical.width, logical.height),
    ));
    i_slint_core::window::WindowInner::from_pub(window)
        .window_adapter()
        .renderer()
        .mark_dirty_region(region);
    window.request_redraw();
}

fn window_paint_repair<T: ComponentHandle + 'static>(component: &T) -> WindowPaintRepair {
    let weak = component.as_weak();
    Rc::new(move || {
        let Some(component) = weak
            .upgrade()
            .filter(|component| component.window().is_visible())
        else {
            return;
        };
        repair_window_paint(component.window());
    })
}

fn install_app_window_icon<C: ComponentHandle + 'static>(
    component: &C,
    configure: fn(&slint::Window) -> bool,
) {
    if !configure(component.window()) {
        retry_app_window_icon(component.as_weak(), configure, 20);
    }
}

fn retry_app_window_icon<C: ComponentHandle + 'static>(
    component: slint::Weak<C>,
    configure: fn(&slint::Window) -> bool,
    attempts: u8,
) {
    if attempts == 0 {
        tracing::warn!("native application window icon could not be configured");
        return;
    }
    slint::Timer::single_shot(Duration::from_millis(16), move || {
        let Some(component) = component.upgrade() else {
            return;
        };
        if !configure(component.window()) {
            retry_app_window_icon(component.as_weak(), configure, attempts - 1);
        }
    });
}

impl Ui {
    pub fn new(
        initial_state: &AppState,
        prepare_passive_window: fn(&slint::Window) -> PassiveWindowPreparation,
        window_lifecycle: WindowLifecycleCallbacks,
    ) -> Result<Self, slint::PlatformError> {
        crate::annotation::init(prepare_passive_window, window_lifecycle.clone());
        crate::annotation::screenshot::click::set_interval_query(
            window_lifecycle.screenshot_double_click_interval,
        );
        crate::ocr::init(prepare_passive_window, window_lifecycle.clone());
        screenshot_presets::init(
            prepare_passive_window,
            window_lifecycle.clone(),
            initial_state.settings.screenshot_presets.clone(),
        );
        ocr_result::init(prepare_passive_window, window_lifecycle.clone());
        screenshot_save_preview::init(prepare_passive_window, window_lifecycle.clone());
        text_pin::init(prepare_passive_window, window_lifecycle.clone());
        pin_manager::init(prepare_passive_window, window_lifecycle.clone());
        crate::pinned_screenshot::init(prepare_passive_window, window_lifecycle.clone());
        crate::tray_menu::init(prepare_passive_window, window_lifecycle.clone());
        image_history::init(prepare_passive_window, window_lifecycle.clone());
        HISTORY.with(|s| {
            *s.borrow_mut() = Some(clipboard_history::Registry::new(
                prepare_passive_window,
                window_lifecycle.complete_toolbar_show.clone(),
                window_lifecycle.history_dismissal.clone(),
                window_lifecycle.popup_work_area.clone(),
            ));
            if let Some(r) = s.borrow_mut().as_mut() {
                r.begin_resize = window_lifecycle.begin_window_resize.clone();
                r.resize_background = window_lifecycle.configure_resize_background.clone();
                r.configure_corners = window_lifecycle.configure_translation_popup_corners;
                r.paint_repair = window_lifecycle.configure_window_paint_repair.clone();
            }
        });
        SELECTION_TOOLBAR_REGISTRY.with(|registry| {
            *registry.borrow_mut() = Some(SelectionToolbarRegistry {
                window: None,
                selection: None,
                target: None,
                target_current: window_lifecycle.toolbar_target_current.clone(),
                work: None,
                handler: None,
                prepare: prepare_passive_window,
                complete: Rc::clone(&window_lifecycle.complete_toolbar_show),
                dismiss: Rc::clone(&window_lifecycle.set_popup_dismissal),
                work_area: Rc::clone(&window_lifecycle.popup_work_area),
                cursor_position: Rc::clone(&window_lifecycle.toolbar_cursor_position),
                fade_timer: slint::Timer::default(),
                generation: 0,
                core_generation: 0,
                selection_generation: 0,
                history_supported: window_lifecycle.clipboard_history_supported,
            });
        });
        IDLE_TRIM_CALLBACK.with(|callback| {
            callback.set(Some(window_lifecycle.trim_process_working_set));
        });
        cancel_idle_memory_trim();
        let credential_generation = Arc::new(AtomicU64::new(0));
        let toast_next_id = Arc::new(AtomicU64::new(0));
        crate::i18n::select(initial_state.desired_settings.ui_language);
        crate::theme::set_current(initial_state.desired_settings.theme);
        let toast_records = Arc::new(Mutex::new(Vec::new()));
        let background_mode = Rc::new(Cell::new(false));
        APP_WINDOW_REGISTRY.with(|registry| {
            *registry.borrow_mut() = Some(AppWindowRegistry {
                llm_query: window_lifecycle.llm_query.clone(),
                history_supported: window_lifecycle.clipboard_history_supported,
                main: None,
                settings: None,
                configure_resize_background: Rc::clone(
                    &window_lifecycle.configure_resize_background,
                ),
                configure_window_paint_repair: Rc::clone(
                    &window_lifecycle.configure_window_paint_repair,
                ),
                configure_app_window_icon: window_lifecycle.configure_app_window_icon,
                prepare_app_window: Rc::clone(&window_lifecycle.prepare_app_window),
                open_about_link: Rc::clone(&window_lifecycle.open_about_link),
                latest_state: initial_state.clone(),
                main_work_area: window_lifecycle.popup_work_area.clone(),
                main_cursor_position: window_lifecycle.toolbar_cursor_position.clone(),
                handler: None,
                background_mode: Rc::clone(&background_mode),
                credential_generation: Arc::clone(&credential_generation),
                toast_records: Arc::clone(&toast_records),
                main_show_timer: Default::default(),
                settings_show_timer: Default::default(),
                main_close_generation: 0,
                settings_close_generation: 0,
            });
        });
        POPUP_REGISTRY.with(|registry| {
            *registry.borrow_mut() = Some(PopupRegistry {
                language_menu: None,
                language_menu_owner: None,
                language_menu_pending: None,
                language_menu_dismissal_watched: false,
                windows: HashMap::new(),
                states: mapper::popup_states(initial_state)
                    .into_iter()
                    .map(|state| (state.session_id, state))
                    .collect(),
                work_areas: HashMap::new(),
                handler: None,
                dismissal_watches: HashSet::new(),
                drag_scheduler: PopupDragScheduler::default(),
                manual_sizes: HashMap::new(),
                active_resizes: HashMap::new(),
                pending_window_size_syncs: HashSet::new(),
                pending_shows: HashMap::new(),
                next_show_generation: 0,
                prepare_passive_window,
                configure_translation_popup_corners: window_lifecycle
                    .configure_translation_popup_corners,
                configure_resize_background: Rc::clone(
                    &window_lifecycle.configure_resize_background,
                ),
                configure_window_paint_repair: Rc::clone(
                    &window_lifecycle.configure_window_paint_repair,
                ),
                complete_passive_window_show: Rc::clone(
                    &window_lifecycle.complete_passive_window_show,
                ),
                begin_window_drag: window_lifecycle.begin_window_drag,
                begin_window_resize: Rc::clone(&window_lifecycle.begin_window_resize),
                popup_work_area: Rc::clone(&window_lifecycle.popup_work_area),
                set_popup_dismissal: Rc::clone(&window_lifecycle.set_popup_dismissal),
                attach_tool_window: Rc::clone(&window_lifecycle.attach_tool_window),
            });
        });
        Ok(Self {
            credential_generation,
            toast_next_id,
            toast_records,
            background_mode,
            activate_user_requested_window: window_lifecycle.activate_user_requested_window,
        })
    }

    pub fn handle(&self) -> UiHandle {
        UiHandle {
            credential_generation: Arc::clone(&self.credential_generation),
            toast_next_id: Arc::clone(&self.toast_next_id),
            toast_records: Arc::clone(&self.toast_records),
            activate_user_requested_window: self.activate_user_requested_window,
        }
    }

    pub fn on_event(
        &self,
        handler: impl Fn(AppEvent) + 'static,
        _screen_context: impl Fn() -> Option<(Point, Rect)> + 'static,
    ) {
        let handler: Rc<dyn Fn(AppEvent)> = Rc::new(handler);
        crate::tray_menu::set_handler(Rc::clone(&handler));
        screenshot_presets::set_handler(handler.clone());
        text_pin::set_handler(handler.clone());
        pin_manager::set_handler(handler.clone());
        image_history::set_handler(Rc::clone(&handler));
        crate::ocr::set_handler(handler.clone());
        crate::annotation::set_handler(handler.clone());
        APP_WINDOW_REGISTRY.with(|registry| {
            if let Some(registry) = registry.borrow_mut().as_mut() {
                registry.handler = Some(Rc::clone(&handler));
                if let Some(main) = registry.main.as_ref() {
                    wire_main_callbacks(
                        main,
                        Rc::clone(&handler),
                        Rc::clone(&self.background_mode),
                    );
                }
                if let Some(settings) = registry.settings.as_ref() {
                    wire_settings_callbacks(
                        settings,
                        Rc::clone(&handler),
                        Arc::clone(&self.credential_generation),
                        Arc::clone(&self.toast_records),
                    );
                }
            }
        });
        POPUP_REGISTRY.with(|registry| {
            if let Some(registry) = registry.borrow_mut().as_mut() {
                registry.handler = Some(Rc::clone(&handler));
                for popup in registry.windows.values() {
                    wire_popup_close(popup, Rc::clone(&handler));
                    wire_popup_callbacks(popup, Rc::clone(&handler));
                }
            }
        });
        SELECTION_TOOLBAR_REGISTRY.with(|registry| {
            if let Some(registry) = registry.borrow_mut().as_mut() {
                registry.handler = Some(handler.clone());
            }
        });
        HISTORY.with(|s| {
            if let Some(r) = s.borrow_mut().as_mut() {
                r.handler = Some(handler);
            }
        });
    }

    pub fn set_background_mode(&self, enabled: bool) {
        self.background_mode.set(enabled);
    }

    pub fn run(&self, show_main_window: bool) -> Result<(), slint::PlatformError> {
        let result = self.run_event_loop(show_main_window);
        Self::shutdown();
        result
    }

    fn run_event_loop(&self, show_main_window: bool) -> Result<(), slint::PlatformError> {
        if show_main_window {
            cancel_idle_memory_trim();
            APP_WINDOW_REGISTRY.with(|registry| {
                let mut registry = registry.borrow_mut();
                let registry = registry.as_mut().expect("UI registry initialized");
                ensure_main_window(registry)?;
                app_window::schedule(
                    registry,
                    WindowRole::Auxiliary,
                    false,
                    self.activate_user_requested_window,
                    0,
                );
                Ok::<(), slint::PlatformError>(())
            })?;
        }
        slint::run_event_loop_until_quit()
    }

    fn shutdown() {
        // Release bridges on the owning thread before native thread-local teardown.
        // Their callbacks can hold the last references to worker-backed adapters.
        crate::tray_menu::shutdown();
        screenshot_presets::shutdown();
        ocr_result::shutdown();
        screenshot_save_preview::shutdown();
        crate::annotation::screenshot::click::set_interval_query(None);
        pin_manager::shutdown();
        text_pin::shutdown();
        crate::annotation::shutdown();
        crate::pinned_screenshot::shutdown();
        crate::ocr::shutdown();
        crate::screen_interaction::selection::shutdown();
        image_history::shutdown();
        HISTORY.with(|s| {
            s.borrow_mut().take();
        });
        SELECTION_TOOLBAR_REGISTRY.with(|registry| {
            if let Some(mut registry) = registry.borrow_mut().take() {
                registry.close();
            }
        });
        POPUP_REGISTRY.with(|registry| {
            if let Some(mut registry) = registry.borrow_mut().take() {
                registry.close_language_menu(false);
                let windows: Vec<_> = registry
                    .windows
                    .iter()
                    .map(|(session_id, window)| (*session_id, window.clone_strong()))
                    .collect();
                for (session_id, window) in windows {
                    registry.disable_dismissal_watch(session_id, &window);
                }
                for window in registry.windows.drain().map(|(_, window)| window) {
                    reset_popup_transient_ui(&window);
                    let _ = window.hide();
                }
            }
        });
        APP_WINDOW_REGISTRY.with(|registry| {
            if let Some(mut registry) = registry.borrow_mut().take() {
                if let Some(settings) = registry.settings.take() {
                    settings.invoke_reset_settings_view();
                    clear_credential_transient(&settings, &registry.credential_generation);
                    clear_settings_toasts(&settings, &registry.toast_records);
                    let _ = settings.hide();
                }
                if let Some(main) = registry.main.take() {
                    let _ = main.hide();
                }
            }
        });
        cancel_idle_memory_trim();
        IDLE_TRIM_CALLBACK.with(|callback| callback.set(None));
    }
}

#[derive(Clone)]
pub struct UiHandle {
    credential_generation: Arc<AtomicU64>,
    toast_next_id: Arc<AtomicU64>,
    toast_records: Arc<Mutex<Vec<SettingsToastRecord>>>,
    activate_user_requested_window: fn(&slint::Window) -> bool,
}

impl UiHandle {
    pub fn choose_screenshot_save_preview(&self, request: crate::ScreenshotSavePreviewRequest) {
        let _ = slint::invoke_from_event_loop(move || screenshot_save_preview::open(request));
    }

    pub fn update_screenshot_save_preview(
        &self,
        owner: (u64, u64),
        update: crate::ScreenshotSavePreviewUpdate,
    ) {
        let _ =
            slint::invoke_from_event_loop(move || screenshot_save_preview::update(owner, update));
    }

    pub fn open_image_editor(
        &self,
        window: u64,
        editor: u64,
        image: lexift_core::domain::image_history::ImageSnapshot,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            crate::annotation::history_editor::open(window, editor, image)
        });
    }

    pub fn show_history_pin(
        &self,
        key: lexift_core::domain::image_history::workflow::OutputKey,
        image: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        base: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        samples: Arc<lexift_core::ports::screen_capture::ScreenCaptureFrame>,
        document: lexift_core::domain::annotation_export::ExportRequest,
        hidden: bool,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            if let lexift_core::domain::image_history::workflow::OutputKey::Import { operation } =
                key
                && !crate::annotation::image_import::prepare_pin(operation)
            {
                crate::annotation::image_import::emit(
                    lexift_core::domain::image_import::Event::Completed {
                        id: operation,
                        result: Err(lexift_core::Error::new("Imported pin input unavailable")),
                    },
                );
                return;
            }
            crate::pinned_screenshot::show_history_document(
                key, image, base, samples, document, hidden,
            )
        });
    }
    pub fn present_image_history(
        &self,
        rows: Vec<(
            lexift_core::domain::image_history::Entry,
            Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        )>,
    ) {
        let _ = slint::invoke_from_event_loop(move || image_history::present(rows));
    }

    pub fn freeze_screenshot_shortcut(
        &self,
        id: u64,
        trigger: lexift_core::domain::screenshot::ShortcutTrigger,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            let current = APP_WINDOW_REGISTRY.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .is_some_and(|r| r.latest_state.screenshot.shortcut_pending == Some(id))
            });
            if !current {
                return;
            }
            let capture = APP_WINDOW_REGISTRY.with(|slot| {
                let slot = slot.borrow();
                let r = slot.as_ref()?;
                Some((
                    r.settings.as_ref()?.clone_strong(),
                    r.latest_state.registered_hotkeys.screenshot?,
                ))
            });
            if let Some((window, key)) = capture
                && window.invoke_capture_registered_shortcut(key.to_string().into())
            {
                crate::annotation::screenshot::emit(
                    lexift_core::domain::screenshot::ScreenshotEvent::ShortcutUnavailable { id },
                );
                return;
            }
            if crate::pinned_screenshot::capture_idle() {
                crate::annotation::screenshot::freeze_shortcut(id, trigger);
            } else {
                crate::annotation::screenshot::emit(
                    lexift_core::domain::screenshot::ScreenshotEvent::ShortcutUnavailable { id },
                );
            }
        });
    }
    pub fn request_ocr(&self) {
        let _ = slint::invoke_from_event_loop(crate::ocr::request);
    }
    pub fn request_custom_screenshot(&self) {
        let _ = slint::invoke_from_event_loop(|| {
            if !recording_shortcut_captured("Alt+1".into()) {
                crate::annotation::screenshot::custom::open();
            }
        });
    }
    pub fn begin_screenshot_delay(
        &self,
        session: u64,
        delay: std::time::Duration,
        ready: Box<dyn FnOnce(lexift_core::Result<std::time::Instant>) + Send>,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            image_history::close();
            pin_manager::suspend();
            crate::annotation::screenshot::suspend(session);
            crate::annotation::screenshot::delay::begin(session, delay, ready);
        });
    }
    pub fn suspend_screenshot_refresh(
        &self,
        session: u64,
        operation: u64,
        ready: Box<dyn FnOnce(lexift_core::Result<()>) + Send>,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            crate::annotation::screenshot::refresh::suspend_with_ready(session, operation, ready)
        });
    }
    pub fn present_screenshot_refresh(
        &self,
        session: u64,
        operation: u64,
        frames: Arc<Vec<lexift_core::ports::screen_capture::CapturedRegion>>,
        rollback: bool,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            crate::annotation::screenshot::refresh::install(session, operation, frames, rollback)
        });
    }
    pub fn finish_screenshot_refresh(&self, session: u64, operation: u64, success: bool) {
        let _ = slint::invoke_from_event_loop(move || {
            crate::annotation::screenshot::refresh::finish(session, operation, success)
        });
    }
    pub fn suspend_for_screenshot(
        &self,
        session: u64,
        ready: Box<
            dyn FnOnce(lexift_core::Result<Option<lexift_core::domain::geometry::Point>>) + Send,
        >,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            image_history::close();
            pin_manager::suspend();
            crate::annotation::screenshot::delay::finish(session);
            crate::annotation::screenshot::suspend(session);
            ready(crate::annotation::screenshot::suspended_pointer(session));
        });
    }
    pub fn update_screenshot_elements(
        &self,
        result: lexift_core::domain::element_candidate::ElementQueryResult,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            crate::screen_interaction::selection::set_elements(result)
        });
    }
    pub fn reuse_screenshot_region(
        &self,
        session: u64,
        host: u64,
        request: u64,
        bounds: Option<lexift_core::domain::geometry::Rect>,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            crate::screen_interaction::selection::apply_reused_region(
                session, host, request, bounds,
            );
        });
    }
    pub fn restore_screenshot(&self, session: u64) {
        let _ =
            slint::invoke_from_event_loop(move || crate::annotation::screenshot::restore(session));
    }
    pub fn apply_screenshot_history_region(
        &self,
        session: u64,
        bounds: lexift_core::domain::geometry::Rect,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            crate::annotation::screenshot::apply_history_region(session, bounds);
        });
    }
    pub fn long_screenshot(&self, command: lexift_core::domain::long_capture::workflow::Command) {
        let _ = slint::invoke_from_event_loop(move || {
            crate::annotation::screenshot::long::execute(command)
        });
    }
    pub fn screen_recording(&self, command: lexift_core::domain::screenshot::recording::Command) {
        let _ = slint::invoke_from_event_loop(move || {
            crate::annotation::screenshot::recording::execute(command)
        });
    }
    pub fn prepare_mask_editor(
        &self,
        session: u64,
        request: u64,
        result: lexift_core::Result<Arc<lexift_core::ports::screen_capture::ScreenCaptureFrame>>,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            crate::annotation::screenshot::mask_editor_prepared(session, request, result)
        });
    }
    pub fn show_screenshot_capture(
        &self,
        session: u64,
        frames: Arc<Vec<lexift_core::ports::screen_capture::CapturedRegion>>,
        capture: Arc<dyn lexift_core::ports::screen_capture::ScreenCapturePort>,
        windows: Vec<lexift_core::domain::window_candidate::WindowCandidate>,
        raw_frames: Option<Arc<Vec<lexift_core::ports::screen_capture::CapturedRegion>>>,
        history: crate::ScreenshotHistoryView,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(request) = history.transition
                && !crate::annotation::screenshot::prepare_history_show(session, request)
            {
                return;
            }
            crate::annotation::screenshot::show_with_history(
                session,
                frames,
                capture,
                windows,
                raw_frames,
                history.available,
            )
        });
    }
    pub fn window_pin_frame(
        &self,
        source: (u64, u64),
        pull: Box<
            dyn FnOnce() -> Option<Arc<lexift_core::ports::screen_capture::CapturedRegion>> + Send,
        >,
    ) -> bool {
        slint::invoke_from_event_loop(move || {
            if let Some(image) = pull() {
                crate::pinned_screenshot::live_frame(source, image);
            }
        })
        .is_ok()
    }
    pub fn window_pin_ended(
        &self,
        source: (u64, u64),
        reason: lexift_core::domain::pinned_image::live::Failure,
    ) -> bool {
        slint::invoke_from_event_loop(move || crate::pinned_screenshot::live_ended(source, reason))
            .is_ok()
    }
    pub fn window_pin_installed(
        &self,
        id: u64,
        image: lexift_core::domain::image_history::ImageSnapshot,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            crate::pinned_screenshot::live_installed(id, image)
        });
    }
    pub fn show_restored_pin(
        &self,
        pin: lexift_core::domain::pinned_image::ClosedPin,
        request: u64,
        anchor: lexift_core::domain::geometry::Point,
        image: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        base: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        samples: Option<Arc<lexift_core::ports::screen_capture::ScreenCaptureFrame>>,
    ) -> bool {
        slint::invoke_from_event_loop(move || {
            crate::pinned_screenshot::show_restored(pin, request, anchor, image, base, samples);
        })
        .is_ok()
    }
    pub fn close_pinned_image(&self, id: u64) {
        let _ =
            slint::invoke_from_event_loop(move || crate::pinned_screenshot::close_from_core(id));
    }
    pub fn apply_pinned_interaction(
        &self,
        id: u64,
        request: u64,
        policy: lexift_core::domain::pinned_image::interaction::Policy,
    ) -> bool {
        slint::invoke_from_event_loop(move || {
            crate::pinned_screenshot::policy::apply(id, request, policy)
        })
        .is_ok()
    }
    pub fn apply_pinned_visibility(
        &self,
        request: lexift_core::domain::pinned_image::visibility::Request,
    ) -> bool {
        slint::invoke_from_event_loop(move || {
            crate::pinned_screenshot::visibility::apply(request, 0)
        })
        .is_ok()
    }
    pub fn begin_pinned_edit(&self, id: u64, edit: u64) {
        let _ =
            slint::invoke_from_event_loop(move || crate::annotation::pin_editor::begin(id, edit));
    }
    pub fn end_pinned_edit(&self, id: u64, edit: u64) {
        let _ = slint::invoke_from_event_loop(move || crate::annotation::pin_editor::end(id, edit));
    }
    pub fn present_pinned_image(
        &self,
        id: u64,
        revision: u64,
        image: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            crate::pinned_screenshot::present(id, revision, image)
        });
    }
    pub fn show_editable_pinned_screenshot(
        &self,
        session: u64,
        operation: u64,
        image: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        base: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
        samples: Arc<lexift_core::ports::screen_capture::ScreenCaptureFrame>,
        document: lexift_core::domain::annotation_export::ExportRequest,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            crate::pinned_screenshot::show_document(
                session,
                operation,
                image,
                Some((base, samples, document)),
            )
        });
    }
    pub fn show_pinned_screenshot(
        &self,
        session: u64,
        operation: u64,
        image: Arc<lexift_core::ports::screen_capture::CapturedRegion>,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            crate::pinned_screenshot::show(session, operation, image)
        });
    }
    pub fn show_ocr_capture(
        &self,
        generation: u64,
        frames: Arc<Vec<lexift_core::ports::screen_capture::CapturedRegion>>,
    ) {
        let _ = slint::invoke_from_event_loop(move || crate::ocr::show(generation, frames));
    }
    pub fn show_tray_menu(&self, request: lexift_core::ports::tray::TrayMenuRequest) {
        let queued = Instant::now();
        if let Err(error) = slint::invoke_from_event_loop(move || {
            tracing::debug!(
                request_id = request.request_id,
                queue_ms = queued.elapsed().as_millis(),
                "Receive tray menu intent"
            );
            crate::tray_menu::show(request);
        }) {
            tracing::warn!(request_id = request.request_id, %error, "Could not enqueue tray menu intent");
        }
    }

    pub fn toggle_annotation_toolbar(&self) {
        let requested_at = Instant::now();
        let _ = slint::invoke_from_event_loop(move || {
            if crate::annotation::pin_editor::active() {
                crate::annotation::pin_editor::finish_now();
            } else if crate::annotation::screenshot::active() {
                crate::annotation::screenshot::cancel();
            } else if !crate::ocr::screen_busy() {
                crate::annotation::toggle(requested_at);
            }
        });
    }

    pub fn pin_manager(&self, command: lexift_core::domain::pinned_image::manager::Command) {
        let _ = slint::invoke_from_event_loop(move || pin_manager::execute(command));
    }

    pub fn text_pin(
        &self,
        command: lexift_core::domain::text_pin::Command,
        text: Option<Arc<str>>,
    ) {
        let _ = slint::invoke_from_event_loop(move || text_pin::execute(command, text));
    }

    /// Queues state rendering on the Slint event-loop thread.
    pub fn update(&self, state: AppState) {
        let theme = state.desired_settings.theme;
        let toolbar_selection = state.toolbar_selection.clone();
        let toolbar_target = state.toolbar_target;
        let core_generation = state.toolbar_generation;
        let history_state = state.clone();
        let toast_records = Arc::clone(&self.toast_records);
        let _ = slint::invoke_from_event_loop(move || {
            let language_changed = crate::i18n::select(state.desired_settings.ui_language);
            crate::ocr::sync(state.ocr.generation, state.ocr.phase);
            crate::annotation::sync_export(&state.annotation_export);
            crate::annotation::screenshot::sync_window_pin(&state);
            crate::annotation::screenshot::sync(&state.screenshot);
            ocr_result::sync_mask_owner();
            screenshot_save_preview::sync(&state.settings.screenshot_save_paths);
            crate::annotation::screenshot::delay::availability(&state);
            crate::annotation::image_import::sync(&state);
            crate::pinned_screenshot::sync_closed_restore(&state);
            crate::pinned_screenshot::sync_outputs(&state.pinned_images);
            text_pin::sync(&state);
            crate::pinned_screenshot::visibility::sync(&state);
            pin_manager::sync(&state, language_changed);
            let view_state = mapper::view_state(&state);
            let popup_states = mapper::popup_states(&state);
            if language_changed {
                crate::pinned_screenshot::close_menus();
                crate::tray_menu::close(false);
                crate::annotation::refresh_language();
            }
            crate::theme::set_current(theme);
            screenshot_presets::sync(&state);
            image_history::sync(&state);
            crate::annotation::history_editor::sync(state.image_history.editor.clone());
            crate::annotation::editor_ocr::sync(&state);
            apply_window_themes();
            APP_WINDOW_REGISTRY.with(|registry| {
                if let Some(registry) = registry.borrow_mut().as_mut() {
                    if language_changed && let Some(settings) = &registry.settings {
                        settings.invoke_close_settings_menu();
                        settings.invoke_close_app_language_menu();
                        render_settings_toasts(settings, &toast_records);
                    }
                    registry.latest_state = state;
                    if let Some(main) = registry.main.as_ref() {
                        crate::usage_guide::apply(main, &registry.latest_state);
                    }
                    if let Some(settings) = registry.settings.as_ref() {
                        binding::apply_settings(settings, &view_state);
                        crate::ocr::provider::apply_settings(settings, &registry.latest_state);
                    }
                }
            });
            POPUP_REGISTRY.with(|registry| {
                if let Some(registry) = registry.borrow_mut().as_mut() {
                    if language_changed {
                        registry.close_language_menu(false);
                    }
                    registry.update(popup_states);
                }
            });
            SELECTION_TOOLBAR_REGISTRY.with(|registry| {
                if let Some(registry) = registry.borrow_mut().as_mut() {
                    registry.core_generation = core_generation;
                    registry.sync(toolbar_selection, toolbar_target);
                }
            });
            HISTORY.with(|s| {
                if let Some(r) = s.borrow_mut().as_mut() {
                    r.sync(&history_state);
                }
            });
            schedule_idle_memory_trim();
        });
    }

    pub fn show_masked_recognition_result(
        &self,
        identity: (u64, u64),
        text: lexift_core::domain::ocr::ResultText,
        copy: ocr_result::CopyResultText,
    ) {
        let _ = slint::invoke_from_event_loop(move || {
            if crate::annotation::screenshot::masked_recognition_current(identity) {
                ocr_result::show_owned(text, copy, Some(identity));
            }
        });
    }
    pub fn show_recognition_result(
        &self,
        text: lexift_core::domain::ocr::ResultText,
        copy: ocr_result::CopyResultText,
    ) {
        let _ = slint::invoke_from_event_loop(move || ocr_result::show(text, copy));
    }

    pub fn show_pin_copy_failure(&self, point: lexift_core::domain::geometry::Point) {
        let _ = slint::invoke_from_event_loop(move || {
            image_history::show_passive_feedback(point, "Image pinned, but copying failed", true)
        });
    }

    pub fn show_auto_save_failure(&self, point: lexift_core::domain::geometry::Point) {
        let _ = slint::invoke_from_event_loop(move || {
            image_history::show_passive_feedback(
                point,
                "Image copied, but automatic saving failed",
                true,
            )
        });
    }

    pub fn quit(&self) {
        let credential_generation = Arc::clone(&self.credential_generation);
        let toast_records = Arc::clone(&self.toast_records);
        let _ = slint::invoke_from_event_loop(move || {
            APP_WINDOW_REGISTRY.with(|registry| {
                if let Some(settings) = registry.borrow().as_ref().and_then(|r| r.settings.as_ref())
                {
                    clear_credential_transient(settings, &credential_generation);
                    clear_settings_toasts(settings, &toast_records);
                }
            });
            screenshot_presets::close();
            ocr_result::close();
            pin_manager::suspend();
            text_pin::close_all();
            let _ = slint::quit_event_loop();
        });
    }
}

fn apply_window_themes() {
    ocr_result::apply_theme();
    screenshot_save_preview::apply_theme();
    text_pin::apply_theme();
    pin_manager::apply_theme();
    screenshot_presets::apply_theme();
    crate::annotation::screenshot::custom::manager::apply_theme();
    APP_WINDOW_REGISTRY.with(|slot| {
        if let Some(r) = slot.borrow().as_ref() {
            if let Some(w) = &r.main {
                crate::theme::apply(w);
            }
            if let Some(w) = &r.settings {
                crate::theme::apply(w);
            }
        }
    });
    POPUP_REGISTRY.with(|slot| {
        if let Some(r) = slot.borrow().as_ref() {
            for w in r.windows.values() {
                crate::theme::apply(w);
            }
            if let Some(w) = &r.language_menu {
                crate::theme::apply(w);
            }
        }
    });
    SELECTION_TOOLBAR_REGISTRY.with(|slot| {
        if let Some(w) = slot.borrow().as_ref().and_then(|r| r.window.as_ref()) {
            crate::theme::apply(w);
        }
    });
    HISTORY.with(|s| {
        if let Some(w) = s.borrow().as_ref().and_then(|r| r.window.as_ref()) {
            crate::theme::apply(w);
        }
    });
    crate::pinned_screenshot::apply_theme();
    crate::annotation::apply_theme();
    crate::tray_menu::apply_theme();
}

pub(crate) fn dispatch_pointer_input(window: &slint::Window, input: PopupPointerInput) {
    use slint::platform::{PointerEventButton, WindowEvent};
    let scale = window.scale_factor().max(0.1);
    let pos = |x, y| slint::LogicalPosition::new(x / scale, y / scale);
    let event = match input {
        PopupPointerInput::RightPressed { x, y } => WindowEvent::PointerPressed {
            position: pos(x, y),
            button: PointerEventButton::Right,
        },
        PopupPointerInput::RightReleased { x, y } => WindowEvent::PointerReleased {
            position: pos(x, y),
            button: PointerEventButton::Right,
        },
        PopupPointerInput::Moved { x, y } => WindowEvent::PointerMoved {
            position: pos(x, y),
        },
        PopupPointerInput::Exited => WindowEvent::PointerExited,
        PopupPointerInput::LeftPressed { x, y } => WindowEvent::PointerPressed {
            position: pos(x, y),
            button: PointerEventButton::Left,
        },
        PopupPointerInput::LeftReleased { x, y } | PopupPointerInput::LeftCancelled { x, y } => {
            WindowEvent::PointerReleased {
                position: pos(x, y),
                button: PointerEventButton::Left,
            }
        }
        PopupPointerInput::Scrolled {
            x,
            y,
            delta_x,
            delta_y,
            ..
        } => WindowEvent::PointerScrolled {
            position: pos(x, y),
            delta_x: delta_x / scale,
            delta_y: delta_y / scale,
        },
        _ => return,
    };
    let _ = window.dispatch_event_with_result(event);
}

mod callbacks;
use callbacks::*;
pub use callbacks::{
    PassiveWindowPreparation, PopupDismissCause, PopupPointerInput, PopupPointerSink,
    PopupResizeEdge, RecordingWindowRole, ScreenshotFocusReturn, WindowLifecycleCallbacks,
};

mod popup;
use popup::*;

mod settings_window;
use settings_window::*;

mod main_window;
use main_window::*;

mod language_menu;
use language_menu::*;

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use popup::{invalidate_popup_surface_cache, measured_popup_metrics};
#[cfg(test)]
pub(crate) use settings_window::complete_credential_copy;

use app_window::{APP_WINDOW_REGISTRY, AppWindowRegistry};

pub(crate) fn custom_screenshot_presets() -> lexift_core::domain::screenshot_presets::CustomPresets
{
    APP_WINDOW_REGISTRY.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|registry| {
                registry
                    .latest_state
                    .settings
                    .custom_screenshot_presets
                    .clone()
            })
            .unwrap_or_default()
    })
}

pub(crate) fn custom_screenshot_preferences() -> lexift_core::domain::screenshot::CustomPreferences
{
    APP_WINDOW_REGISTRY.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|registry| registry.latest_state.settings.custom_screenshot)
            .unwrap_or_default()
    })
}

/// A registered combination may be consumed by Settings rather than recording.
pub(crate) fn recording_shortcut_captured(key: String) -> bool {
    APP_WINDOW_REGISTRY.with(|s| {
        let slot = s.borrow();
        let Some(w) = slot
            .as_ref()
            .and_then(|r| r.settings.as_ref())
            .map(|w| w.clone_strong())
        else {
            return false;
        };
        let capturing = w.get_hotkey_capturing()
            || w.get_annotation_hotkey_capturing()
            || w.get_ocr_hotkey_capturing()
            || w.get_screenshot_hotkey_capturing()
            || w.get_recording_pause_hotkey_capturing()
            || w.get_recording_finish_hotkey_capturing();
        drop(slot);
        if capturing {
            w.invoke_capture_registered_shortcut(key.into());
        }
        capturing || w.get_settings_menu_open() || w.get_app_language_menu_open()
    })
}
