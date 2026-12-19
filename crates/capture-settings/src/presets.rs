//! A shared list for the capture form, selection sizing and save preview.
//! Publish a new list only after a successful, version-checked write.
use gpui_kit::{App, Context, Global, Window};
use lexift_capture::presets::{CustomEdit, CustomPresets};
use lexift_ui::Appearance;
mod draft;
mod labels;
mod manager;
#[cfg(test)]
mod tests;
use labels::L;
pub use manager::{Event, Manager};

#[derive(Clone, Default)]
pub struct Current(pub CustomPresets);
impl Global for Current {}

impl Current {
    /// Keep open pickers in sync without capturing their owning window.
    /// Read again on attachment as a publication may race window creation.
    pub fn bind<T: 'static>(
        form: &mut T,
        window: &mut Window,
        cx: &mut Context<T>,
        refresh: fn(&mut T, CustomPresets, &mut Window, &mut Context<T>),
    ) {
        if let Some(current) = Self::read(cx) {
            refresh(form, current, window, cx);
        }
        let updates = cx.observe_global_in::<Self>(window, move |form, window, cx| {
            if let Some(next) = Self::read(cx) {
                refresh(form, next, window, cx);
            }
        });
        cx.on_release(move |_, _| drop(updates)).detach();
    }

    pub fn read(cx: &App) -> Option<CustomPresets> {
        cx.try_global::<Self>().map(|v| v.0.clone())
    }
    pub fn publish(next: CustomPresets, cx: &mut App) -> bool {
        if !next.valid() {
            return false;
        }
        cx.set_global(Self(next));
        true
    }
    pub fn changed(&self, edit: &CustomEdit) -> Option<CustomPresets> {
        let mut next = self.0.clone();
        next.apply(edit).ok()?;
        next.valid().then_some(next)
    }
}

#[cfg(test)]
mod current_tests {
    use super::*;
    use gpui_kit::TestAppContext;
    use lexift_capture::CustomPreferences;

    struct Listener {
        calls: std::rc::Rc<std::cell::Cell<usize>>,
    }
    impl gpui_kit::Render for Listener {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui_kit::IntoElement {
            gpui_kit::div()
        }
    }
    impl Listener {
        fn refresh(&mut self, _: CustomPresets, _: &mut Window, _: &mut Context<Self>) {
            self.calls.set(self.calls.get() + 1);
        }
    }

    #[gpui_kit::test]
    fn publication_updates_open_pickers_and_releases_the_closed_subscription(
        cx: &mut TestAppContext,
    ) {
        use gpui_kit::{AppContext, base::Root, px, size};
        use std::{cell::Cell, rc::Rc};
        cx.update(|cx| {
            gpui_kit::init(cx);
            Appearance::default().install(cx);
            Current::publish(CustomPresets::default(), cx);
        });
        let open = |cx: &mut TestAppContext| {
            let hits = Rc::new(Cell::new(0));
            let handle = cx.open_window(size(px(480.), px(360.)), |w, cx| {
                let page = cx.new(|cx| {
                    let mut listener = Listener {
                        calls: hits.clone(),
                    };
                    Current::bind(&mut listener, w, cx, Listener::refresh);
                    listener
                });
                Root::new(page, w, cx)
            });
            cx.run_until_parked();
            (handle, hits)
        };
        let (first, a) = open(cx);
        let (_second, b) = open(cx);
        assert_eq!((a.get(), b.get()), (1, 1));
        let mut next = CustomPresets::default();
        next.apply(&CustomEdit::Save {
            id: None,
            title: "Shared".into(),
            description: String::new(),
            parameters: CustomPreferences {
                size: (640, 480),
                fixed_size: true,
                ..Default::default()
            },
        })
        .unwrap();
        cx.update(|cx| assert!(Current::publish(next.clone(), cx)));
        cx.run_until_parked();
        assert_eq!((a.get(), b.get()), (2, 2));
        cx.update_window(first.into(), |_, w, _| w.remove_window())
            .unwrap();
        cx.run_until_parked();
        next.apply(&CustomEdit::Delete(1)).unwrap();
        cx.update(|cx| assert!(Current::publish(next, cx)));
        cx.run_until_parked();
        assert_eq!((a.get(), b.get()), (2, 3));
    }

    #[gpui_kit::test]
    fn stale_save_or_invalid_disk_snapshot_cannot_replace_confirmed_choices(
        cx: &mut TestAppContext,
    ) {
        let previous = Current::default();
        let next = previous
            .changed(&CustomEdit::Save {
                id: None,
                title: "Synthetic".into(),
                description: String::new(),
                parameters: CustomPreferences {
                    size: (256, 128),
                    fixed_size: true,
                    ..Default::default()
                },
            })
            .unwrap();
        assert!(previous.0.entries.is_empty());
        assert!(previous.changed(&CustomEdit::Delete(1)).is_none());
        cx.update(|cx| {
            assert!(Current::publish(next.clone(), cx));
            let mut bad = next.clone();
            bad.entries[0].id = 0;
            assert!(!Current::publish(bad, cx));
            assert!(Current::read(cx) == Some(next));
        });
    }
}
