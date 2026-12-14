#[cfg(target_os = "windows")]
mod ocr;

/// Local OCR capability; the downloaded runtime is loaded only on use.
pub fn local_ocr_port() -> lexift_core::Result<std::sync::Arc<dyn lexift_core::ports::ocr::OcrPort>>
{
    #[cfg(target_os = "windows")]
    {
        Ok(std::sync::Arc::new(ocr::LocalOcr::new()?))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(lexift_core::Error::new(
            "Local OCR is only available on Windows",
        ))
    }
}
pub mod capabilities;
mod credential;

/// Internal native-dialog role, dispatched before application initialization.
/// It creates no tray, hotkeys, configuration, recorder, or Slint event loop.
pub fn run_recording_dialog_host() -> Option<i32> {
    #[cfg(target_os = "windows")]
    {
        windows::screen_recording::save::run_from_args()
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}
#[cfg(feature = "mock")]
mod mock;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

pub use capabilities::PlatformCapabilities;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionGesture {
    Started,
    Completed {
        start: lexift_core::domain::geometry::Point,
        end: lexift_core::domain::geometry::Point,
    },
}

/// Starts the Windows mouse gesture monitor on a dedicated message thread.
pub fn start_selection_monitor(
    handler: std::sync::Arc<dyn Fn(SelectionGesture) + Send + Sync>,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    return windows::selection_monitor::start(std::sync::Arc::new(move |gesture| {
        handler(match gesture {
            windows::selection_monitor::Gesture::Started => SelectionGesture::Started,
            windows::selection_monitor::Gesture::Completed { start, end } => {
                SelectionGesture::Completed { start, end }
            }
        });
    }));
    #[cfg(not(target_os = "windows"))]
    {
        let _ = handler;
        Ok(())
    }
}

pub fn stop_selection_monitor() {
    #[cfg(target_os = "windows")]
    windows::selection_monitor::stop();
}

/// Prefer CPU rendering on a single-screen Intel display, where the GPU resize path is costly.
/// Other configurations keep the graphics renderer for cross-monitor moves.
pub fn prefer_software_renderer() -> bool {
    #[cfg(target_os = "windows")]
    {
        windows::renderer::prefer_software_renderer()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Installs the Windows opaque background fill used by Slint's software renderer.
pub fn configure_resize_background(
    window: &impl raw_window_handle::HasWindowHandle,
    background_color_rgb: [u8; 3],
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::resize_background::install(window, background_color_rgb)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, background_color_rgb);
        Ok(())
    }
}

/// Repaints a software-rendered window after native move or resize completes.
pub fn configure_window_geometry_repair(
    window: &impl raw_window_handle::HasWindowHandle,
    repair: Box<dyn Fn()>,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::resize_background::set_geometry_repair(window, repair)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, repair);
        Ok(())
    }
}

/// Gives ordinary application windows native small and large resource icons.
pub fn configure_app_window_icon(
    window: &impl raw_window_handle::HasWindowHandle,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::app_icon::configure(window)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        Ok(())
    }
}

/// The outer-corner treatment available for the translation popup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupCornerMode {
    /// Windows applies the rounded clip to the native window surface.
    NativeRounded,
    /// Keep the stable opaque HWND surface without drawing a second rounded edge.
    OpaqueSquare,
    /// Let the UI draw and clip its own rounded outer edge.
    SlintRounded,
}

/// Why the existing popup monitor requested dismissal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupDismissCause {
    Escape,
    PointerOutside,
    ForegroundChanged,
}

/// A native pointer event captured from a translation popup tool window.
///
/// Positions and scroll deltas use physical client-area pixels. The UI adapter converts them to
/// its logical coordinate system before dispatching them to the rendering backend.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PopupPointerEvent {
    MiddlePressed {
        x: f32,
        y: f32,
    },
    NativeMoveFinished,
    /// The region host released its first-frame bootstrap after a visible native paint.
    FramePresented,
    /// The first client paint after removing the region bootstrap has completed.
    FeedbackFramePresented,
    RightPressed {
        x: f32,
        y: f32,
    },
    RightReleased {
        x: f32,
        y: f32,
    },
    /// Native capture loss is not a user release; canvases must cancel pending placement.
    LeftCancelled {
        x: f32,
        y: f32,
    },
    Moved {
        x: f32,
        y: f32,
    },
    Exited,
    LeftPressed {
        x: f32,
        y: f32,
    },
    LeftReleased {
        x: f32,
        y: f32,
    },
    Scrolled {
        x: f32,
        y: f32,
        delta_x: f32,
        delta_y: f32,
        /// Message queue time in milliseconds, with a wrapping counter.
        message_ms: u32,
    },
    /// The user continued working outside an unpinned popup.
    DismissRequested {
        cause: PopupDismissCause,
    },
    /// A real non-client top-edge press is about to enter Windows' sizing loop.
    NativeTopResizeRequested,
    /// The native client area changed size, in physical pixels.
    Resized {
        width: f32,
        height: f32,
    },
    /// The native interactive resize loop ended at this client size in physical pixels.
    ResizeFinished {
        width: f32,
        height: f32,
    },
}

