use super::{
    geometry::Rect,
    screenshot::{CustomPreferences, LastRegion},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preset {
    pub id: u64,
    pub name: String,
    pub region: LastRegion,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Create { name: String, region: LastRegion },
    Rename { id: u64, name: String },
    Update { id: u64, region: LastRegion },
    Delete { id: u64 },
}

/// Named parameters for a new capture, independent of the current monitor layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomPreset {
    pub id: u64,
    pub title: String,
    pub description: String,
    pub parameters: CustomPreferences,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomPresets {
    pub entries: Vec<CustomPreset>,
    pub last_id: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustomEdit {
    Save {
        id: Option<u64>,
        title: String,
        description: String,
        parameters: CustomPreferences,
    },
    Duplicate {
        id: u64,
        title: String,
    },
    Delete(u64),
    RestoreDefaults,
}

impl CustomPresets {
    pub const LIMIT: usize = 100;
    pub fn apply(&mut self, edit: &CustomEdit) -> Result<(), &'static str> {
        let index = |id| {
            self.entries
                .iter()
                .position(|p| p.id == id)
                .ok_or("Screenshot preset no longer exists")
        };
        let (old, title, description, parameters) = match edit {
            CustomEdit::Save {
                id,
                title,
                description,
                parameters,
            } => (
                id.map(index).transpose()?,
                title,
                description.as_str(),
                *parameters,
            ),
            CustomEdit::Duplicate { id, title } => {
                let source = &self.entries[index(*id)?];
                (None, title, source.description.as_str(), source.parameters)
            }
            CustomEdit::Delete(id) => {
                let index = index(*id)?;
                self.entries.remove(index);
                return Ok(());
            }
            CustomEdit::RestoreDefaults => {
                self.entries.clear();
                return Ok(());
            }
        };
        let title = title.trim();
        if title.is_empty() || title.chars().count() > 64 {
            return Err("Enter a name with 1–64 characters");
        }
        if self
            .entries
            .iter()
            .enumerate()
            .any(|(i, p)| Some(i) != old && p.title.to_lowercase() == title.to_lowercase())
        {
            return Err("A screenshot preset with this name already exists");
        }
        if !parameters.valid() || !(parameters.fixed_size || parameters.fixed_position) {
            return Err("Set a fixed size or position");
        }
        let description = description.trim();
        if description.chars().count() > 256 {
            return Err("Enter a description with at most 256 characters");
        }
        if old.is_none() && self.entries.len() >= Self::LIMIT {
            return Err("Screenshot preset limit reached");
        }
        let id = match old {
            Some(i) => self.entries[i].id,
            None => {
                self.last_id = self
                    .last_id
                    .checked_add(1)
                    .ok_or("Screenshot preset identity exhausted")?;
                self.last_id
            }
        };
        let preset = CustomPreset {
            id,
            title: title.into(),
            description: description.into(),
            parameters,
        };
        if let Some(i) = old {
            self.entries[i] = preset;
        } else {
            self.entries.push(preset);
        }
        Ok(())
    }
}

pub fn matches_layout(a: &[Rect], b: &[Rect]) -> bool {
    !a.is_empty() && a.iter().all(|r| b.contains(r)) && b.iter().all(|r| a.contains(r))
}

/// Check that every pixel in the selection is covered, including across monitor seams.
pub fn covers(bounds: Rect, layout: &[Rect]) -> bool {
    if bounds.left >= bounds.right || bounds.top >= bounds.bottom {
        return false;
    }
    if layout.iter().any(|screen| {
        screen.left <= bounds.left
            && screen.top <= bounds.top
            && screen.right >= bounds.right
            && screen.bottom >= bounds.bottom
    }) {
        return true;
    }
    let mut edges = vec![bounds.left, bounds.right];
    for r in layout {
        edges.extend([
            r.left.clamp(bounds.left, bounds.right),
            r.right.clamp(bounds.left, bounds.right),
        ]);
    }
    edges.sort_unstable();
    edges.dedup();
    edges.windows(2).all(|edge| {
        let mut ranges = layout
            .iter()
            .filter(|r| r.left <= edge[0] && r.right >= edge[1])
            .map(|r| (r.top, r.bottom))
            .collect::<Vec<_>>();
        ranges.sort_unstable();
        let mut covered = bounds.top;
        for (top, bottom) in ranges {
            if top > covered {
                break;
            }
            covered = covered.max(bottom);
        }
        covered >= bounds.bottom
    })
}

pub fn apply(presets: &mut Vec<Preset>, edit: &Edit) -> Result<(), &'static str> {
    if let Edit::Create { region, .. } | Edit::Update { region, .. } = edit
        && !covers(region.bounds, &region.layout)
    {
        return Err("Display layout changed. Reselect the screenshot region.");
    }
    let (id, name) = match edit {
        Edit::Create { name, .. } => (None, Some(name.trim())),
        Edit::Rename { id, name } => (Some(*id), Some(name.trim())),
        Edit::Update { id, .. } | Edit::Delete { id } => (Some(*id), None),
    };
    let index = id
        .map(|id| {
            presets
                .iter()
                .position(|p| p.id == id)
                .ok_or("Screenshot preset no longer exists")
        })
        .transpose()?;
    if let Some(name) = name {
        if name.is_empty() || name.chars().count() > 64 {
            return Err("Enter a name with 1–64 characters");
        }
        if presets
            .iter()
            .any(|p| Some(p.id) != id && p.name.to_lowercase() == name.to_lowercase())
        {
            return Err("A screenshot preset with this name already exists");
        }
    }
    match edit {
        Edit::Create { region, .. } => {
            let id = presets
                .iter()
                .map(|p| p.id)
                .max()
                .unwrap_or(0)
                .checked_add(1)
                .ok_or("Screenshot preset identity exhausted")?;
            presets.push(Preset {
                id,
                name: name.unwrap().into(),
                region: region.clone(),
            });
        }
        Edit::Rename { .. } => presets[index.unwrap()].name = name.unwrap().into(),
        Edit::Update { region, .. } => presets[index.unwrap()].region = region.clone(),
        Edit::Delete { .. } => {
            presets.remove(index.unwrap());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_presets_preserve_all_parameters_and_never_reuse_retired_ids() {
        let mut presets = CustomPresets::default();
        let parameters = CustomPreferences {
            position: super::super::geometry::Point { x: -42, y: 115 },
            fixed_position: true,
            delay_ms: 500,
            ..Default::default()
        };
        let save = |id, title: &str, parameters| CustomEdit::Save {
            id,
            title: title.into(),
            description: " Monthly report ".into(),
            parameters,
        };
        assert!(
            presets
                .apply(&save(None, "Report", Default::default()))
                .is_err()
        );
        presets.apply(&save(None, " Report ", parameters)).unwrap();
        assert!(presets.apply(&save(None, "report", parameters)).is_err());
        let original = presets.entries[0].clone();
        assert_eq!(original.description, "Monthly report");
        let modified = CustomPreferences {
            size: (220, 140),
            fixed_size: true,
            ..parameters
        };
        presets
            .apply(&save(Some(original.id), "Edited", modified))
            .unwrap();
        presets
            .apply(&CustomEdit::Duplicate {
                id: original.id,
                title: "Edited copy".into(),
            })
            .unwrap();
        assert_eq!(presets.entries[0].id, original.id);
        assert_eq!(presets.entries[1].parameters, modified);
        let duplicate = presets.entries[1].id;
        presets.apply(&CustomEdit::Delete(original.id)).unwrap();
        assert!(
            presets
                .apply(&save(Some(original.id), "Stale", modified))
                .is_err()
        );
        presets.apply(&CustomEdit::RestoreDefaults).unwrap();
        assert!(presets.entries.is_empty());
        presets.apply(&save(None, "New", parameters)).unwrap();
        assert!(presets.entries[0].id > duplicate);
    }

    #[test]
    fn updates_keep_identity_and_layout_is_a_set() {
        let left = Rect {
            left: -100,
            top: 0,
            right: 0,
            bottom: 100,
        };
        let right = Rect {
            left: 0,
            top: 0,
            right: 100,
            bottom: 100,
        };
        assert!(matches_layout(&[left, right], &[right, left, left]));
        assert!(!matches_layout(&[left, right], &[right]));
        let region = LastRegion {
            bounds: left,
            layout: vec![left, right],
        };
        let mut presets = vec![];
        let create = Edit::Create {
            name: " Report ".into(),
            region: region.clone(),
        };
        apply(&mut presets, &create).unwrap();
        assert!(apply(&mut presets, &create).is_err());
        let id = presets[0].id;
        apply(
            &mut presets,
            &Edit::Update {
                id,
                region: LastRegion {
                    bounds: right,
                    ..region
                },
            },
        )
        .unwrap();
        assert_eq!(
            (
                presets[0].id,
                presets[0].name.as_str(),
                presets[0].region.bounds
            ),
            (id, "Report", right)
        );
    }
}
