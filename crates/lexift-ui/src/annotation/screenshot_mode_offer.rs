//! Choice for the next screenshot, optionally owned by the active save preview.
use super::*;
use lexift_core::domain::screenshot::ModeOffer;

#[derive(Default)]
struct OfferWindow {
    offer: Option<ModeOffer>,
    dialog: window::Slot<crate::LongCaptureConfirmation>,
    blocked_parent: Option<BlockedParent>,
}

struct BlockedParent {
    window: slint::Weak<crate::ScreenshotSavePreviewWindow>,
    set_enabled: fn(&slint::Window, bool) -> bool,
}

impl Drop for BlockedParent {
    fn drop(&mut self) {
        if let Some(parent) = self.window.upgrade() {
            (self.set_enabled)(parent.window(), true);
        }
    }
}

thread_local! { static VIEW: RefCell<OfferWindow> = RefCell::new(OfferWindow::default()); }

fn save_preview(offer: ModeOffer) -> Option<crate::ScreenshotSavePreviewWindow> {
    crate::bridge::screenshot_save_preview::current_window((offer.session, offer.operation))
}

fn clear_window(view: &mut OfferWindow) {
    drop(view.blocked_parent.take());
    if let Some(parent) = view.offer.and_then(save_preview) {
        parent.set_mode_offer_open(false);
    }
    view.dialog.clear();
}

pub(super) fn close() {
    VIEW.with(|view| {
        let mut view = view.borrow_mut();
        clear_window(&mut view);
        view.offer = None;
    });
}

pub(super) fn sync(offer: Option<ModeOffer>) {
    let changed = VIEW.with(|view| {
        let mut view = view.borrow_mut();
        if view.offer == offer {
            return false;
        }
        clear_window(&mut view);
        view.offer = offer;
        true
    });
    if changed && offer.is_some() {
        slint::Timer::single_shot(Duration::ZERO, show_if_ready);
    }
}

pub(super) fn show_if_ready() {
    let Some(offer) = VIEW.with(|view| {
        let view = view.borrow();
        view.dialog.get().is_none().then_some(view.offer).flatten()
    }) else {
        return;
    };
    let parent = save_preview(offer);
    if parent.is_none() && FLOW.with(|flow| flow.borrow().recovery.is_some()) {
        return;
    }
    let Some((lifecycle, prepare)) = REGISTRY.with(|registry| {
        let registry = registry.borrow();
        let r = registry.as_ref()?;
        Some((r.lifecycle.clone(), r.prepare))
    }) else {
        emit(ScreenshotEvent::DismissModeOffer(offer));
        return;
    };
    let Ok(dialog) =
        crate::screen_interaction::create(&lifecycle, crate::LongCaptureConfirmation::new)
    else {
        emit(ScreenshotEvent::DismissModeOffer(offer));
        return;
    };
    crate::theme::apply(&dialog);
    dialog.set_heading(crate::i18n::tr("Keep screenshot mode").into());
    dialog.set_message(crate::i18n::tr("Use this mode for the next screenshot?").into());
    dialog.set_checkbox_label(crate::i18n::tr("Do not ask again").into());
    dialog.set_confirm_label(crate::i18n::tr("Yes").into());
    dialog.set_dismiss_on_escape(true);
    dialog.set_minimum_content_width(360.);
    let anchor = parent.as_ref().map_or_else(
        || (lifecycle.toolbar_cursor_position)().unwrap_or_default(),
        |parent| {
            let position = parent.window().position();
            let size = parent.window().size();
            lexift_core::domain::geometry::Point {
                x: position.x + size.width as i32 / 2,
                y: position.y + size.height as i32 / 2,
            }
        },
    );
    let displays = (lifecycle.screenshot_displays)();
    let scale = displays
        .iter()
        .find(|(b, _)| {
            b.left <= anchor.x && anchor.x < b.right && b.top <= anchor.y && anchor.y < b.bottom
        })
        .map_or(1., |(_, scale)| *scale);
    let size = slint::PhysicalSize::new(
        (dialog.get_content_width() * scale).round() as u32,
        (dialog.get_content_height() * scale).round() as u32,
    );
    dialog.window().set_size(size);
    if let Some(work) = (lifecycle.popup_work_area)(anchor) {
        dialog.window().set_position(slint::PhysicalPosition::new(
            work.left + ((work.right - work.left - size.width as i32) / 2).max(0),
            work.top + ((work.bottom - work.top - size.height as i32) / 2).max(0),
        ));
    }
    let revision = VIEW.with(|view| {
        let mut view = view.borrow_mut();
        let revision = view.dialog.open(dialog);
        let work = view.dialog.input();
        let dialog = view.dialog.get().unwrap();
        let accept = work.clone();
        dialog.on_confirm(move || accept.post(move || finish(offer, revision, Some(true))));
        let cancel = work.clone();
        dialog.on_cancel(move || cancel.post(move || finish(offer, revision, Some(false))));
        let dismiss = work.clone();
        dialog.on_dismiss(move || dismiss.post(move || finish(offer, revision, None)));
        dialog.window().on_close_requested(move || {
            work.post(move || finish(offer, revision, None));
            slint::CloseRequestResponse::KeepWindowShown
        });
        revision
    });
    if let Some(parent) = parent {
        parent.set_mode_offer_open(true);
    }
    present(offer, revision, lifecycle, prepare, 0);
}

