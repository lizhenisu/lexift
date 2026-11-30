//! Choice for the next screenshot, presented only after the current capture retires.
use super::*;
use lexift_core::domain::screenshot::ModeOffer;

#[derive(Default)]
struct OfferWindow {
    offer: Option<ModeOffer>,
    dialog: window::Slot<crate::LongCaptureConfirmation>,
}

thread_local! { static VIEW: RefCell<OfferWindow> = RefCell::new(OfferWindow::default()); }

pub(super) fn close() {
    VIEW.with(|view| {
        let mut view = view.borrow_mut();
        view.dialog.clear();
        view.offer = None;
    });
}

pub(super) fn sync(offer: Option<ModeOffer>) {
    let changed = VIEW.with(|view| {
        let mut view = view.borrow_mut();
        if view.offer == offer {
            return false;
        }
        view.dialog.clear();
        view.offer = offer;
        true
    });
    if changed && offer.is_some() {
        slint::Timer::single_shot(Duration::ZERO, show_if_ready);
    }
}

pub(super) fn show_if_ready() {
    if FLOW.with(|flow| flow.borrow().recovery.is_some()) {
        return;
    }
    let Some(offer) = VIEW.with(|view| {
        let view = view.borrow();
        view.dialog.get().is_none().then_some(view.offer).flatten()
    }) else {
        return;
    };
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
    dialog.set_minimum_content_width(360.);
    let anchor = (lifecycle.toolbar_cursor_position)().unwrap_or_default();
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
        dialog.window().on_close_requested(move || {
            work.post(move || finish(offer, revision, None));
            slint::CloseRequestResponse::KeepWindowShown
        });
        revision
    });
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
            if !(lifecycle.configure_menu_window)(dialog.window())
                || dialog.show().is_err()
                || !(lifecycle.complete_passive_window_show)(dialog.window(), sink)
            {
                finish(offer, revision, None);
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
    let choice = VIEW.with(|view| {
        let mut view = view.borrow_mut();
        if view.offer != Some(offer) || view.dialog.revision() != revision {
            return None;
        }
        let do_not_ask = view.dialog.get()?.get_checkbox_checked();
        view.dialog.clear();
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
