use crate::{Point, Rect};
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LastRegion {
    pub bounds: Rect,
    pub layout: Vec<Rect>,
}
/// Last parameters confirmed in the standalone capture panel, including disabled fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomPreferences {
    pub size: (u32, u32),
    pub position: Point,
    pub fixed_size: bool,
    pub fixed_position: bool,
    pub locked: bool,
    pub delay_ms: u32,
}

impl Default for CustomPreferences {
    fn default() -> Self {
        Self {
            size: (500, 500),
            position: Point::default(),
            fixed_size: false,
            fixed_position: false,
            locked: false,
            delay_ms: 0,
        }
    }
}

impl CustomPreferences {
    pub fn valid(self) -> bool {
        self.size.0 != 0 && self.size.1 != 0 && self.capture().valid()
    }

    pub fn capture(self) -> CustomCapture {
        CustomCapture {
            size: self.fixed_size.then_some(self.size),
            position: self.fixed_position.then_some(self.position),
            delay_ms: self.delay_ms,
        }
    }
}

/// Parameters confirmed before freezing a new desktop frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CustomCapture {
    pub size: Option<(u32, u32)>,
    pub position: Option<Point>,
    pub delay_ms: u32,
}

impl CustomCapture {
    pub const DELAYS: [u32; 8] = [0, 500, 1000, 3000, 5000, 10000, 30000, 60000];

    pub fn valid(self) -> bool {
        Self::DELAYS.contains(&self.delay_ms)
            && self
                .size
                .is_none_or(|(width, height)| width != 0 && height != 0)
    }