/// The edge or corner used to resize a translation popup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupResizeEdge {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

pub type PopupPointerHandler = Box<dyn Fn(PopupPointerEvent) + 'static>;

/// Reports whether a passive tool window has a native handle and is ready to be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PassiveToolWindowPreparation {
    Ready,
    Pending,
}

/// Prevents a passive tool window from activating or appearing in the task switcher.
pub fn configure_passive_tool_window(
    window: &impl raw_window_handle::HasWindowHandle,
) -> lexift_core::Result<PassiveToolWindowPreparation> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::configure_passive(window)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        Ok(PassiveToolWindowPreparation::Ready)
    }
}

/// Platform lifetime guard for default-excluded top-level native windows.
pub fn protect_window_thread() -> lexift_core::Result<Box<dyn std::any::Any>> {
    #[cfg(target_os = "windows")]
    {
        Ok(Box::new(windows::window_shell_policy::ThreadGuard::new()?))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(Box::new(()))
    }
}

#[cfg(target_os = "windows")]
pub fn default_window_attributes(
    attributes: winit::window::WindowAttributes,
) -> winit::window::WindowAttributes {
    use winit::platform::windows::WindowAttributesExtWindows;
    windows::screen_interaction_window::attributes(attributes).with_skip_taskbar(true)
}

/// Capture screen-host creation attributes without leaking them to other views.
#[cfg(target_os = "windows")]
pub fn with_screen_interaction_creation(factory: &mut dyn FnMut()) {
    windows::screen_interaction_window::creation_scope(factory);
}
#[cfg(not(target_os = "windows"))]
pub fn with_screen_interaction_creation(factory: &mut dyn FnMut()) {
    factory();
}
#[cfg(target_os = "windows")]
pub fn prepare_screen_interaction_window(
    window: &winit::window::Window,
    bounds: lexift_core::domain::geometry::Rect,
    frame: Option<&lexift_core::ports::screen_capture::CapturedRegion>,
) -> lexift_core::Result<()> {
    windows::screen_interaction_window::prepare_surface(window, bounds, frame)
}

/// Explicit Shell membership is granted only to the Settings window instance.
#[cfg(target_os = "windows")]
pub fn configure_window_shell_role(
    window: &winit::window::Window,
    settings: bool,
) -> lexift_core::Result<()> {
    use winit::platform::windows::WindowExtWindows;
    windows::popup::configure_shell_role(window, settings)?;
    window.set_skip_taskbar(!settings);
    Ok(())
}
#[cfg(not(target_os = "windows"))]
pub fn configure_window_shell_role(
    _window: &impl raw_window_handle::HasWindowHandle,
    _settings: bool,
) -> lexift_core::Result<()> {
    Ok(())
}

/// Keeps transient menus out of the taskbar and task switcher.
/// Updating Winit's policy also preserves this behavior after Explorer restarts.
#[cfg(target_os = "windows")]
pub fn configure_menu_window(window: &winit::window::Window) -> lexift_core::Result<()> {
    use winit::platform::windows::WindowExtWindows;
    window.set_skip_taskbar(true);
    windows::popup::configure_menu_window(window)
}

/// Menu taskbar exclusion is currently specific to Windows.
#[cfg(not(target_os = "windows"))]
pub fn configure_menu_window(
    _window: &impl raw_window_handle::HasWindowHandle,
) -> lexift_core::Result<()> {
    Ok(())
}

