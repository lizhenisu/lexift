//! Frozen output controls. Converting units changes display only, never the
//! pixels committed to export, the editable document or the frozen selection.
use crate::{AspectRatio, MAX_PIXELS, SizeAxis, paths, presets::CustomPresets};

const DECIMALS: u64 = 1_000_000;
const WHOLE: u64 = 100 * DECIMALS;

pub fn acceptable([w, h]: [u32; 2]) -> bool {
    (1..=MAX_PIXELS).contains(&(u64::from(w) * u64::from(h)))
}

fn parse(text: &str, percent: bool, original: u32) -> Option<u32> {
    if text.len() > 96 {
        return None;
    }
    let mut n = 0_u64;
    let mut decimals = None;
    let mut digits = false;
    for ch in text.trim().chars() {
        let digit = match ch {
            '0'..='9' => ch as u32 - '0' as u32,
            '０'..='９' => ch as u32 - '０' as u32,
            '.' | ',' | '．' | '，' if percent && decimals.is_none() => {
                decimals = Some(0_u32);
                continue;
            }
            _ => return None,
        };
        digits = true;
        if let Some(places) = decimals.as_mut() {
            *places += 1;
            if *places > 6 {
                return None;
            }
        }
        n = n.checked_mul(10)?.checked_add(u64::from(digit))?;
    }
    if !digits {
        return None;
    }
    let result = if percent {
        let scaled = n.checked_mul(10_u64.pow(6 - decimals.unwrap_or_default()))?;
        u64::try_from(
            (u128::from(scaled) * u128::from(original) + u128::from(WHOLE / 2)) / u128::from(WHOLE),
        )
        .ok()?
    } else {
        n
    };
    (1..=MAX_PIXELS).contains(&result).then_some(result as u32)
}

fn format_dimension(pixels: u32, percent: bool, original: u32) -> String {
    if !percent {
        return pixels.to_string();
    }
    let original = u64::from(original);
    let scale = (u64::from(pixels) * WHOLE + original / 2) / original;
    let (whole, frac) = (scale / DECIMALS, scale % DECIMALS);
    if frac == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{frac:06}")
            .trim_end_matches('0')
            .to_owned()
    }
}

fn index(axis: SizeAxis) -> usize {
    match axis {
        SizeAxis::Width => 0,
        SizeAxis::Height => 1,
    }
}

/// A ratio is fixed when a preset is chosen or linking is enabled. Repeated
/// edits are always measured against that ratio, not the rounded previous size.
#[derive(Clone, Copy)]
pub struct Dimensions {
    original: [u32; 2],
    draft: [Option<u32>; 2],
    ratio: Option<AspectRatio>,
    percent: bool,
}
impl Dimensions {
    /// The host must first verify the frozen image.
    pub fn new(original: [u32; 2]) -> Option<Self> {
        acceptable(original).then(|| Self {
            original,
            draft: original.map(Some),
            ratio: Some(AspectRatio::new(original[0].into(), original[1].into())),
            percent: false,
        })
    }
    pub fn original(self) -> [u32; 2] {
        self.original
    }
    pub fn percent(self) -> bool {
        self.percent
    }
    pub fn locked(self) -> bool {
        self.ratio.is_some()
    }
    pub fn size(self) -> Option<[u32; 2]> {
        let size = [self.draft[0]?, self.draft[1]?];
        acceptable(size).then_some(size)
    }
    pub fn toggle_unit(&mut self) {
        self.percent = !self.percent;
    }
    pub fn toggle_lock(&mut self) {
        self.ratio = if self.locked() {
            None
        } else {
            self.size()
                .map(|[w, h]| AspectRatio::new(w.into(), h.into()))
        };
    }
    pub fn select(&mut self, size: [u32; 2], locked: bool) -> bool {
        if !acceptable(size) {
            return false;
        }
        self.draft = size.map(Some);
        self.ratio = locked.then(|| AspectRatio::new(size[0].into(), size[1].into()));
        true
    }
    pub fn reset(&mut self) {
        self.select(self.original, true);
    }
    pub fn text(self, axis: SizeAxis) -> String {
        let ix = index(axis);
        self.draft[ix].map_or_else(String::new, |p| {
            format_dimension(p, self.percent, self.original[ix])
        })
    }
    pub fn edit(&mut self, axis: SizeAxis, text: &str) {
        let ix = index(axis);
        let value = parse(text, self.percent, self.original[ix]);
        self.draft[ix] = value;
        if let Some(ratio) = self.ratio {
            self.draft[1 - ix] = value.and_then(|n| {
                let (w, h) = ratio.dimensions(axis, n.into());
                let other = [w, h][1 - ix];
                (1..=MAX_PIXELS).contains(&other).then_some(other as u32)
            });
        }
    }
}

/// Includes only explicitly fixed sizes. Capture delay and screen position
/// must never affect the output pixels.
pub fn named_sizes(presets: &CustomPresets) -> impl Iterator<Item = (u64, &str, [u32; 2], bool)> {
    presets.entries.iter().filter_map(|entry| {
        let p = entry.parameters;
        let size = [p.size.0, p.size.1];
        (p.fixed_size && acceptable(size)).then_some((
            entry.id,
            entry.title.as_str(),
            size,
            p.locked,
        ))
    })
}

/// Stored only in the separate, versioned save-paths document.
#[derive(Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavePaths {
    pub entries: Vec<paths::Tag>,
}
impl SavePaths {
    pub fn valid(&self) -> bool {
        if self.entries.len() > 32 {
            return false;
        }
        let mut checked = Vec::new();
        for tag in &self.entries {
            if paths::apply(
                &mut checked,
                &paths::Edit::Save {
                    previous: None,
                    tag: tag.clone(),
                },
            )
            .is_err()
            {
                return false;
            }
        }
        checked == self.entries
    }
    pub fn changed(&self, edit: &paths::Edit) -> Option<Self> {
        let mut next = self.clone();
        paths::apply(&mut next.entries, edit).ok()?;
        next.valid().then_some(next)
    }
}

#[cfg(test)]
mod tests;