    /// Place the fixed rectangle on the requested display, fitting oversized
    /// dimensions proportionally. Position alone leaves normal selection active.
    pub fn initial_bounds(self, layout: &[Rect], cursor: Point) -> Option<Rect> {
        let (width, height) = self.size?;
        if !self.valid() {
            return None;
        }
        let point = self.position.unwrap_or(cursor);
        let area = layout
            .iter()
            .find(|area| {
                point.x >= area.left
                    && point.x < area.right
                    && point.y >= area.top
                    && point.y < area.bottom
            })
            .or_else(|| layout.first())?;
        let extent_x = i64::from(area.right) - i64::from(area.left);
        let extent_y = i64::from(area.bottom) - i64::from(area.top);
        if extent_x <= 0 || extent_y <= 0 {
            return None;
        }
        let (mut width, mut height) = (i64::from(width), i64::from(height));
        if width > extent_x || height > extent_y {
            // The largest product of a u32 dimension and a signed physical
            // extent can exceed i64, so keep the ratio comparison widened.
            let scaled_height = i128::from(height) * i128::from(extent_x);
            let scaled_width = i128::from(width) * i128::from(extent_y);
            if scaled_height <= scaled_width {
                height = (scaled_height / i128::from(width)).max(1) as i64;
                width = extent_x;
            } else {
                width = (scaled_width / i128::from(height)).max(1) as i64;
                height = extent_y;
            }
        }
        let x = i64::from(point.x)
            - if self.position.is_some() {
                0
            } else {
                width / 2
            };
        let y = i64::from(point.y)
            - if self.position.is_some() {
                0
            } else {
                height / 2
            };
        let left = x.clamp(i64::from(area.left), i64::from(area.right) - width);
        let top = y.clamp(i64::from(area.top), i64::from(area.bottom) - height);
        Some(Rect {
            left: left as i32,
            top: top as i32,
            right: (left + width) as i32,
            bottom: (top + height) as i32,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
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
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomPreset {
    pub id: u64,
    pub title: String,
    pub description: String,
    pub parameters: CustomPreferences,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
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
    /// Check externally edited files before resolving an entry by identity.
    pub fn valid(&self) -> bool {
        if self.entries.len() > Self::LIMIT || self.last_id > i64::MAX as u64 {
            return false;
        }
        let mut names = std::collections::HashSet::new();
        let mut ids = std::collections::HashSet::new();
        self.entries.iter().all(|p| {
            p.id > 0
                && p.id <= self.last_id
                && ids.insert(p.id)
                && !p.title.is_empty()
                && p.title.chars().count() <= 64
                && p.title.trim() == p.title
                && !p.title.chars().any(char::is_control)
                && names.insert(p.title.to_lowercase())
                && p.description.chars().count() <= 256
                && !p.description.contains('\0')
                && p.parameters.valid()
                && (p.parameters.fixed_size || p.parameters.fixed_position)
        })
    }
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
        if title.is_empty() || title.chars().count() > 64 || title.chars().any(char::is_control) {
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
        if description.chars().count() > 256 || description.contains('\0') {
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
                    .filter(|id| *id <= i64::MAX as u64)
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

/// A persisted region references an exact set of physical work surfaces.
/// Never reuse a deleted id, including after deleting the latest record.
#[derive(Clone, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Regions {
    pub entries: Vec<Preset>,
    last_id: u64,
}
impl Regions {
    pub fn valid(&self) -> bool {
        if self.entries.len() > CustomPresets::LIMIT || self.last_id > i64::MAX as u64 {
            return false;
        }
        let mut names = std::collections::HashSet::new();
        let mut ids = std::collections::HashSet::new();
        self.entries.iter().all(|p| {
            p.id != 0
                && p.id <= self.last_id
                && ids.insert(p.id)
                && !p.name.is_empty()
                && p.name == p.name.trim()
                && p.name.chars().count() <= 64
                && !p.name.chars().any(char::is_control)
                && names.insert(p.name.to_lowercase())
                && (1..=64).contains(&p.region.layout.len())
                && p.region.layout.iter().all(|r| r.valid())
                && covers(p.region.bounds, &p.region.layout)
        })
    }

    pub fn changed(&self, edit: &Edit) -> Result<Self, &'static str> {
        if !self.valid() {
            return Err("Invalid preset file");
        }
        let mut next = self.clone();
        apply(&mut next.entries, edit)?;
        if matches!(edit, Edit::Create { .. }) {
            next.last_id = self
                .last_id
                .checked_add(1)
                .ok_or("Screenshot preset identity exhausted")?;
            next.entries.last_mut().ok_or("No selection")?.id = next.last_id;
        }
        if !next.valid() {
            return Err("Invalid selection or preset limit reached");
        }
        Ok(next)
    }
    pub fn resolve(&self, id: u64, layout: &[Rect]) -> Option<Rect> {
        let entry = self.entries.iter().find(|p| p.id == id)?;
        (matches_layout(&entry.region.layout, layout) && covers(entry.region.bounds, layout))
            .then_some(entry.region.bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persisted_ids_layout_and_full_localized_lists_are_checked() {
        let mut parameters = CustomPresets::default();
        let mut regions = Regions::default();
        let region = LastRegion {
            bounds: Rect::new(-220, -180, 200, 12),
            layout: vec![
                Rect::new(-1920, -700, 0, 380),
                Rect::new(0, -200, 1920, 880),
            ],
        };
        let add = |name: String| Edit::Create {
            name,
            region: region.clone(),
        };
        for i in 0..100 {
            let name = format!("{i:02}{}", "图".repeat(62));
            regions = regions.changed(&add(name.clone())).unwrap();
            parameters
                .apply(&CustomEdit::Save {
                    id: None,
                    title: name,
                    description: "屏".repeat(256),
                    parameters: CustomPreferences {
                        fixed_size: true,
                        ..Default::default()
                    },
                })
                .unwrap();
        }
        assert!(parameters.valid() && regions.valid());
        assert_eq!(
            toml::from_str::<CustomPresets>(&toml::to_string(&parameters).unwrap()).unwrap(),
            parameters
        );
        assert_eq!(
            toml::from_str::<Regions>(&toml::to_string(&regions).unwrap()).unwrap(),
            regions
        );
        assert_eq!(regions.resolve(1, &region.layout), Some(region.bounds));
        assert_eq!(regions.resolve(1, &region.layout[..1]), None);
        assert!(regions.changed(&add("overflow".into())).is_err());
        let next = regions
            .changed(&Edit::Delete { id: 100 })
            .unwrap()
            .changed(&add("test".into()))
            .unwrap();
        assert!(next.resolve(100, &region.layout).is_none());
        assert_eq!(next.entries.last().unwrap().id, 101);
        parameters.entries[1].id = parameters.entries[0].id;
        assert!(!parameters.valid());
        regions.entries[2].name = regions.entries[1].name.clone();
        assert!(!regions.valid());
    }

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
