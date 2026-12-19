//! A scoped manager shared by save, custom capture and region sizing.
use super::*;
use lexift_capture::{CustomPreferences, presets::CustomPresets};
use lexift_capture_settings::presets::{Current, Event, Manager};
use lexift_storage::{PreferenceFile, Store};

pub(in crate::desktop) async fn manage(
    adding: Option<CustomPreferences>,
    current: CustomPresets,
    mut store: Option<Store>,
    cx: &mut AsyncApp,
) -> CustomPresets {
    let mut current = cx.update(|cx| Current::read(cx)).unwrap_or(current);
    let Ok(monitor) = Monitor::at_cursor() else {
        return current;
    };
    let area = monitor.position(682, 560, 0.4);
    let title = cx.update(|cx| {
        cx.global::<Appearance>()
            .language()
            .text("Lexift Next · 截图预设", "Lexift Next · Capture presets")
    });
    let parent = cx.update(|cx| cx.active_window());
    let (publish, events) = async_channel::bounded(2);
    let initial = current.clone();
    let dialog = surface::prepare(
        cx,
        WindowRole::Translation,
        title,
        area,
        WindowOptions {
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        },
        move |w, cx| {
            windows::sync_appearance(w, cx);
            let view = cx.new(|cx| Manager::new(adding, initial, w, cx));
            if let Some(owner) = parent {
                let handle = w.window_handle();
                let subscription = cx.on_window_closed(move |cx, id| {
                    if owner.window_id() == id {
                        cx.defer(move |cx| {
                            let _ = handle.update(cx, |_, w, _| w.remove_window());
                        });
                    }
                });
                view.update(cx, |_, cx| cx.on_release(move |_, _| drop(subscription)))
                    .detach();
            }
            let weak = view.downgrade();
            w.on_window_should_close(cx, move |w, cx| {
                weak.update(cx, |page, cx| page.close(w, cx)).is_err()
            });
            w.subscribe(&view, cx, move |_, event: &Event, w, _| {
                if matches!(event, Event::Drag) {
                    let _ = NativeWindow::from_window(w).and_then(|n| n.start_drag());
                } else {
                    let _ = publish.try_send(event.clone());
                }
            })
            .detach();
            view
        },
    )
    .await;
    let Ok(handle) = dialog else { return current };
    let opened = handle.update(cx, |_, w, _| -> std::io::Result<()> {
        let native = NativeWindow::from_window(w)?;
        native.configure_translation(548, 452)?;
        native.show()?;
        let _ = native.activate_for_edit();
        w.refresh();
        Ok(())
    });
    if !matches!(opened, Ok(Ok(()))) {
        remove(handle, cx);
        return current;
    }
    while let Ok(event) = events.recv().await {
        let Event::Save { expected, next } = event else {
            break;
        };
        let valid = expected == current && next.valid();
        let ok = if valid && let Some(mut database) = store.take() {
            let data = next.clone();
            let reply = cx
                .background_spawn(async move {
                    let result = database.replace_preferences(
                        PreferenceFile::CustomPresets,
                        &expected,
                        &data,
                    );
                    (database, result)
                })
                .await;
            store = Some(reply.0);
            reply.1.is_ok()
        } else {
            false
        };
        if ok {
            current = next.clone();
            cx.update(|cx| Current::publish(next.clone(), cx));
        }
        let done = handle.update(cx, |root, w, cx| {
            let Ok(view) = root.view().clone().downcast::<Manager>() else {
                return false;
            };
            view.update(cx, |page, cx| page.finish(&next, ok, w, cx));
            true
        });
        if !matches!(done, Ok(true)) {
            break;
        }
    }
    remove(handle, cx);
    cx.update(|cx| Current::read(cx)).unwrap_or(current)
}
