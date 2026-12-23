use super::*;
use crate::annotation_erase::EraseRegion;
use crate::{
    Bounds, CaptureFrame, Extra, Kind, MAX_DOCUMENT_BYTES, MAX_OBJECTS, MAX_POINTS,
    annotation_render::{mosaic, mosaic_lens},
    composition::{MAX_OVERLAY_BYTES, MAX_REGIONS},
};
use std::mem::{size_of, size_of_val};

const TILE: i32 = 256;
const MAX_TILES: u64 = 512;
const SOURCE_LIMIT: usize = 64 * 1024 * 1024;

pub(super) struct Plan {
    pub capture: Arc<CaptureFrame>,
    pub cells: Vec<Cell>,
}

pub(super) struct Cell {
    pub bounds: Rect,
    pub desktop: bool,
    pub ink: bool,
    pub dynamic: bool,
}

fn extent(doc: &Session, region: Rect, scale: f32) -> Option<Rect> {
    if !doc.has_content() {
        return None;
    }
    let mut empty = Session::new();
    empty.displays.clone_from(&doc.displays);
    empty.spotlight_opacity = doc.spotlight_opacity;
    crate::damage(&empty, doc, region, scale)
}

fn physical(rect: Bounds) -> Result<Rect> {
    if ![rect.left, rect.top, rect.right, rect.bottom]
        .into_iter()
        .all(|n| n.abs() <= 16_777_216.)
    {
        return Err(Error::new("Invalid recording geometry"));
    }
    Ok(Rect::new(
        rect.left.floor() as i32,
        rect.top.floor() as i32,
        rect.right.ceil() as i32,
        rect.bottom.ceil() as i32,
    ))
}

struct Builder {
    region: Rect,
    inputs: Vec<Rect>,
    outputs: Vec<Rect>,
    retained: usize,
    scratch: usize,
}

// Mosaic cells retain their own geometry. A winding brush can cross many
// cells, each of which also clones earlier non-destructive eraser paths.
fn geometry_bytes(object: &crate::Object) -> usize {
    size_of::<crate::Object>()
        + size_of_val(object.points.as_slice())
        + size_of_val(object.erased.as_slice())
        + object
            .erased
            .iter()
            .map(|coverage| match &coverage.region {
                EraseRegion::Brush { points, .. } => size_of_val(points.as_slice()),
                _ => 0,
            })
            .sum::<usize>()
}

impl Builder {
    fn charge(&mut self, retained: usize, scratch: usize) -> Result<()> {
        self.retained = self.retained.saturating_add(retained);
        self.scratch = self.scratch.max(scratch);
        if self.retained.saturating_add(self.scratch) > MAX_OVERLAY_BYTES {
            return Err(Error::new("Recording layers exceed memory budget"));
        }
        Ok(())
    }

    fn effect(&mut self, input: Rect, output: Rect) -> Result<()> {
        if self.inputs.len() >= MAX_REGIONS {
            return Err(Error::new("Too many recording effect regions"));
        }
        self.inputs.push(input);
        self.outputs.push(output);
        Ok(())
    }