/// Passive hints must never intercept desktop or annotation input.
#[cfg(target_os = "windows")]
pub fn configure_hint_window(window: &winit::window::Window) -> lexift_core::Result<()> {
    windows::popup::configure_hint_input(window)
}
#[cfg(not(target_os = "windows"))]
pub fn configure_hint_window(
    _window: &impl raw_window_handle::HasWindowHandle,
) -> lexift_core::Result<()> {
    Err(lexift_core::Error::new(
        "Passive hints are unavailable on this platform",
    ))
}

/// Native RGBA capture feedback is passive and transparent across process boundaries.
pub fn configure_capture_feedback(
    window: &impl raw_window_handle::HasWindowHandle,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::configure_capture_feedback(window)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        Err(lexift_core::Error::new("Capture feedback is unavailable"))
    }
}

/// View-only roles: live ink is capturable; input and controls never are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingWindowRole {
    Content,
    Interaction,
    Feedback,
    Control,
}

/// Present ink without the alpha-one hit surface used by interactive canvases.
pub fn present_recording_content(
    window: &impl raw_window_handle::HasWindowHandle,
    rgba: &[u8],
    width: u32,
    height: u32,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::present_recording_content(window, rgba, width, height)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, rgba, width, height);
        Err(lexift_core::Error::new("Recording content is unavailable"))
    }
}

pub fn configure_recording_window(
    window: &impl raw_window_handle::HasWindowHandle,
    role: RecordingWindowRole,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        use raw_window_handle::RawWindowHandle;
        let handle = window
            .window_handle()
            .map_err(|e| lexift_core::Error::new(e.to_string()))?;
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return Err(lexift_core::Error::new("Recording requires a Win32 window"));
        };
        windows::recording_window::configure(
            ::windows::Win32::Foundation::HWND(handle.hwnd.get() as *mut _),
            role,
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, role);
        Err(lexift_core::Error::new("Recording windows are unavailable"))
    }
}

/// Lets the annotation canvas pass mouse input to the live desktop in operate mode.
pub fn set_annotation_click_through(
    window: &impl raw_window_handle::HasWindowHandle,
    enabled: bool,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::set_click_through(window, enabled)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, enabled);
        Err(lexift_core::Error::new(
            "Screen annotations are unavailable on this platform",
        ))
    }
}

/// Enables the curved edit cursor on one annotation canvas HWND.
pub fn set_annotation_corner_cursor(
    window: &impl raw_window_handle::HasWindowHandle,
    active: bool,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::annotation_cursor::set(window, active)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, active);
        Err(lexift_core::Error::new(
            "Custom annotation cursors are unavailable on this platform",
        ))
    }
}

/// Window-owned open/closed hand cursor; None releases it.
pub fn set_image_pan_cursor(
    window: &impl raw_window_handle::HasWindowHandle,
    closed: Option<bool>,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::annotation_cursor::set_pan(window, closed)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, closed);
        Err(lexift_core::Error::new("Image pan cursors are unavailable"))
    }
}

/// A centered native brush ring in physical pixels; zero releases the cursor.
pub fn set_annotation_brush_cursor(
    window: &impl raw_window_handle::HasWindowHandle,
    diameter: f32,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::annotation_cursor::set_brush(window, diameter)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, diameter);
        Err(lexift_core::Error::new("Brush cursor is unavailable"))
    }
}

/// Presents a premultiplied RGBA frame on a transparent annotation window.
pub fn present_annotation_frame(
    window: &impl raw_window_handle::HasWindowHandle,
    rgba: &[u8],
    width: u32,
    height: u32,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::present_annotation_frame(window, rgba, width, height)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, rgba, width, height);
        Err(lexift_core::Error::new(
            "Screen annotations are unavailable on this platform",
        ))
    }
}

/// Opaque native identity used to filter Lexift overlay windows from a live magnifier.
pub fn annotation_window_token(
    window: &impl raw_window_handle::HasWindowHandle,
) -> Option<lexift_core::ports::magnifier::WindowToken> {
    #[cfg(target_os = "windows")]
    {
        use raw_window_handle::RawWindowHandle;
        let handle = window.window_handle().ok()?;
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return None;
        };
        Some(lexift_core::ports::magnifier::WindowToken(
            handle.hwnd.get(),
        ))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        None
    }
}