fn present(
    offer: ModeOffer,
    revision: u64,
    lifecycle: WindowLifecycleCallbacks,
    prepare: fn(&slint::Window) -> PassiveWindowPreparation,
    attempt: u8,
) {
    let Some((dialog, input)) = VIEW.with(|view| {
        let view = view.borrow();
        (view.offer == Some(offer) && view.dialog.revision() == revision)
            .then(|| Some((view.dialog.get()?.clone_strong(), view.dialog.input())))
            .flatten()
    }) else {
        return;
    };
    match prepare(dialog.window()) {
        PassiveWindowPreparation::Ready => {
            let weak = dialog.as_weak();
            let sink = input.pointer_sink(move |event| {
                if let Some(dialog) = weak.upgrade() {
                    crate::bridge::dispatch_pointer_input(dialog.window(), event);
                }
            });
            let parent = save_preview(offer);
            if parent.as_ref().is_some_and(|parent| {
                !(lifecycle.attach_tool_window)(dialog.window(), parent.window())
            }) || !(lifecycle.configure_menu_window)(dialog.window())
                || !(lifecycle.set_view_capture_exclusion)(dialog.window(), true)
                || dialog.show().is_err()
                || !(lifecycle.complete_passive_window_show)(dialog.window(), sink)
            {
                finish(offer, revision, None);
            } else if let Some(parent) = parent {
                if has_foreground(&lifecycle, parent.window())
                    && !(lifecycle.activate_user_requested_window)(dialog.window())
                {
                    finish(offer, revision, None);
                    return;
                }
                let set_enabled = lifecycle.set_modal_parent_enabled;
                if set_enabled(parent.window(), false) {
                    let blocked = BlockedParent {
                        window: parent.as_weak(),
                        set_enabled,
                    };
                    VIEW.with(|view| {
                        let mut view = view.borrow_mut();
                        if view.offer == Some(offer) && view.dialog.revision() == revision {
                            view.blocked_parent = Some(blocked);
                        }
                    });
                } else {
                    finish(offer, revision, None);
                }
            }
        }
        PassiveWindowPreparation::Pending if attempt < 20 => {
            slint::Timer::single_shot(Duration::from_millis(16), move || {
                present(offer, revision, lifecycle, prepare, attempt + 1);
            });
        }
        _ => finish(offer, revision, None),
    }
}

fn finish(offer: ModeOffer, revision: u64, keep: Option<bool>) {
    let lifecycle =
        REGISTRY.with(|registry| registry.borrow().as_ref().map(|r| r.lifecycle.clone()));
    let choice = VIEW.with(|view| {
        let mut view = view.borrow_mut();
        if view.offer != Some(offer) || view.dialog.revision() != revision {
            return None;
        }
        let dialog = view.dialog.get()?;
        let do_not_ask = dialog.get_checkbox_checked();
        // The owner must be enabled before taking focus or destroying the modal window.
        drop(view.blocked_parent.take());
        if let Some(lifecycle) = lifecycle.as_ref()
            && let Some(parent) = save_preview(offer)
            && view
                .dialog
                .get()
                .is_some_and(|dialog| has_foreground(lifecycle, dialog.window()))
        {
            (lifecycle.activate_user_requested_window)(parent.window());
        }
        clear_window(&mut view);
        Some(do_not_ask)
    });
    if let Some(do_not_ask) = choice {
        emit(match keep {
            Some(keep) => ScreenshotEvent::ResolveModeOffer {
                offer,
                keep,
                do_not_ask,
            },
            None => ScreenshotEvent::DismissModeOffer(offer),
        });
    }
}

fn has_foreground(lifecycle: &WindowLifecycleCallbacks, window: &slint::Window) -> bool {
    let token = (lifecycle.annotation_window_token)(window);
    token.is_some()
        && lifecycle
            .annotation_foreground
            .as_ref()
            .and_then(|query| query())
            == token
}
