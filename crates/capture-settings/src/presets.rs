//! A shared list for the capture form, selection sizing and save preview.
//! Publish a new list only after a successful, version-checked write.
use gpui_kit::{App, Global};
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