/// Current foreground identity for validating a deferred, user-requested annotation activation.
pub fn annotation_foreground_token() -> Option<lexift_core::ports::magnifier::WindowToken> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::foreground_token()
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Capture a one-shot return to the current external window. The returned
/// action only runs while the supplied replacement window is still foreground.
pub fn screenshot_focus_return(
    source: lexift_core::ports::magnifier::WindowToken,
) -> Option<Box<dyn FnOnce(lexift_core::ports::magnifier::WindowToken)>> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::screenshot_focus_return(source)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = source;
        None
    }
}

/// Windows magnification is kept behind the Core capability interface.
pub fn annotation_magnifier_port()
-> Option<std::sync::Arc<dyn lexift_core::ports::magnifier::MagnifierPort>> {
    #[cfg(target_os = "windows")]
    {
        Some(std::sync::Arc::new(
            windows::annotation_magnifier::WindowsMagnifierPort,
        ))
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Creates a lazy worker for clean, per-window desktop composition.
pub fn annotation_screen_capture_port()
-> Option<std::sync::Arc<dyn lexift_core::ports::screen_capture::ScreenCapturePort>> {
    #[cfg(target_os = "windows")]
    {
        windows::screen_capture::WindowsScreenCapturePort::new()
            .map(|port| std::sync::Arc::new(port) as _)
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Native PNG save dialog and encoding, invoked on a job-owned worker.
pub fn annotation_save_port()
-> Option<std::sync::Arc<dyn lexift_core::ports::annotation_save::ImageFilePort>> {
    #[cfg(target_os = "windows")]
    {
        Some(std::sync::Arc::new(
            windows::annotation_save::WindowsImageFilePort,
        ))
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Native scene renderer. UI selects its backend through this Core capability.
pub fn annotation_render_port()
-> Option<std::sync::Arc<dyn lexift_core::ports::annotation_render::AnnotationRenderPort>> {
    #[cfg(target_os = "windows")]
    {
        windows::annotation_gpu::WindowsAnnotationRenderPort::new()
            .map(|port| std::sync::Arc::new(port) as _)
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Configures the Translation Popup's one outer-corner treatment.
///
/// Windows uses DWM clipping when available and reports an opaque square fallback when it is not.
/// Other platforms continue to use the Slint-rounded surface. Other tool windows do not use this.
pub fn configure_translation_popup_corners(
    window: &impl raw_window_handle::HasWindowHandle,
) -> PopupCornerMode {
    #[cfg(target_os = "windows")]
    {
        match windows::popup::configure_translation_popup_corners(window) {
            Ok(()) => PopupCornerMode::NativeRounded,
            Err(error) => {
                tracing::debug!(%error, "native translation popup corner preference unavailable");
                PopupCornerMode::OpaqueSquare
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        PopupCornerMode::SlintRounded
    }
}

/// Makes a passively shown tool window accept normal activation on the next user click.
///
/// The native style transition itself uses `SWP_NOACTIVATE`, so completing the show does not
/// take focus away from the application where the translation was requested.
pub fn enable_tool_window_interaction(
    window: &impl raw_window_handle::HasWindowHandle,
    pointer_handler: PopupPointerHandler,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::enable_interaction_without_activation(window, pointer_handler)?;
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (window, pointer_handler);
    Ok(())
}

/// Routes pointer clicks to a tool window while keeping the foreground app focused.
pub fn enable_passive_tool_window_interaction(
    window: &impl raw_window_handle::HasWindowHandle,
    pointer_handler: PopupPointerHandler,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    windows::popup::enable_passive_interaction(window, pointer_handler)?;
    #[cfg(not(target_os = "windows"))]
    let _ = (window, pointer_handler);
    Ok(())
}

/// Releases a captured passive toolbar drag when Escape is held.
pub fn cancel_toolbar_drag_on_escape(window: &impl raw_window_handle::HasWindowHandle) -> bool {
    #[cfg(target_os = "windows")]
    {
        windows::popup::cancel_toolbar_drag_on_escape(window)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        false
    }
}

/// Enable Windows mouse-history delivery for the window's next captured stroke.
pub fn set_stroke_motion_history(window: &impl raw_window_handle::HasWindowHandle, enabled: bool) {
    #[cfg(target_os = "windows")]
    windows::popup::enable_motion_history(window, enabled);
    #[cfg(not(target_os = "windows"))]
    let _ = (window, enabled);
}

/// Attaches a tool-window surface to its owning application window.
pub fn attach_tool_window(
    child: &impl raw_window_handle::HasWindowHandle,
    owner: &impl raw_window_handle::HasWindowHandle,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::attach_owner(child, owner)?;
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (child, owner);
    Ok(())
}

/// Controls input to the application window that owns a modal tool window.
pub fn set_modal_parent_enabled(
    window: &impl raw_window_handle::HasWindowHandle,
    enabled: bool,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::set_modal_parent_enabled(window, enabled)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, enabled);
        Err(lexift_core::Error::new(
            "Native modal tool windows unavailable",
        ))
    }
}

/// Enables or disables automatic dismissal for a visible tool-window surface.
///
/// On Windows this watches pointer presses outside the popup and subsequent foreground-window
/// changes without intercepting either input path.
pub fn set_popup_dismissal(
    window: &impl raw_window_handle::HasWindowHandle,
    enabled: bool,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::set_dismissal(window, enabled)?;
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (window, enabled);
    Ok(())
}

/// Restores and activates a top-level window after an explicit user request.
///
/// Passive windows such as the translation popup must not use this function.
pub fn activate_user_requested_window(
    window: &impl raw_window_handle::HasWindowHandle,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::activate_user_requested(window)?;
    }
    #[cfg(not(target_os = "windows"))]
    let _ = window;
    Ok(())
}

/// Queue a native system move for a custom title bar. False means no move was armed;
/// NativeMoveFinished reports completion of the posted operation, including cancellation.
pub fn begin_window_drag(
    window: &impl raw_window_handle::HasWindowHandle,
) -> lexift_core::Result<bool> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::begin_drag(window)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        Ok(false)
    }
}

/// Cancel the supplied auxiliary window's move and owned capture before destruction.
pub fn cancel_window_interaction(
    window: &impl raw_window_handle::HasWindowHandle,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    windows::popup::cancel_interaction(window)?;
    #[cfg(not(target_os = "windows"))]
    let _ = window;
    Ok(())
}

/// Asks Windows to evict this process's resident pages after an extended no-window idle period.
///
/// This only changes the resident working set. It does not decommit private allocations or
/// recreate Slint's backend; per-window renderer resources are released with their windows.
pub fn trim_process_working_set() -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    windows::memory::trim_working_set()?;
    Ok(())
}

/// Prepares platform tracking for a popup's native resize operation.
///
/// The UI backend starts the actual OS resize loop after this returns `true`.
#[cfg(target_os = "windows")]
pub fn prepare_window_resize_tracking(
    window: &impl raw_window_handle::HasWindowHandle,
    edge: PopupResizeEdge,
) -> lexift_core::Result<bool> {
    windows::popup::prepare_resize_tracking(window, edge)
}

/// Cancels prepared platform resize tracking when the UI backend cannot start resizing.
#[cfg(target_os = "windows")]
pub fn cancel_window_resize_tracking(
    window: &impl raw_window_handle::HasWindowHandle,
) -> lexift_core::Result<()> {
    windows::popup::cancel_resize_tracking(window)
}

/// Reports unsupported native popup resizing on non-Windows platforms.
#[cfg(not(target_os = "windows"))]
pub fn prepare_window_resize_tracking(
    _window: &impl raw_window_handle::HasWindowHandle,
    _edge: PopupResizeEdge,
) -> lexift_core::Result<bool> {
    Ok(false)
}

/// Does nothing on platforms that do not prepare native popup resize tracking.
#[cfg(not(target_os = "windows"))]
pub fn cancel_window_resize_tracking(
    _window: &impl raw_window_handle::HasWindowHandle,
) -> lexift_core::Result<()> {
    Ok(())
}

/// Opens a user-requested HTTPS link through the default system browser.
pub fn open_web_link(url: &str) -> lexift_core::Result<()> {
    if !url.starts_with("https://") || url.contains(['\0', '\r', '\n']) {
        return Err(lexift_core::Error::new("Invalid web link"));
    }
    #[cfg(target_os = "windows")]
    return windows::browser::open(url);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = url;
        Err(lexift_core::Error::new(
            "Opening web links is not supported",
        ))
    }
}

/// Independent Windows history capabilities; callers own their lifecycle.
pub fn clipboard_history_capabilities()
-> lexift_core::Result<lexift_core::ports::clipboard_history::HistoryCapabilities> {
    #[cfg(target_os = "windows")]
    return windows::clipboard_history::capabilities();
    #[cfg(not(target_os = "windows"))]
    Err(lexift_core::Error::new(
        "Clipboard history is not supported",
    ))
}

/// Watches outside clicks, foreground changes and Escape for the passive history window.
pub fn set_ocr_selection_dismissal(
    window: &impl raw_window_handle::HasWindowHandle,
    enabled: bool,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::set_ocr_dismissal(window, enabled)?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, enabled);
    }
    Ok(())
}

pub fn set_clipboard_history_dismissal(
    window: &impl raw_window_handle::HasWindowHandle,
    enabled: bool,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::set_history_dismissal(window, enabled)?;
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (window, enabled);
    Ok(())
}

/// Synchronize after a visible live pin's redraw has returned to the event loop.
pub fn confirm_window_pin_presentation(window: &impl raw_window_handle::HasWindowHandle) -> bool {
    #[cfg(target_os = "windows")]
    return windows::popup::required_hwnd(window).is_ok_and(|hwnd| unsafe {
        ::windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd).as_bool()
            && ::windows::Win32::Graphics::Dwm::DwmFlush().is_ok()
            && ::windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd).as_bool()
    });
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        false
    }
}