    fn add(&mut self, doc: &Session) -> Result<()> {
        if doc.objects.len() > MAX_OBJECTS || doc.image_snapshot_bytes() > MAX_DOCUMENT_BYTES {
            return Err(Error::new("Invalid recording document"));
        }
        self.charge(doc.image_snapshot_bytes() as usize, 0)?;
        for object in &doc.objects {
            let shape = physical(object.bounds)?;
            if object.points.len() > MAX_POINTS
                || object
                    .points
                    .iter()
                    .any(|&(x, y)| !(x.abs() <= 16_777_216. && y.abs() <= 16_777_216.))
                || !object.style.width.is_finite()
            {
                return Err(Error::new("Invalid recording stroke"));
            }
            match &object.extra {
                Extra::Mosaic(settings) => {
                    if !matches!(object.kind, Kind::MosaicArea | Kind::MosaicBrush)
                        || !shape.valid()
                        || !(0.25..=16.).contains(&settings.creation_scale)
                        || !settings.diameter.is_finite()
                        || settings.diameter <= 0.
                        || settings.strength > 100
                        || (settings.strength > 0 && settings.id == 0)
                        || (object.kind == Kind::MosaicBrush && object.points.is_empty())
                    {
                        return Err(Error::new("Invalid recording privacy mask"));
                    }
                    let geometry = geometry_bytes(object);
                    for (output, sample) in mosaic::work_regions(object, &[self.region]) {
                        // Include sampled and filtered data, mask and a copy
                        // of the brush path per cell. The largest scratch area
                        // is reused sequentially by both documents.
                        let bytes = sample.pixel_bytes()?;
                        self.charge(bytes * 3 + geometry, bytes * 9)?;
                        self.effect(sample, output)?;
                    }
                }
                Extra::Magnifier { output, zoom, .. } => {
                    if object.kind != Kind::Magnifier || !(1.0..=8.0).contains(zoom) {
                        return Err(Error::new("Invalid recording lens"));
                    }
                    let output = physical(*output)?;
                    if !output.valid() || !shape.valid() {
                        return Err(Error::new("Invalid recording lens geometry"));
                    }
                    let Some(visible) = output.intersection(self.region) else {
                        continue;
                    };
                    let mut inputs =
                        mosaic_lens::sources(std::slice::from_ref(object), self.region);
                    let sample = inputs.pop().ok_or(Error::new("Missing lens source"))?;
                    // A positioned lens is an explicit sample, unlike filter
                    // padding. Never invent source pixels or reach outside
                    // the approved rectangle to satisfy it.
                    if !self.region.contains_rect(sample) {
                        return Err(Error::new("Lens source outside recording area"));
                    }
                    let work = shape.pixel_bytes()?.max(output.pixel_bytes()?);
                    self.charge(0, work * 4)?;
                    self.effect(sample, visible)?;
                }
                _ if matches!(
                    object.kind,
                    Kind::MosaicArea | Kind::MosaicBrush | Kind::Magnifier
                ) =>
                {
                    return Err(Error::new("Missing recording effect settings"));
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl Plan {
    pub fn new(desktop: Option<&Session>, ink: &Session, region: Rect, scale: f32) -> Result<Self> {
        let bytes = region.pixel_bytes()?;
        if !(0.25..=16.).contains(&scale)
            || bytes > SOURCE_LIMIT
            || [region.left, region.top, region.right, region.bottom]
                .into_iter()
                .any(|n| n.unsigned_abs() > 16_777_216)
        {
            return Err(Error::new("Invalid recording region"));
        }
        let mut builder = Builder {
            region,
            inputs: Vec::new(),
            outputs: Vec::new(),
            retained: bytes * 2,
            scratch: 0,
        };
        if let Some(doc) = desktop {
            builder.add(doc)?;
        }
        let lower_regions = builder.outputs.len();
        builder.add(ink)?;
        builder.inputs.sort_unstable_by_key(|r| {
            std::cmp::Reverse(u64::from(r.width()) * u64::from(r.height()))
        });
        let mut regions: Vec<Raster> = Vec::new();
        for area in std::mem::take(&mut builder.inputs) {
            if regions.iter().any(|r| r.bounds.contains_rect(area)) {
                continue;
            }
            builder.charge(area.pixel_bytes()?, 0)?;
            regions.push(Raster {
                bounds: area,
                pixels: Vec::new(),
            });
        }
        let mut cells = Vec::new();
        if desktop.is_some() || ink.has_content() {
            let (lower, upper) = builder.outputs.split_at(lower_regions);
            let base = desktop.and_then(|doc| extent(doc, region, scale));
            let top = extent(ink, region, scale);
            let mut step = TILE;
            while u64::from(region.width().div_ceil(step as u32))
                * u64::from(region.height().div_ceil(step as u32))
                > MAX_TILES
            {
                step *= 2;
            }
            for y in (region.top..region.bottom).step_by(step as usize) {
                for x in (region.left..region.right).step_by(step as usize) {
                    let bounds = Rect::new(
                        x,
                        y,
                        (x + step).min(region.right),
                        (y + step).min(region.bottom),
                    );
                    let overlaps = |area: Rect| bounds.intersection(area).is_some();
                    let bottom_effect = lower.iter().copied().any(overlaps);
                    let top_effect = upper.iter().copied().any(overlaps);
                    let desktop = bottom_effect || base.is_some_and(overlaps);
                    let ink = top_effect || top.is_some_and(overlaps);
                    if desktop || ink {
                        cells.push(Cell {
                            bounds,
                            desktop,
                            ink,
                            dynamic: bottom_effect || top_effect,
                        });
                    }
                }
            }
        }
        Ok(Self {
            capture: Arc::new(CaptureFrame {
                revision: 1,
                serial: 0,
                regions,
            }),
            cells,
        })
    }

    pub fn refresh(&mut self, region: Rect, bgra: &[u8], cancel: &AtomicBool) -> Result<bool> {
        if self.capture.regions.is_empty() {
            return Ok(false);
        }
        let capture =
            Arc::get_mut(&mut self.capture).ok_or(Error::new("Recording sample still in use"))?;
        let mut changed = false;
        for raster in &mut capture.regions {
            changed |= update(raster, region, bgra, cancel)?;
        }
        if changed {
            capture.serial = capture.serial.wrapping_add(1);
        }
        Ok(changed)
    }
}

/// Filter halos replicate the nearest authorized edge. All offsets into the
/// caller's slice are local to the recording, including on negative monitors.
fn update(raster: &mut Raster, region: Rect, bgra: &[u8], cancel: &AtomicBool) -> Result<bool> {
    let area = raster.bounds;
    let stride = region.width() as usize * 4;
    let pitch = area.width() as usize * 4;
    let mut changed = raster.pixels.is_empty();
    if changed {
        let bytes = area.pixel_bytes()?;
        raster
            .pixels
            .try_reserve_exact(bytes)
            .map_err(|_| Error::new("Recording sample allocation failed"))?;
        raster.pixels.resize(bytes, 0);
    }
    for (y, row) in (area.top..area.bottom).zip(raster.pixels.chunks_exact_mut(pitch)) {
        check(cancel)?;
        let y = (y.clamp(region.top, region.bottom - 1) - region.top) as usize;
        let src = &bgra[y * stride..(y + 1) * stride];
        for (x, pixel) in (area.left..area.right).zip(row.as_chunks_mut::<4>().0) {
            let x = (x.clamp(region.left, region.right - 1) - region.left) as usize;
            // NV12 encodes RGB regardless of the fourth byte. Respect
            // that same contract in the filter or an X=0 mask can leak RGB.
            let [b, g, r, _] = src.as_chunks::<4>().0[x];
            let rgba = [r, g, b, 255];
            changed |= *pixel != rgba;
            *pixel = rgba;
        }
    }
    Ok(changed)
}
