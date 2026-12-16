use super::*;
use lexift_capture::{AspectRatio, CustomPreferences, Point, SizeAxis, presets::CustomPreset};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Draft {
    pub id: Option<u64>,
    pub fields: [String; 6],
    pub size: bool,
    pub position: bool,
    pub link: Option<AspectRatio>,
    pub delay: u32,
    original: CustomPreferences,
}
fn number(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    let mut result = String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '０'..='９' => result.push((b'0' + (c as u32 - '０' as u32) as u8) as char),
            '0'..='9' => result.push(c),
            '-' | '−' | '－' if result.is_empty() => result.push('-'),
            _ => return None,
        }
    }
    result.parse().ok()
}
fn side(input: &str) -> Option<u32> {
    u32::try_from(number(input)?)
        .ok()
        .filter(|d| *d > 0 && *d <= i32::MAX as u32)
}
impl Draft {
    pub fn empty(parameters: Option<CustomPreferences>) -> Self {
        let p = parameters.unwrap_or(CustomPreferences {
            fixed_size: true,
            ..Default::default()
        });
        Self::new(None, "", "", p)
    }
    pub fn load(row: &CustomPreset) -> Self {
        Self::new(Some(row.id), &row.title, &row.description, row.parameters)
    }
    fn new(id: Option<u64>, name: &str, desc: &str, p: CustomPreferences) -> Self {
        Self {
            id,
            fields: [
                name.into(),
                desc.into(),
                p.size.0.to_string(),
                p.size.1.to_string(),
                p.position.x.to_string(),
                p.position.y.to_string(),
            ],
            size: p.fixed_size,
            position: p.fixed_position,
            link: p
                .locked
                .then(|| AspectRatio::new(p.size.0.into(), p.size.1.into())),
            delay: p.delay_ms,
            original: p,
        }
    }
    pub fn size(&self) -> Option<(u32, u32)> {
        Some((side(&self.fields[2])?, side(&self.fields[3])?))
    }
    pub fn link(&mut self) {
        self.link = if self.link.is_some() {
            None
        } else {
            self.size()
                .map(|(w, h)| AspectRatio::new(w.into(), h.into()))
        };
    }
    pub fn change(&mut self, field: usize, value: String) -> Option<usize> {
        if self.fields[field] == value {
            return None;
        }
        self.fields[field] = value;
        if !matches!(field, 2 | 3) || !self.size {
            return None;
        }
        let link = self.link?;
        let other = 5 - field;
        self.fields[other] = side(&self.fields[field])
            .and_then(|s| {
                let (w, h) = link.dimensions(
                    if field == 2 {
                        SizeAxis::Width
                    } else {
                        SizeAxis::Height
                    },
                    s.into(),
                );
                let projected = if field == 2 { h } else { w };
                (projected <= i32::MAX as u64).then(|| projected.to_string())
            })
            .unwrap_or_default();
        Some(other)
    }
    pub fn edit(&self, confirmed: &CustomPresets) -> Result<CustomEdit, L> {
        let title = self.fields[0].trim();
        let description = self.fields[1].trim();
        if title.is_empty() || title.chars().count() > 64 || title.chars().any(char::is_control) {
            return Err(L::NameInvalid);
        }
        if confirmed
            .entries
            .iter()
            .any(|it| Some(it.id) != self.id && it.title.to_lowercase() == title.to_lowercase())
        {
            return Err(L::DuplicateName);
        }
        if description.chars().count() > 256 || description.chars().any(char::is_control) {
            return Err(L::DescriptionInvalid);
        }
        if !self.size && !self.position {
            return Err(L::LocationOrSize);
        }
        let size = self
            .size()
            .or_else(|| (!self.size).then_some(self.original.size))
            .ok_or(L::BadSize)?;
        let signed = |at: usize| number(&self.fields[at]).and_then(|n| i32::try_from(n).ok());
        let position = match (signed(4), signed(5)) {
            (Some(x), Some(y)) => Point { x, y },
            _ if !self.position => self.original.position,
            _ => return Err(L::BadPosition),
        };
        Ok(CustomEdit::Save {
            id: self.id,
            title: title.into(),
            description: description.into(),
            parameters: CustomPreferences {
                size,
                position,
                fixed_size: self.size,
                fixed_position: self.position,
                locked: self.link.is_some(),
                delay_ms: self.delay,
            },
        })
    }
}
pub(super) fn duplicate(
    row: &CustomPreset,
    confirmed: &CustomPresets,
    cx: &App,
) -> Option<CustomEdit> {
    let label = L::CopySuffix.get(cx);
    let names: std::collections::HashSet<_> = confirmed
        .entries
        .iter()
        .map(|p| p.title.to_lowercase())
        .collect();
    (1..=CustomPresets::LIMIT + 1).find_map(|n| {
        let tail = if n == 1 {
            format!(" {label}")
        } else {
            format!(" {label} {n}")
        };
        let mut title: String = row.title.chars().take(64 - tail.chars().count()).collect();
        title.push_str(&tail);
        (!names.contains(&title.to_lowercase()))
            .then_some(CustomEdit::Duplicate { id: row.id, title })
    })
}