/// Wait for the same already-prepared refresh canvases to reach the desktop together.
pub fn complete_screenshot_refresh(
    windows: &[lexift_core::ports::magnifier::WindowToken],
    presented: bool,
) -> lexift_core::Result<bool> {
    #[cfg(target_os = "windows")]
    return self::windows::screen_interaction_window::complete_refresh(windows, presented);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (windows, presented);
        Ok(false)
    }
}

/// Keep the current screenshot views above temporarily revealed pins without activating them.
pub fn order_screenshot_refresh_views(
    windows: &[lexift_core::ports::magnifier::WindowToken],
    active: bool,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    return windows::screen_interaction_window::order_refresh_views(windows, active);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (windows, active);
        Err(lexift_core::Error::new("Screenshot refresh failed"))
    }
}

/// Queue the first-frame handoff only after the caller has returned from rendering.
pub fn complete_screen_interaction_frame(
    window: &impl raw_window_handle::HasWindowHandle,
) -> lexift_core::Result<bool> {
    #[cfg(target_os = "windows")]
    return windows::screen_interaction_window::complete(window);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        Ok(false)
    }
}

#[cfg(all(debug_assertions, target_os = "windows"))]
#[doc(hidden)]
pub fn diagnose_pin_hit(
    window: &impl raw_window_handle::HasWindowHandle,
    label: &str,
    click: bool,
) -> bool {
    windows::pin_diagnostic::probe(window, label, click)
}

/// Register an independent pinned image above annotation canvases; it remains desktop capture content.
#[cfg(target_os = "windows")]
pub fn prepare_pinned_image_window(
    window: &impl raw_window_handle::HasWindowHandle,
) -> lexift_core::Result<()> {
    use raw_window_handle::RawWindowHandle;
    let handle = window
        .window_handle()
        .map_err(|e| lexift_core::Error::new(e.to_string()))?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Err(lexift_core::Error::new("expected Win32 pin"));
    };
    windows::annotation_window_order::pin(
        ::windows::Win32::Foundation::HWND(handle.hwnd.get() as _),
    )
    .map_err(|e| lexift_core::Error::new(e.to_string()))
}
#[cfg(not(target_os = "windows"))]
pub fn prepare_pinned_image_window(
    _window: &impl raw_window_handle::HasWindowHandle,
) -> lexift_core::Result<()> {
    Ok(())
}

#[cfg(all(debug_assertions, target_os = "windows"))]
#[doc(hidden)]
pub fn pin_diagnostic_windows_destroyed() -> bool {
    windows::pin_diagnostic::destroyed()
}

/// Update an existing pin without changing its auxiliary Shell identity or taking focus.
pub fn configure_pinned_image(
    window: &impl raw_window_handle::HasWindowHandle,
    topmost: bool,
    interactive: bool,
    inset: i32,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    return windows::pinned_image::configure(window, topmost, interactive, inset);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, topmost, interactive, inset);
        Ok(())
    }
}

/// Temporarily present one pin through the existing native RGBA surface.
pub fn present_pinned_passthrough(
    window: &impl raw_window_handle::HasWindowHandle,
    frame: Option<(u32, u32, &[u8])>,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    return windows::pinned_image::passthrough_frame(window, frame);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, frame);
        Err(lexift_core::Error::new("Pin passthrough unavailable"))
    }
}

/// Stop the single accessibility snapshot worker; in-flight native calls unwind on its MTA.
pub fn shutdown_screenshot_element_queries() {
    #[cfg(target_os = "windows")]
    windows::screen_capture::elements::shutdown();
}

/// Prepare screenshot-only bootstrap buffers on the capture worker, before any host is shown.
pub fn prepare_screenshot_surface_pixels(
    session: u64,
    frames: &[lexift_core::ports::screen_capture::CapturedRegion],
    cancelled: &std::sync::atomic::AtomicBool,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::screen_interaction_window::prepare_pixels(session, frames, cancelled)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (session, frames, cancelled);
        Ok(())
    }
}
pub fn clear_screenshot_surface_pixels(session: u64) {
    #[cfg(target_os = "windows")]
    windows::screen_interaction_window::clear_pixels(session);
    #[cfg(not(target_os = "windows"))]
    let _ = session;
}

/// Interactive passive countdown input; native implementation owns activation policy.
pub fn configure_countdown_window(
    window: &impl raw_window_handle::HasWindowHandle,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::configure_countdown_input(window)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        Err(lexift_core::Error::new("Countdown controls unavailable"))
    }
}

/// Controls capture exclusion for an owned top-level view independently of input.
pub fn set_view_capture_exclusion(
    window: &impl raw_window_handle::HasWindowHandle,
    excluded: bool,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::popup::set_view_capture_exclusion(window, excluded)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, excluded);
        Err(lexift_core::Error::new(
            "View capture exclusion is unavailable",
        ))
    }
}

/// Move the system pointer to a physical desktop pixel for keyboard screenshot positioning.
pub fn set_screenshot_cursor_position(
    point: lexift_core::domain::geometry::Point,
) -> lexift_core::Result<()> {
    #[cfg(target_os = "windows")]
    {
        windows::set_screenshot_cursor_position(point)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = point;
        Err(lexift_core::Error::new(
            "Screenshot cursor movement is unavailable",
        ))
    }
}

/// Read the current system interval for pairing screenshot clicks.
pub fn screenshot_double_click_interval() -> std::time::Duration {
    #[cfg(target_os = "windows")]
    let interval = windows::selection_monitor::double_click_interval_ms();
    #[cfg(not(target_os = "windows"))]
    let interval = 500u32;
    std::time::Duration::from_millis(u64::from(interval))
}

/// Native view metrics, independent of capture and document ownership.
pub fn screenshot_display_metrics()
-> lexift_core::Result<Vec<(lexift_core::domain::geometry::Rect, f32)>> {
    #[cfg(target_os = "windows")]
    {
        windows::screenshot_display_metrics()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(lexift_core::Error::new(
            "Screenshot monitor metrics are unavailable",
        ))
    }
}
// The COM implementation macro resolves its support types through an absolute
// crate name. Re-export the already bundled types for native COM callbacks.
#[cfg(target_os = "windows")]
extern crate self as windows_core;
#[cfg(target_os = "windows")]
pub use ::windows::core::*;

/// Independent video service. It never shares a live instance with screenshot sampling.
pub fn screen_recording_port() -> lexift_core::Result<
    std::sync::Arc<dyn lexift_core::ports::screen_recording::ScreenRecordingPort>,
> {
    #[cfg(target_os = "windows")]
    {
        Ok(std::sync::Arc::new(
            windows::screen_recording::WindowsScreenRecordingPort::new()?,
        ))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(lexift_core::Error::new(
            "Screen recording is unavailable on this platform",
        ))
    }
}

/// View-only preparation/confirmation of hidden countdown-owned windows.
pub fn countdown_handoff(
    windows: &[lexift_core::ports::magnifier::WindowToken],
    prepare: bool,
) -> lexift_core::Result<bool> {
    #[cfg(target_os = "windows")]
    return self::windows::popup::countdown_handoff(windows, prepare);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (windows, prepare);
        Ok(false)
    }
}

/// Move the worker-owned video child inside its existing parent client area.
pub fn position_recording_preview_surface(
    window: lexift_core::ports::magnifier::WindowToken,
    bounds: lexift_core::domain::geometry::Rect,
) -> bool {
    #[cfg(target_os = "windows")]
    {
        windows::screen_recording::preview::position(window, bounds)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, bounds);
        false
    }
}
