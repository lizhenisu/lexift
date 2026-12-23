//! Rasterizes the transient annotation document into a transparent monitor surface.
#[path = "mosaic.rs"]
pub(crate) mod mosaic;
#[path = "mosaic_lens.rs"]
pub(crate) mod mosaic_lens;
#[path = "mosaic_worker.rs"]
pub(crate) mod mosaic_worker;
use crate::annotation_scene::Document;
use crate::{
    annotation::{Bounds, Endpoint, Extra, Kind, MagnifierConnector, Object, Session},
    geometry::Rect,
};
use tiny_skia::{
    BlendMode, FillRule, FilterQuality, Mask, Paint, Path, PathBuilder, Pixmap, PixmapPaint,
    Rect as SkRect, Stroke, StrokeDash, Transform,
};

fn path(bounds: Bounds, kind: Kind, rounding: f32, monitor: Rect) -> Option<Path> {
    let (l, t, r, b) = (
        bounds.left - monitor.left as f32,
        bounds.top - monitor.top as f32,
        bounds.right - monitor.left as f32,
        bounds.bottom - monitor.top as f32,
    );
    let rect = SkRect::from_ltrb(l, t, r, b)?;
    if matches!(kind, Kind::Ellipse | Kind::SpotlightEllipse) {
        return PathBuilder::from_oval(rect);
    }
    let radius = rounding
        .min(bounds.width() / 2.)
        .min(bounds.height() / 2.)
        .max(0.);
    if radius < 0.5 {
        return Some(PathBuilder::from_rect(rect));
    }
    let k = 0.552_284_8 * radius;
    let mut p = PathBuilder::new();
    p.move_to(l + radius, t);
    p.line_to(r - radius, t);
    p.cubic_to(r - radius + k, t, r, t + radius - k, r, t + radius);
    p.line_to(r, b - radius);
    p.cubic_to(r, b - radius + k, r - radius + k, b, r - radius, b);
    p.line_to(l + radius, b);
    p.cubic_to(l + radius - k, b, l, b - radius + k, l, b - radius);
    p.line_to(l, t + radius);
    p.cubic_to(l, t + radius - k, l + radius - k, t, l + radius, t);
    p.close();
    p.finish()
}

fn color_paint(color: [u8; 3]) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(color[0], color[1], color[2], 255);
    p.anti_alias = true;
    p
}

fn line_pattern(dash: u8, width: f32, round_caps: bool) -> Option<StrokeDash> {
    // Rounded ends already add one stroke width over the whole segment.
    // A full-width on/off pattern would join consecutive dots at the center.
    let dot = if round_caps { 0.05 * width } else { width };
    let gap = 2. * width;
    let long = 3. * width;
    let intervals = match dash {
        1 => vec![long, gap],
        2 => vec![dot, if round_caps { gap } else { width }],
        3 => vec![long, gap, dot, gap],
        4 => vec![long, gap, dot, gap, dot, gap],
        _ => return None,
    };
    StrokeDash::new(intervals, 0.)
}

fn draw_brush(pixmap: &mut Pixmap, object: &Object, monitor: Rect, scale: f32) {
    let Some(&(x, y)) = object.points.first() else {
        return;
    };
    let mut paint = color_paint(object.style.color);
    if object.kind == Kind::HighlightLine {
        let [r, g, b] = object.style.color;
        paint.set_color_rgba8(r, g, b, 77);
    }
    let width = object.style.width * scale;
    if object.points.iter().all(|p| (p.0 - x).hypot(p.1 - y) < 0.1) {
        if let Some(circle) =
            PathBuilder::from_circle(x - monitor.left as f32, y - monitor.top as f32, width / 2.)
        {
            pixmap.fill_path(
                &circle,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        return;
    }
    let mut builder = PathBuilder::new();
    builder.move_to(x - monitor.left as f32, y - monitor.top as f32);
    for &(x, y) in &object.points[1..] {
        builder.line_to(x - monitor.left as f32, y - monitor.top as f32);
    }
    let Some(path) = builder.finish() else { return };
    let dash = if object.kind == Kind::HighlightLine {
        0
    } else {
        object.style.dash
    };
    pixmap.stroke_path(
        &path,
        &paint,
        &Stroke {
            width,
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            dash: line_pattern(dash, width, true),
            ..Stroke::default()
        },
        Transform::identity(),
        None,
    );
}

fn draw_object(pixmap: &mut Pixmap, object: &Object, monitor: Rect, scale: f32) {
    if object.image_basis != Default::default()
        && matches!(object.kind, Kind::Text | Kind::Sequence)
    {
        draw_content_object(pixmap, object, monitor, scale, None);
        return;
    }
    if matches!(
        object.kind,
        Kind::Rectangle | Kind::Ellipse | Kind::HighlightRectangle
    ) {
        // Fixed-point curve clipping must not depend on an asset's cropped
        // origin; otherwise a shape crossing displays acquires different AA.
        let padding = object.style.width.max(1.) * scale * 5. + 2.;
        let geometry = Rect {
            left: (object.bounds.left - padding).floor() as i32,
            top: (object.bounds.top - padding).floor() as i32,
            right: (object.bounds.right + padding).ceil() as i32,
            bottom: (object.bounds.bottom + padding).ceil() as i32,
        };
        crate::annotation_path::draw_cells(pixmap, monitor, geometry, |tile, origin| {
            draw_object_content(tile, object, origin, scale);
        });
    } else {
        draw_object_content(pixmap, object, monitor, scale);
    }
}

fn draw_object_content(pixmap: &mut Pixmap, object: &Object, monitor: Rect, scale: f32) {
    if matches!(object.kind, Kind::StickerArea | Kind::StickerBrush) {
        crate::annotation_sticker::draw(pixmap, object, monitor);
        return;
    }
    if object.kind == Kind::Sequence {
        crate::annotation_sequence::draw(pixmap, object, monitor);
        if let Some(arrow) = object.text_link_arrow() {
            draw_line_annotation(pixmap, &arrow, monitor, scale);
        }
        return;
    }
    if object.kind == Kind::Text {
        crate::annotation_text::draw_text(pixmap, object, monitor, scale);
        if let Some(arrow) = object.text_link_arrow() {
            draw_line_annotation(pixmap, &arrow, monitor, scale);
        }
        return;
    }
    if matches!(object.kind, Kind::Arrow | Kind::Polyline) {
        draw_line_annotation(pixmap, object, monitor, scale);
        return;
    }
    if object.kind == Kind::Magnifier {
        return;
    }
    if matches!(object.kind, Kind::Pencil | Kind::HighlightLine) {
        draw_brush(pixmap, object, monitor, scale);
        return;
    }
    let Some(path) = path(
        object.bounds,
        object.kind,
        object.style.rounding * scale,
        monitor,
    ) else {
        return;
    };
    let mut paint = color_paint(object.style.color);
    if object.kind == Kind::HighlightRectangle {
        let [r, g, b] = object.style.color;
        paint.set_color_rgba8(r, g, b, 77);
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        return;
    }
    if object.style.fill && !object.kind.is_spotlight() {
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    if object.style.outline && (!object.style.fill || object.kind.is_spotlight()) {
        let width = (object.style.width * scale).max(1.);
        let stroke = Stroke {
            width,
            dash: line_pattern(object.style.dash, width, false),
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
}

/// Render only the current bounded tile in glyph-local coordinates. This is not a full-image cache.
pub(crate) fn glyph_layer(
    frame: &mut Pixmap,
    object: &Object,
    viewport: Rect,
    draw: impl FnOnce(&mut Pixmap, Rect),
) {
    if object.image_basis == Default::default() {
        draw(frame, viewport);
        return;
    }
    let corners = [
        (viewport.left as f32, viewport.top as f32),
        (viewport.right as f32, viewport.top as f32),
        (viewport.left as f32, viewport.bottom as f32),
        (viewport.right as f32, viewport.bottom as f32),
    ]
    .map(|p| object.local_point(p));
    let local = Rect {
        left: corners
            .iter()
            .map(|p| p.0)
            .fold(f32::INFINITY, f32::min)
            .floor() as i32
            - 1,
        top: corners
            .iter()
            .map(|p| p.1)
            .fold(f32::INFINITY, f32::min)
            .floor() as i32
            - 1,
        right: corners
            .iter()
            .map(|p| p.0)
            .fold(f32::NEG_INFINITY, f32::max)
            .ceil() as i32
            + 1,
        bottom: corners
            .iter()
            .map(|p| p.1)
            .fold(f32::NEG_INFINITY, f32::max)
            .ceil() as i32
            + 1,
    };
    let Some(mut tile) = Pixmap::new(
        (local.right - local.left) as u32,
        (local.bottom - local.top) as u32,
    ) else {
        return;
    };
    draw(&mut tile, local);
    let [a, b, c, d] = object.image_basis.matrix();
    let at = object.image_point((local.left as f32, local.top as f32));
    frame.draw_pixmap(
        0,
        0,
        tile.as_ref(),
        &PixmapPaint {
            quality: FilterQuality::Nearest,
            ..Default::default()
        },
        Transform::from_row(
            a as f32,
            c as f32,
            b as f32,
            d as f32,
            at.0 - viewport.left as f32,
            at.1 - viewport.top as f32,
        ),
        None,
    );
}

pub(crate) fn draw_content_object(
    pixmap: &mut Pixmap,
    object: &Object,
    monitor: Rect,
    scale: f32,
    reference: Option<&str>,
) {
    if object.image_basis != Default::default()
        && matches!(object.kind, Kind::Text | Kind::Sequence)
    {
        let mut local = object.clone();
        local.image_basis = Default::default();
        glyph_layer(pixmap, object, monitor, |frame, view| {
            draw_content_object(frame, &local, view, scale, reference)
        });
        return;
    }
    if object.kind == Kind::Text && reference.is_some() {
        crate::annotation_text::draw_text_with_reference(pixmap, object, monitor, scale, reference);
        if let Some(arrow) = object.text_link_arrow() {
            draw_line_annotation(pixmap, &arrow, monitor, scale);
        }
    } else {
        draw_object(pixmap, object, monitor, scale);
    }
}

fn annotate_point(point: (f32, f32), monitor: Rect) -> (f32, f32) {
    (point.0 - monitor.left as f32, point.1 - monitor.top as f32)
}

fn tip_size(width: f32) -> f32 {
    (width * 3.).clamp(9., 38.)
}

fn tip_outline(width: f32) -> f32 {
    (width * 0.6).clamp(1., tip_size(width) * 0.16)
}

// Stop the rounded shaft at the outline instead of painting through a
// hollow symbol. This preserves existing pixels without erasing other marks.
fn tip_inset(endpoint: Endpoint, width: f32) -> f32 {
    let size = tip_size(width);
    let reach = match endpoint {
        Endpoint::FilledArrow => return (width * 1.3).min(size * 0.75),
        Endpoint::OpenArrow => return (width * 0.7).min(size * 0.45),
        Endpoint::Arrow => size,
        Endpoint::OpenCircle => size * 0.42,
        Endpoint::OpenDiamond => size * 0.5,
        _ => return 0.,
    };
    reach + (width - tip_outline(width)) * 0.5
}

/// Walk the interpolated segments at one end only. Short segments near
/// Bézier endpoints may be smaller than the symbol at the current zoom.
fn shaft_limit(
    mut points: impl Iterator<Item = (f32, f32)>,
    mut inset: f32,
) -> Option<(usize, f32, (f32, f32))> {
    let mut from = points.next()?;
    if inset == 0. {
        return Some((0, 0., from));
    }
    for (index, to) in points.enumerate() {
        let dx = to.0 - from.0;
        let dy = to.1 - from.1;
        let distance = dx.hypot(dy);
        if distance > 0. && distance >= inset {
            let t = inset / distance;
            return Some((index, t, (from.0 + t * dx, from.1 + t * dy)));
        }
        inset -= distance;
        from = to;
    }
    None
}

fn draw_endpoint(
    pixmap: &mut Pixmap,
    point: (f32, f32),
    direction: (f32, f32),
    endpoint: Endpoint,
    width: f32,
    color: [u8; 3],
    monitor: Rect,
) {
    if endpoint == Endpoint::None {
        return;
    }
    let (x, y) = annotate_point(point, monitor);
    let length = direction.0.hypot(direction.1).max(0.001);
    let (ux, uy) = (direction.0 / length, direction.1 / length);
    let (vx, vy) = (-uy, ux);
    let size = tip_size(width);
    let mut builder = PathBuilder::new();
    let (fill, close) = match endpoint {
        Endpoint::Circle | Endpoint::OpenCircle => {
            if let Some(circle) = PathBuilder::from_circle(x, y, size * 0.42) {
                let paint = color_paint(color);
                if endpoint == Endpoint::Circle {
                    pixmap.fill_path(
                        &circle,
                        &paint,
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                } else {
                    pixmap.stroke_path(
                        &circle,
                        &paint,
                        &Stroke {
                            width: tip_outline(width),
                            ..Stroke::default()
                        },
                        Transform::identity(),
                        None,
                    );
                }
            }
            return;
        }
        Endpoint::Bar => {
            builder.move_to(x + vx * size * 0.5, y + vy * size * 0.5);
            builder.line_to(x - vx * size * 0.5, y - vy * size * 0.5);
            (false, false)
        }
        Endpoint::Diamond | Endpoint::OpenDiamond => {
            builder.move_to(x + ux * size * 0.5, y + uy * size * 0.5);
            builder.line_to(x + vx * size * 0.3, y + vy * size * 0.3);
            builder.line_to(x - ux * size * 0.5, y - uy * size * 0.5);
            builder.line_to(x - vx * size * 0.3, y - vy * size * 0.3);
            (endpoint == Endpoint::Diamond, true)
        }
        Endpoint::OpenArrow | Endpoint::Arrow | Endpoint::FilledArrow => {
            let back = (x - ux * size, y - uy * size);
            builder.move_to(back.0 + vx * size * 0.45, back.1 + vy * size * 0.45);
            builder.line_to(x, y);
            builder.line_to(back.0 - vx * size * 0.45, back.1 - vy * size * 0.45);
            (
                endpoint == Endpoint::FilledArrow,
                endpoint != Endpoint::OpenArrow,
            )
        }
        Endpoint::None => return,
    };
    if close {
        builder.close();
    }
    if let Some(path) = builder.finish() {
        let paint = color_paint(color);
        if fill {
            pixmap.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        } else {
            pixmap.stroke_path(
                &path,
                &paint,
                &Stroke {
                    width: match endpoint {
                        Endpoint::OpenDiamond | Endpoint::Arrow => tip_outline(width),
                        _ => width.max(1.),
                    },
                    line_join: tiny_skia::LineJoin::Round,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
    }
}

fn draw_line_annotation(pixmap: &mut Pixmap, object: &Object, monitor: Rect, scale: f32) {
    let points = object.stroke_points();
    draw_line_annotation_prepared(pixmap, object, monitor, scale, &points);
}

/// Draw a previously interpolated centerline. Keep viewport-local path arithmetic
/// and endpoint construction identical to uncached rendering.
pub(crate) fn draw_line_annotation_prepared(
    pixmap: &mut Pixmap,
    object: &Object,
    monitor: Rect,
    scale: f32,
    points: &[(f32, f32)],
) {
    if points.len() < 2 {
        return;
    }
    let (start, end, head) = match object.extra {
        Extra::Arrow {
            start, end, head, ..
        } => (start, end, head),
        Extra::Polyline {
            start, end, head, ..
        } => (start, end, head),
        _ => (Endpoint::None, Endpoint::None, false),
    };
    let size = (object.style.width * scale).max(1.);
    let filled = object.style.fill && object.kind == Kind::Polyline;
    let cut = |tip| {
        if head && !filled {
            tip_inset(tip, size)
        } else {
            0.
        }
    };
    let first = shaft_limit(points.iter().copied(), cut(start));
    let last = shaft_limit(points.iter().rev().copied(), cut(end));
    if let (Some((i, t, a)), Some((j, u, b))) = (first, last)
        && (i + j < points.len() - 2 || (i + j == points.len() - 2 && t + u < 1.))
    {
        let mut builder = PathBuilder::new();
        let (x, y) = annotate_point(a, monitor);
        builder.move_to(x, y);
        for &point in &points[i + 1..points.len() - 1 - j] {
            let (x, y) = annotate_point(point, monitor);
            builder.line_to(x, y);
        }
        let (x, y) = annotate_point(b, monitor);
        builder.line_to(x, y);
        if filled && points.len() >= 3 {
            builder.close();
        }
        if let Some(path) = builder.finish() {
            let paint = color_paint(object.style.color);
            if filled {
                pixmap.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            } else {
                pixmap.stroke_path(
                    &path,
                    &paint,
                    &Stroke {
                        width: size,
                        line_cap: tiny_skia::LineCap::Round,
                        line_join: tiny_skia::LineJoin::Round,
                        dash: line_pattern(object.style.dash, size, true),
                        ..Stroke::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
        }
    }
    let a = points[0];
    let b = points[1];
    if head {
        draw_endpoint(
            pixmap,
            a,
            (a.0 - b.0, a.1 - b.1),
            start,
            size,
            object.style.color,
            monitor,
        );
    }
    let n = points.len();
    let a = points[n - 1];
    let b = points[n - 2];
    if head {
        draw_endpoint(
            pixmap,
            a,
            (a.0 - b.0, a.1 - b.1),
            end,
            size,
            object.style.color,
            monitor,
        );
    }
}

/// Intersects the center-to-center ray with a rectangular or elliptical frame.
fn frame_anchor(bounds: Bounds, ellipse: bool, toward: (f32, f32)) -> (f32, f32) {
    let center = (
        (bounds.left + bounds.right) / 2.,
        (bounds.top + bounds.bottom) / 2.,
    );
    let (dx, dy) = (toward.0 - center.0, toward.1 - center.1);
    let (rx, ry) = (
        (bounds.width() / 2.).max(0.5),
        (bounds.height() / 2.).max(0.5),
    );
    if dx.abs() + dy.abs() < f32::EPSILON {
        return center;
    }
    let distance = if ellipse {
        1. / ((dx / rx).powi(2) + (dy / ry).powi(2)).sqrt()
    } else {
        (rx / dx.abs().max(f32::EPSILON)).min(ry / dy.abs().max(f32::EPSILON))
    };
    (center.0 + dx * distance, center.1 + dy * distance)
}

fn inside_frame(bounds: Bounds, ellipse: bool, point: (f32, f32)) -> bool {
    let center = (
        (bounds.left + bounds.right) / 2.,
        (bounds.top + bounds.bottom) / 2.,
    );
    let x = (point.0 - center.0) / (bounds.width() / 2.).max(0.5);
    let y = (point.1 - center.1) / (bounds.height() / 2.).max(0.5);
    if ellipse {
        x * x + y * y <= 1. + f32::EPSILON
    } else {
        x.abs() <= 1. + f32::EPSILON && y.abs() <= 1. + f32::EPSILON
    }
}

/// The connector must stop at the output frame and disappear when its source is covered.
fn magnifier_connector_segment(
    source: Bounds,
    output: Bounds,
    ellipse: bool,
    connector: MagnifierConnector,
) -> Option<((f32, f32), (f32, f32))> {
    if connector == MagnifierConnector::None {
        return None;
    }
    let source_center = (
        (source.left + source.right) / 2.,
        (source.top + source.bottom) / 2.,
    );
    if inside_frame(output, ellipse, source_center) {
        return None;
    }
    let output_center = (
        (output.left + output.right) / 2.,
        (output.top + output.bottom) / 2.,
    );
    let start = if connector == MagnifierConnector::Frame {
        frame_anchor(source, ellipse, output_center)
    } else {
        source_center
    };
    if inside_frame(output, ellipse, start) {
        return None;
    }
    Some((start, frame_anchor(output, ellipse, source_center)))
}

/// Borrowed layer range plus composition policy. Preserve source indices even
/// when a lens excludes other lenses or later effects from its sampled marks.
#[derive(Clone, Copy)]
struct LayerScope<'a> {
    document: Document<'a>,
    limit: usize,
    interaction: bool,
    lens_index: Option<usize>,
}

impl<'a> LayerScope<'a> {
    fn objects(self) -> impl ExactSizeIterator<Item = &'a Object> {
        self.document.objects().take(self.limit)
    }
}

/// Composites only Lexift marks. The native magnifier always excludes every
/// annotation HWND, preventing its own guide and handles from being sampled.
fn draw_magnified_marks(
    pixmap: &mut Pixmap,
    session: &Session,
    scope: LayerScope<'_>,
    draft: Option<&Object>,
    object: &Object,
    monitor: Rect,
    effects: Option<mosaic_worker::View<'_>>,
) -> Option<()> {
    let Extra::Magnifier {
        output,
        ellipse,
        antialias,
        erase_annotations,
        ..
    } = object.extra
    else {
        return Some(());
    };
    if erase_annotations
        || output.right <= monitor.left as f32
        || output.left >= monitor.right as f32
        || output.bottom <= monitor.top as f32
        || output.top >= monitor.bottom as f32
    {
        return Some(());
    }
    let source = object.bounds;
    let sample = Rect {
        left: source.left.floor() as i32,
        top: source.top.floor() as i32,
        right: source.right.ceil() as i32,
        bottom: source.bottom.ceil() as i32,
    };
    let width = (output.right.ceil() - output.left.floor()) as u32;
    let height = (output.bottom.ceil() - output.top.floor()) as u32;
    if width == 0 || height == 0 || width as u64 * height as u64 > 40_000_000 {
        return None;
    }
    let draft = draft.filter(|o| {
        !matches!(
            o.kind,
            Kind::Magnifier | Kind::MosaicArea | Kind::MosaicBrush
        )
    });
    if scope.limit == 0 && draft.is_none() && session.watermark.is_none() {
        return Some(());
    }
    let mut sampled =
        render_effect_layers(session, scope, sample, 1., draft, None, None, effects, None)?;
    if let Some(peer) = effects.and_then(|v| v.peer)
        && !matches!(peer, mosaic_worker::Peer::Solo)
    {
        // Ordinary marks on both sides participate. A magnifier may only
        // include earlier mosaics. No lens samples another lens.
        let (other, lower) = match peer {
            mosaic_worker::Peer::Desktop(doc, below) => (doc, Some(below)),
            mosaic_worker::Peer::Recording(doc) => (doc, None),
            mosaic_worker::Peer::Solo => unreachable!(),
        };
        let mut marks = render_effect_layers(
            other,
            LayerScope {
                document: other.into(),
                limit: other.objects.len(),
                interaction: false,
                lens_index: Some(if lower.is_some() {
                    other.objects.len()
                } else {
                    0
                }),
            },
            sample,
            1.,
            None,
            None,
            None,
            lower.map(Into::into),
            None,
        )?;
        if lower.is_some() {
            std::mem::swap(&mut sampled, &mut marks);
        }
        sampled.draw_pixmap(
            0,
            0,
            marks.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    let mut enlarged = Pixmap::new(width, height)?;
    let paint = PixmapPaint {
        quality: if antialias {
            FilterQuality::Bilinear
        } else {
            FilterQuality::Nearest
        },
        ..PixmapPaint::default()
    };
    enlarged.draw_pixmap(
        0,
        0,
        sampled.as_ref(),
        &paint,
        Transform::from_scale(
            width as f32 / sampled.width() as f32,
            height as f32 / sampled.height() as f32,
        ),
        None,
    );
    if ellipse
        && let (Some(mut mask), Some(rect)) = (
            Mask::new(width, height),
            SkRect::from_xywh(0., 0., width as f32, height as f32),
        )
        && let Some(oval) = PathBuilder::from_oval(rect)
    {
        mask.fill_path(&oval, FillRule::Winding, true, Transform::identity());
        enlarged.apply_mask(&mask);
    }
    pixmap.draw_pixmap(
        output.left.floor() as i32 - monitor.left,
        output.top.floor() as i32 - monitor.top,
        enlarged.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    Some(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MagnifierDrawPart {
    Source,
    Shadow,
    Connector,
    Border,
}
impl MagnifierDrawPart {
    fn coverage(self) -> crate::annotation_erase::ErasePart {
        use crate::annotation_erase::ErasePart;
        match self {
            Self::Source => ErasePart::MagnifierSource,
            Self::Shadow | Self::Border => ErasePart::MagnifierOutput,
            Self::Connector => ErasePart::MagnifierConnector,
        }
    }
}

/// Clip independently moving components in the original decoration paint order.
pub(crate) fn draw_magnifier_overlay(
    pixmap: &mut Pixmap,
    object: &Object,
    monitor: Rect,
    scale: f32,
) {
    if object.erased.is_empty() {
        draw_magnifier_component(pixmap, object, monitor, scale, None);
        return;
    }
    // Reuse one buffer across components; unchanged decorations are cached by the scene.
    let Some(mut layer) = Pixmap::new(pixmap.width(), pixmap.height()) else {
        return;
    };
    for part in [
        MagnifierDrawPart::Source,
        MagnifierDrawPart::Shadow,
        MagnifierDrawPart::Connector,
        MagnifierDrawPart::Border,
    ] {
        layer.fill(tiny_skia::Color::TRANSPARENT);
        draw_magnifier_component(&mut layer, object, monitor, scale, Some(part));
        erase_part(&mut layer, monitor, &object.erased, part.coverage());
        pixmap.draw_pixmap(
            0,
            0,
            layer.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
}

fn draw_magnifier_component(
    pixmap: &mut Pixmap,
    object: &Object,
    monitor: Rect,
    scale: f32,
    part: Option<MagnifierDrawPart>,
) {
    let enabled = |component| part.is_none_or(|part| part == component);
    let Extra::Magnifier {
        output,
        ellipse,
        shadow,
        connector,
        ..
    } = object.extra
    else {
        return;
    };
    let paint = color_paint(object.style.color);
    let width = (object.style.width * scale).max(1.);
    let source = path(
        object.bounds,
        if ellipse {
            Kind::Ellipse
        } else {
            Kind::Rectangle
        },
        0.,
        monitor,
    );
    let destination = path(
        output,
        if ellipse {
            Kind::Ellipse
        } else {
            Kind::Rectangle
        },
        0.,
        monitor,
    );
    if enabled(MagnifierDrawPart::Source)
        && let Some(source) = source
    {
        if connector == MagnifierConnector::Frame {
            pixmap.stroke_path(
                &source,
                &paint,
                &Stroke {
                    width,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        } else {
            let dash = StrokeDash::new(vec![2. * scale, 2. * scale], 0.);
            let mut halo = color_paint([255, 255, 255]);
            halo.set_color_rgba8(255, 255, 255, 190);
            pixmap.stroke_path(
                &source,
                &halo,
                &Stroke {
                    width: (2. * scale).max(1.),
                    dash: dash.clone(),
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
            let mut guide = color_paint([38, 42, 48]);
            guide.set_color_rgba8(38, 42, 48, 220);
            pixmap.stroke_path(
                &source,
                &guide,
                &Stroke {
                    width: scale.max(1.),
                    dash,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
    }
    if enabled(MagnifierDrawPart::Shadow) && shadow {
        draw_magnifier_shadow(pixmap, output, ellipse, monitor, scale);
    }
    if enabled(MagnifierDrawPart::Connector)
        && let Some((start, end)) =
            magnifier_connector_segment(object.bounds, output, ellipse, connector)
        && let Some(line) = {
            let mut b = PathBuilder::new();
            let (x, y) = annotate_point(start, monitor);
            b.move_to(x, y);
            let (x, y) = annotate_point(end, monitor);
            b.line_to(x, y);
            b.finish()
        }
    {
        pixmap.stroke_path(
            &line,
            &paint,
            &Stroke {
                width,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
        if connector == MagnifierConnector::Dot
            && let Some(dot) = PathBuilder::from_circle(
                start.0 - monitor.left as f32,
                start.1 - monitor.top as f32,
                width.max(4.) * 1.3,
            )
        {
            pixmap.fill_path(&dot, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
    if enabled(MagnifierDrawPart::Border)
        && let Some(destination) = destination
    {
        pixmap.stroke_path(
            &destination,
            &paint,
            &Stroke {
                width,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
}

pub(crate) fn draw_magnifier_mask(pixmap: &mut Pixmap, object: &Object, monitor: Rect) {
    let Extra::Magnifier {
        output, ellipse, ..
    } = object.extra
    else {
        return;
    };
    if let Some(shape) = path(
        output,
        if ellipse {
            Kind::Ellipse
        } else {
            Kind::Rectangle
        },
        0.,
        Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
    ) {
        let geometry = Rect {
            left: output.left.floor() as i32,
            top: output.top.floor() as i32,
            right: output.right.ceil() as i32,
            bottom: output.bottom.ceil() as i32,
        };
        crate::annotation_path::paint_coverage(
            pixmap,
            monitor,
            geometry,
            &color_paint([255; 3]),
            |target, origin, white| {
                if let Some(path) =
                    crate::annotation_path::normalize(shape.clone(), Transform::identity(), origin)
                {
                    target.fill_path(&path, white, FillRule::Winding, Transform::identity(), None);
                }
            },
        );
    }
    erase_part(
        pixmap,
        monitor,
        &object.erased,
        crate::annotation_erase::ErasePart::MagnifierOutput,
    );
}

/// Blurs a local shape mask rather than a widened stroke, so the shadow is
/// soft around the whole frame without covering the live content inside it.
fn draw_magnifier_shadow(
    pixmap: &mut Pixmap,
    output: Bounds,
    ellipse: bool,
    monitor: Rect,
    scale: f32,
) {
    let radius = (5. * scale).round().clamp(1., 20.) as usize;
    let offset_x = (2. * scale).round() as i32;
    let offset_y = (3. * scale).round() as i32;
    let padding = (radius * 2) as i32 + offset_x.max(offset_y);
    let left = output.left.floor() as i32 - padding;
    let top = output.top.floor() as i32 - padding;
    let right = output.right.ceil() as i32 + padding;
    let bottom = output.bottom.ceil() as i32 + padding;
    let width = (right - left) as u32;
    let height = (bottom - top) as u32;
    if width == 0 || height == 0 || width as u64 * height as u64 > 10_000_000 {
        return;
    }
    let local = Rect {
        left,
        top,
        right,
        bottom,
    };
    let kind = if ellipse {
        Kind::Ellipse
    } else {
        Kind::Rectangle
    };
    let shifted = Bounds {
        left: output.left + offset_x as f32,
        top: output.top + offset_y as f32,
        right: output.right + offset_x as f32,
        bottom: output.bottom + offset_y as f32,
    };
    let (Some(shifted_path), Some(interior_path)) = (
        path(shifted, kind, 0., local),
        path(output, kind, 0., local),
    ) else {
        return;
    };
    let (Some(mut shadow_mask), Some(mut interior_mask), Some(mut shadow_layer)) = (
        Mask::new(width, height),
        Mask::new(width, height),
        Pixmap::new(width, height),
    ) else {
        return;
    };
    shadow_mask.fill_path(
        &shifted_path,
        FillRule::Winding,
        true,
        Transform::identity(),
    );
    blur_alpha_mask(
        shadow_mask.data_mut(),
        width as usize,
        height as usize,
        radius,
    );
    interior_mask.fill_path(
        &interior_path,
        FillRule::Winding,
        true,
        Transform::identity(),
    );
    for (shadow, inside) in shadow_mask
        .data_mut()
        .iter_mut()
        .zip(interior_mask.data().iter())
    {
        *shadow = ((*shadow as u16 * (255 - *inside as u16)) / 255) as u8;
    }
    let mut black = color_paint([0, 0, 0]);
    black.set_color_rgba8(0, 0, 0, 100);
    if let Some(rect) = SkRect::from_xywh(0., 0., width as f32, height as f32) {
        shadow_layer.fill_rect(rect, &black, Transform::identity(), Some(&shadow_mask));
        pixmap.draw_pixmap(
            left - monitor.left,
            top - monitor.top,
            shadow_layer.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
}

fn blur_alpha_mask(alpha: &mut [u8], width: usize, height: usize, radius: usize) {
    let mut horizontal = vec![0; alpha.len()];
    let mut prefix = vec![0u32; width.max(height) + 1];
    for y in 0..height {
        prefix[0] = 0;
        for x in 0..width {
            prefix[x + 1] = prefix[x] + alpha[y * width + x] as u32;
        }
        for x in 0..width {
            let start = x.saturating_sub(radius);
            let end = (x + radius + 1).min(width);
            horizontal[y * width + x] =
                ((prefix[end] - prefix[start]) / (end - start) as u32) as u8;
        }
    }
    for x in 0..width {
        prefix[0] = 0;
        for y in 0..height {
            prefix[y + 1] = prefix[y] + horizontal[y * width + x] as u32;
        }
        for y in 0..height {
            let start = y.saturating_sub(radius);
            let end = (y + radius + 1).min(height);
            alpha[y * width + x] = ((prefix[end] - prefix[start]) / (end - start) as u32) as u8;
        }
    }
}

#[cfg(test)]
pub(crate) fn render(
    session: &Session,
    monitor: Rect,
    scale: f32,
    in_progress: Option<&Object>,
    hovered: Option<usize>,
) -> Option<Pixmap> {
    render_editing(session, monitor, scale, in_progress, hovered, None)
}

#[cfg(test)]
pub(crate) fn render_editing(
    session: &Session,
    monitor: Rect,
    scale: f32,
    in_progress: Option<&Object>,
    hovered: Option<usize>,
    reference: Option<&str>,
) -> Option<Pixmap> {
    render_editing_with_effects(
        session,
        monitor,
        scale,
        in_progress,
        hovered,
        reference,
        None,
    )
}

#[cfg(test)]
pub(crate) fn render_editing_with_effects(
    session: &Session,
    monitor: Rect,
    scale: f32,
    in_progress: Option<&Object>,
    hovered: Option<usize>,
    reference: Option<&str>,
    effects: Option<mosaic_worker::View<'_>>,
) -> Option<Pixmap> {
    render_document_with_effects(
        session.into(),
        monitor,
        scale,
        in_progress,
        hovered,
        reference,
        effects,
    )
}

#[cfg(test)]
pub(crate) fn render_document_with_effects(
    document: Document<'_>,
    monitor: Rect,
    scale: f32,
    in_progress: Option<&Object>,
    hovered: Option<usize>,
    reference: Option<&str>,
    effects: Option<mosaic_worker::View<'_>>,
) -> Option<Pixmap> {
    render_effect_layers(
        document.session,
        LayerScope {
            document,
            limit: document.len(),
            interaction: true,
            lens_index: None,
        },
        monitor,
        scale,
        in_progress,
        hovered,
        reference,
        effects,
        None,
    )
}

pub(crate) fn render_captured_effects(
    session: &Session,
    before_index: usize,
    monitor: Rect,
    scale: f32,
    effects: mosaic_worker::View<'_>,
    capture: &crate::CaptureFrame,
) -> Option<Pixmap> {
    session.objects.get(..before_index)?;
    render_effect_layers(
        session,
        LayerScope {
            document: session.into(),
            limit: before_index,
            interaction: false,
            lens_index: None,
        },
        monitor,
        scale,
        None,
        None,
        None,
        Some(effects),
        Some(capture),
    )
}

/// Export uses the same effect and erasure composition, without editor or
/// selection decorations. Samples and document belong to one frozen job.
pub(crate) fn render_export(
    session: &Session,
    monitor: Rect,
    scale: f32,
    effects: mosaic_worker::View<'_>,
    capture: &crate::CaptureFrame,
) -> Option<Pixmap> {
    render_captured_effects(
        session,
        session.objects.len(),
        monitor,
        scale,
        effects,
        capture,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_effect_layers(
    session: &Session,
    scope: LayerScope<'_>,
    monitor: Rect,
    scale: f32,
    in_progress: Option<&Object>,
    hovered: Option<usize>,
    reference: Option<&str>,
    effects: Option<mosaic_worker::View<'_>>,
    capture: Option<&crate::CaptureFrame>,
) -> Option<Pixmap> {
    if super::font_service::document_needs_fonts(session) && !super::font_service::ready() {
        return None;
    }
    let width = u32::try_from(monitor.right - monitor.left).ok()?;
    let height = u32::try_from(monitor.bottom - monitor.top).ok()?;
    if width == 0 || height == 0 || width as u64 * height as u64 > 40_000_000 {
        return None;
    }
    let mut pixmap = Pixmap::new(width, height)?;
    draw_backdrop_objects(
        &mut pixmap,
        session,
        scope.objects(),
        monitor,
        scale,
        in_progress,
    )?;
    for (index, object) in scope.objects().chain(in_progress).enumerate() {
        if scope.lens_index.is_some_and(|lens| {
            object.kind == Kind::Magnifier
                || (index >= lens && matches!(object.kind, Kind::MosaicArea | Kind::MosaicBrush))
        }) {
            continue;
        }
        let mut erased_layer = (!object.erased.is_empty())
            .then(|| Pixmap::new(width, height))
            .flatten();
        let target = erased_layer.as_mut().unwrap_or(&mut pixmap);
        if matches!(object.kind, Kind::MosaicArea | Kind::MosaicBrush) {
            if matches!(&object.extra, Extra::Mosaic(m) if m.strength > 0)
                && let Some(view) = effects
            {
                for tile in view.frame.tiles.iter().filter(|t| {
                    t.index == index
                        && t.object.kind == object.kind
                        && (matches!((&t.object.extra, &object.extra),
                            (Extra::Mosaic(a), Extra::Mosaic(b)) if a.id == b.id && (b.id != 0
                                || view.preview.is_some_and(|(i, original)| i == index && original == &t.object)))
                            || view
                                .preview
                                .is_some_and(|(i, original)| i == index && original == &t.object))
                }) {
                if view.remask
                    && view
                        .preview
                        .is_some_and(|(i, original)| i == index && original == &tile.object)
                {
                    mosaic::blit_current_mask(target, monitor, tile, object);
                } else if tile.object.bounds == object.bounds && tile.object.points == object.points
                {
                    mosaic::blit(target, monitor, tile);
                } else if view
                    .preview
                    .is_some_and(|(i, original)| i == index && original == &tile.object)
                {
                    if view.remask {
                        mosaic::blit_current_mask(target, monitor, tile, object);
                    } else {
                        mosaic::blit_transformed(target, monitor, tile, object.bounds);
                    }
                }
                }
            }
        } else if object.kind == Kind::Magnifier {
            if let Some(capture) = capture {
                mosaic_lens::draw(target, object, monitor, capture)?;
            } else {
                mosaic_lens::reveal_native(target, object, scope.objects().take(index), monitor);
            }
            let marks = draw_magnified_marks(
                target,
                session,
                LayerScope {
                    interaction: false,
                    lens_index: Some(index),
                    ..scope
                },
                in_progress,
                object,
                monitor,
                effects,
            );
            if effects.is_some_and(|view| view.peer.is_some()) {
                marks?;
            }
            erase_part(
                target,
                monitor,
                &object.erased,
                crate::annotation_erase::ErasePart::MagnifierOutput,
            );
            draw_magnifier_overlay(target, object, monitor, scale);
        } else if object.kind == Kind::Text
            && scope.document.selected() == Some(index)
            && reference.is_some()
        {
            crate::annotation_text::draw_text_with_reference(
                target, object, monitor, scale, reference,
            );
            if let Some(arrow) = object.text_link_arrow() {
                draw_line_annotation(target, &arrow, monitor, scale);
            }
        } else {
            draw_object(target, object, monitor, scale);
        }
        if let Some(mut layer) = erased_layer {
            if object.kind != Kind::Magnifier {
                erase_coverage(&mut layer, monitor, &object.erased);
            }
            pixmap.draw_pixmap(
                0,
                0,
                layer.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
    }
    if scope.interaction {
        draw_document_interaction(&mut pixmap, scope.document, monitor, scale, hovered);
    }
    Some(pixmap)
}

pub(crate) fn draw_backdrop(
    pixmap: &mut Pixmap,
    session: &Session,
    monitor: Rect,
    scale: f32,
    in_progress: Option<&Object>,
) -> Option<()> {
    draw_backdrop_objects(
        pixmap,
        session,
        session.objects.iter(),
        monitor,
        scale,
        in_progress,
    )
}

fn draw_backdrop_objects<'a>(
    pixmap: &mut Pixmap,
    session: &Session,
    objects: impl Iterator<Item = &'a Object>,
    monitor: Rect,
    scale: f32,
    in_progress: Option<&'a Object>,
) -> Option<()> {
    let width = pixmap.width();
    let height = pixmap.height();
    let spotlight = objects
        .chain(in_progress)
        .filter(|o| o.kind.is_spotlight())
        .collect::<Vec<_>>();
    if !spotlight.is_empty() {
        let mut mask = Pixmap::new(width, height)?;
        let mut shadow = Paint::default();
        shadow.set_color_rgba8(
            0,
            0,
            0,
            (session.spotlight_opacity.clamp(0., 1.) * 255.) as u8,
        );
        mask.fill_rect(
            SkRect::from_xywh(0., 0., width as f32, height as f32)?,
            &shadow,
            Transform::identity(),
            None,
        );
        let clear = Paint {
            blend_mode: BlendMode::Clear,
            anti_alias: true,
            ..Paint::default()
        };
        for object in &spotlight {
            if let Some(shape) = path(
                object.bounds,
                object.kind,
                object.style.rounding * scale,
                monitor,
            ) {
                mask.fill_path(
                    &shape,
                    &clear,
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        erase_coverage(&mut mask, monitor, &session.spotlight_erased);
        pixmap.data_mut().copy_from_slice(mask.data());
    }
    // Watermarks remain visible over both the dimmed backdrop and its clear holes.
    if let Some(watermark) = &session.watermark {
        let mut watermark_frame = Pixmap::new(width, height)?;
        let watermark_target = &mut watermark_frame;
        if session.displays.is_empty() {
            crate::annotation_text::draw_watermark(
                watermark_target,
                watermark,
                monitor,
                monitor,
                scale,
            );
        } else {
            for display in &session.displays {
                if display.left < monitor.right
                    && display.right > monitor.left
                    && display.top < monitor.bottom
                    && display.bottom > monitor.top
                {
                    crate::annotation_text::draw_watermark(
                        watermark_target,
                        watermark,
                        monitor,
                        *display,
                        scale,
                    );
                }
            }
        }
        erase_coverage(&mut watermark_frame, monitor, &session.watermark_erased);
        pixmap.draw_pixmap(
            0,
            0,
            watermark_frame.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    Some(())
}
pub fn draw_interaction(
    pixmap: &mut Pixmap,
    session: &Session,
    monitor: Rect,
    scale: f32,
    hovered: Option<usize>,
) {
    draw_document_interaction(pixmap, session.into(), monitor, scale, hovered);
}

fn draw_document_interaction(
    pixmap: &mut Pixmap,
    document: Document<'_>,
    monitor: Rect,
    scale: f32,
    hovered: Option<usize>,
) {
    if let Some(geometry) = document.session.rectangle_erase_geometry() {
        draw_erase_interaction(
            pixmap,
            geometry,
            document.session.rectangle_erase_show_handles(),
            monitor,
            scale,
        );
    }
    let selected = document
        .selected()
        .and_then(|index| document.get(index))
        .filter(|object| object.is_editable());
    let hovered = hovered
        .and_then(|index| document.get(index))
        .filter(|object| {
            matches!(
                object.kind,
                Kind::Rectangle | Kind::Ellipse | Kind::HighlightRectangle
            )
        });
    let mut bounds: Option<Bounds> = None;
    for object in selected.into_iter().chain(hovered) {
        let mut points = vec![
            (object.bounds.left, object.bounds.top),
            (object.bounds.right, object.bounds.bottom),
        ];
        points.extend(object.edit_handles(scale));
        for (x, y) in points {
            let b = bounds.get_or_insert(Bounds::from_corners((x, y), (x, y)));
            b.left = b.left.min(x);
            b.right = b.right.max(x);
            b.top = b.top.min(y);
            b.bottom = b.bottom.max(y);
        }
    }
    let Some(bounds) = bounds else {
        return;
    };
    let padding = 18. * scale + 2.;
    let geometry = Rect {
        left: (bounds.left - padding).floor() as i32,
        top: (bounds.top - padding).floor() as i32,
        right: (bounds.right + padding).ceil() as i32,
        bottom: (bounds.bottom + padding).ceil() as i32,
    };
    crate::annotation_path::draw_cells(pixmap, monitor, geometry, |frame, origin| {
        draw_interaction_content(frame, selected, hovered, origin, scale)
    });
}

fn draw_interaction_content(
    pixmap: &mut Pixmap,
    selected: Option<&Object>,
    hovered: Option<&Object>,
    monitor: Rect,
    scale: f32,
) {
    // Hover feedback belongs to the object boundary, while edit handles belong only
    // to the selected object. Keep the outline above the translucent fill.
    for (object, is_hover) in [(hovered, true), (selected, false)] {
        if let Some(object) = object.filter(|o| {
            if is_hover {
                matches!(
                    o.kind,
                    Kind::Rectangle | Kind::Ellipse | Kind::HighlightRectangle
                )
            } else {
                o.kind == Kind::HighlightRectangle
            }
        }) && let Some(shape) = path(
            object.bounds,
            object.kind,
            object.style.rounding * scale,
            monitor,
        ) {
            pixmap.stroke_path(
                &shape,
                &color_paint([40, 129, 255]),
                &Stroke {
                    width: (2. * scale).max(1.),
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
    }
    if let Some(selected) = selected {
        if selected.kind == Kind::Sequence
            && let Some(rect) = tiny_skia::Rect::from_xywh(
                selected.bounds.left - monitor.left as f32,
                selected.bounds.top - monitor.top as f32,
                selected.bounds.width(),
                selected.bounds.height(),
            )
        {
            let path = PathBuilder::from_rect(rect);
            pixmap.stroke_path(
                &path,
                &color_paint([28, 28, 28]),
                &Stroke {
                    width: scale.max(1.),
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
        if let Extra::Text(text) = &selected.extra {
            let b = selected.bounds;
            let corners = [
                (b.left, b.top),
                (b.right, b.top),
                (b.right, b.bottom),
                (b.left, b.bottom),
            ];
            let corners =
                corners.map(|p| crate::annotation::rotate_text_point(p, b, text.rotation));
            let mut builder = PathBuilder::new();
            builder.move_to(
                corners[0].0 - monitor.left as f32,
                corners[0].1 - monitor.top as f32,
            );
            for p in corners.iter().skip(1) {
                builder.line_to(p.0 - monitor.left as f32, p.1 - monitor.top as f32);
            }
            builder.close();
            if let Some(path) = builder.finish() {
                pixmap.stroke_path(
                    &path,
                    &color_paint([28, 28, 28]),
                    &Stroke {
                        width: scale.max(1.),
                        ..Stroke::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
        }
        for (handle, (x, y)) in selected.edit_handles(scale).into_iter().enumerate() {
            if (selected.kind == Kind::Sequence && handle < 5)
                || (selected.kind == Kind::Text && handle < 4)
            {
                continue;
            }
            if (selected.kind == Kind::Sequence && handle == 6)
                || (selected.kind == Kind::Arrow && handle == 2)
                || (selected.kind == Kind::Text && handle == 5)
            {
                let center = (x - monitor.left as f32, y - monitor.top as f32);
                // Stroke-only rings keep the arrow itself visible through the handle.
                for (radius, color, width) in [
                    (8., [255, 255, 255], 3.),
                    (8., [28, 28, 28], 1.2),
                    (5., [255, 255, 255], 2.4),
                    (5., [28, 28, 28], 1.),
                ] {
                    if let Some(circle) =
                        PathBuilder::from_circle(center.0, center.1, radius * scale)
                    {
                        pixmap.stroke_path(
                            &circle,
                            &color_paint(color),
                            &Stroke {
                                width: width * scale,
                                ..Stroke::default()
                            },
                            Transform::identity(),
                            None,
                        );
                    }
                }
                continue;
            }
            let half = if selected.kind == Kind::Text && handle < 4 {
                9. * scale
            } else {
                4. * scale
            };
            let Some(r) = SkRect::from_xywh(
                x - monitor.left as f32 - half,
                y - monitor.top as f32 - half,
                half * 2.,
                half * 2.,
            ) else {
                continue;
            };
            if matches!(
                selected.kind,
                Kind::HighlightRectangle | Kind::MosaicArea | Kind::StickerArea
            ) {
                draw_rectangle_handle(
                    pixmap,
                    (x - monitor.left as f32, y - monitor.top as f32),
                    handle >= 8,
                    scale,
                );
                continue;
            }
            let mut white = Paint::default();
            white.set_color_rgba8(255, 255, 255, 255);
            pixmap.fill_rect(r, &white, Transform::identity(), None);
            let mut blue = color_paint(if selected.kind == Kind::HighlightLine {
                [218, 22, 192]
            } else {
                [40, 129, 255]
            });
            blue.anti_alias = false;
            pixmap.stroke_path(
                &PathBuilder::from_rect(r),
                &blue,
                &Stroke {
                    width: scale,
                    ..Stroke::default()
                },
                Transform::identity(),
                None,
            );
        }
    }
}

/// Shared rounded geometry for transient canvas feedback.
pub(crate) fn notice_path(bounds: Bounds, rounding: f32) -> Option<tiny_skia::Path> {
    path(
        bounds,
        Kind::Rectangle,
        rounding,
        Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
    )
}

/// Subtract target-local coverage before compositing, preserving lower document layers.
pub(crate) fn erase_coverage(
    frame: &mut Pixmap,
    origin: Rect,
    cuts: &[crate::annotation_erase::ErasedCoverage],
) {
    erase_cuts(frame, origin, cuts.iter());
}

pub(crate) fn erase_part(
    frame: &mut Pixmap,
    origin: Rect,
    cuts: &[crate::annotation_erase::ErasedCoverage],
    part: crate::annotation_erase::ErasePart,
) {
    erase_cuts(
        frame,
        origin,
        cuts.iter().filter(|cut| cut.applies_to(part)),
    );
}

fn erase_cuts<'a>(
    frame: &mut Pixmap,
    origin: Rect,
    cuts: impl Iterator<Item = &'a crate::annotation_erase::ErasedCoverage>,
) {
    use crate::annotation_erase::EraseRegion;
    let paint = Paint {
        blend_mode: BlendMode::Clear,
        anti_alias: true,
        ..Paint::default()
    };
    for cut in cuts {
        let [a, b, c, d, x, y] = cut.transform;
        let transform =
            Transform::from_row(a, b, c, d, x - origin.left as f32, y - origin.top as f32);
        match &cut.region {
            EraseRegion::Rectangle(bounds) => {
                if let Some(rect) =
                    SkRect::from_ltrb(bounds.left, bounds.top, bounds.right, bounds.bottom)
                {
                    frame.fill_path(
                        &PathBuilder::from_rect(rect),
                        &paint,
                        FillRule::Winding,
                        transform,
                        None,
                    );
                }
            }
            EraseRegion::RoundedRectangle { bounds, radius } => {
                if let Some(shape) = notice_path(*bounds, *radius) {
                    frame.fill_path(&shape, &paint, FillRule::Winding, transform, None);
                }
            }
            EraseRegion::Brush { points, diameter } => {
                let Some(&first) = points.first() else {
                    continue;
                };
                if points.len() == 1 {
                    if let Some(path) = PathBuilder::from_circle(first.0, first.1, diameter / 2.) {
                        frame.fill_path(&path, &paint, FillRule::Winding, transform, None);
                    }
                } else {
                    let mut path = PathBuilder::new();
                    path.move_to(first.0, first.1);
                    for &(x, y) in &points[1..] {
                        path.line_to(x, y);
                    }
                    if let Some(path) = path.finish() {
                        frame.stroke_path(
                            &path,
                            &paint,
                            &Stroke {
                                width: *diameter,
                                line_cap: tiny_skia::LineCap::Round,
                                line_join: tiny_skia::LineJoin::Round,
                                ..Stroke::default()
                            },
                            transform,
                            None,
                        );
                    }
                }
            }
        }
    }
}

/// Pure interaction raster, excluded from document/effect/export composition.
pub(crate) fn draw_erase_interaction(
    frame: &mut Pixmap,
    geometry: crate::annotation_erase::RoundedRectangle,
    handles: bool,
    origin: Rect,
    scale: f32,
) {
    // Rasterize in a canonical local ROI: fractional-DPI AA must not depend on
    // whether the caller supplies a whole monitor or a cached interaction tile.
    let b = geometry.bounds;
    let padding = 18. * scale + 2.;
    let Some(bounds) = crate::annotation_path::intersect(
        Rect {
            left: (b.left - padding).floor() as i32,
            top: (b.top - padding).floor() as i32,
            right: (b.right + padding).ceil() as i32,
            bottom: (b.bottom + padding).ceil() as i32,
        },
        origin,
    ) else {
        return;
    };
    let Some(mut overlay) = Pixmap::new(
        (bounds.right - bounds.left) as u32,
        (bounds.bottom - bounds.top) as u32,
    ) else {
        return;
    };
    draw_erase_interaction_content(&mut overlay, geometry, handles, bounds, scale);
    frame.draw_pixmap(
        bounds.left - origin.left,
        bounds.top - origin.top,
        overlay.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}

fn draw_erase_interaction_content(
    frame: &mut Pixmap,
    geometry: crate::annotation_erase::RoundedRectangle,
    handles: bool,
    origin: Rect,
    scale: f32,
) {
    if let Some(shape) = path(geometry.bounds, Kind::Rectangle, geometry.radius(), origin) {
        frame.stroke_path(
            &shape,
            &color_paint([40, 129, 255]),
            &Stroke {
                width: scale.max(1.),
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    if !handles {
        return;
    }
    let b = geometry.bounds;
    if let Some(rect) = SkRect::from_ltrb(
        b.left - origin.left as f32,
        b.top - origin.top as f32,
        b.right - origin.left as f32,
        b.bottom - origin.top as f32,
    ) {
        frame.stroke_path(
            &PathBuilder::from_rect(rect),
            &color_paint([40, 129, 255]),
            &Stroke {
                width: scale,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
    for (i, (x, y)) in geometry.handles(scale).into_iter().enumerate() {
        draw_rectangle_handle(
            frame,
            (x - origin.left as f32, y - origin.top as f32),
            i >= 8,
            scale,
        );
    }
}

/// Shared interaction decoration for document rectangles and transient erase geometry.
pub(crate) fn draw_rectangle_handle(
    frame: &mut Pixmap,
    (x, y): (f32, f32),
    round: bool,
    scale: f32,
) {
    let shape = if round {
        PathBuilder::from_circle(x, y, 4. * scale)
    } else {
        SkRect::from_xywh(x - 4. * scale, y - 4. * scale, 8. * scale, 8. * scale)
            .map(PathBuilder::from_rect)
    };
    if let Some(shape) = shape {
        frame.fill_path(
            &shape,
            &color_paint([255, 255, 255]),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        let mut blue = color_paint([40, 129, 255]);
        blue.anti_alias = round;
        frame.stroke_path(
            &shape,
            &blue,
            &Stroke {
                width: scale,
                ..Stroke::default()
            },
            Transform::identity(),
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lens_component_pixels_follow_output_holes_without_erasing_source_frame() {
        use crate::annotation::{Hit, Style};
        use crate::annotation_erase::{ErasePart, EraseRegion, EraseTarget};
        for scale in [1., 1.25] {
            for ellipse in [false, true] {
                let monitor = Rect {
                    left: -100,
                    top: -100,
                    right: 250,
                    bottom: 160,
                };
                let mut session = Session::new();
                session.add(Object {
                    image_basis: Default::default(),
                    id: Default::default(),
                    kind: Kind::Magnifier,
                    bounds: Bounds::from_corners((-60., -40.), (-20., 0.)),
                    points: vec![],
                    style: Style {
                        color: [230, 40, 20],
                        width: 4.,
                        ..Default::default()
                    },
                    erased: Vec::new(),
                    extra: Extra::Magnifier {
                        output: Bounds::from_corners((40., -40.), (120., 40.)),
                        zoom: 2.,
                        ellipse,
                        connector: MagnifierConnector::Frame,
                        erase_annotations: true,
                        antialias: true,
                        shadow: true,
                    },
                });
                let id = session.objects[0].id;
                // Cut the source top edge and the output's right-center edge.
                for b in [
                    Bounds::from_corners((-47., -45.), (-33., -30.)),
                    Bounds::from_corners((108., -8.), (128., 8.)),
                ] {
                    session.erase(EraseRegion::Rectangle(b), &[EraseTarget::Object(id)]);
                }
                let original = session.objects[0].clone();
                session.selected = None;
                let pixel = |frame: &Pixmap, x: i32, y: i32| {
                    frame
                        .pixel((x - monitor.left) as u32, (y - monitor.top) as u32)
                        .unwrap()
                        .alpha()
                };
                for dx in [10., 20., 30., 20., 10., 0.] {
                    let mut lens = original.clone();
                    lens.move_from((80., 20.), dx, 0.);
                    session.objects[0] = lens;
                    let frame = render(&session, monitor, scale, None, None).unwrap();
                    assert_eq!(
                        pixel(&frame, -40, -40),
                        0,
                        "sampling frame cut must stay fixed"
                    );
                    assert_eq!(
                        pixel(&frame, (120. + dx) as i32, 0),
                        0,
                        "output frame and shadow cut must follow output"
                    );
                    assert!(
                        pixel(&frame, (40. + dx) as i32, 0) > 100,
                        "opposite frame remains visible"
                    );
                    let mut mask = Pixmap::new(350, 260).unwrap();
                    draw_magnifier_mask(&mut mask, &session.objects[0], monitor);
                    assert_eq!(pixel(&mask, (115. + dx) as i32, 0), 0);
                    assert_eq!(pixel(&mask, (80. + dx) as i32, 0), 255);
                    assert!(
                        session.objects[0]
                            .erased
                            .iter()
                            .any(|c| c.part == ErasePart::MagnifierSource
                                && c.contains((-40., -40.)))
                    );
                    assert_eq!(session.hit((115. + dx, 0.), scale), None);
                    assert!(matches!(
                        session.hit((80. + dx, 0.), scale),
                        Some(Hit::Object(0))
                    ));
                }
                session.objects[0] = original.clone();
                session.selected = Some(0);
                session.begin_drag();
                let mut lens = original.clone();
                lens.move_from((80., 20.), 30., 0.);
                session.replace_selected_geometry(lens);
                session.finish_drag();
                assert!(session.undo());
                assert_eq!(session.objects[0], original);
            }
        }
    }

    #[test]
    fn enlarged_text_and_curved_connector_render_together() {
        use crate::annotation::{Style, TextAnnotation};
        let dpi = 1.25;
        let text = TextAnnotation {
            content: "示例文本".into(),
            font_family: "Microsoft YaHei".into(),
            font_size: 22.,
            bold: false,
            italic: false,
            outline: None,
            background: None,
            rotation: 0.,
            layout_scale: 1.,
            linked_arrow: None,
            linked_arrow_control: None,
        };
        let b = crate::annotation_text::text_bounds((60., 100.), &text, dpi);
        let mut object = Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            kind: Kind::Text,
            bounds: b,
            style: Style::default(),
            points: Vec::new(),
            extra: Extra::Text(text),
        };
        object.edit_handle(
            3,
            (
                b.left + b.width() * 10. + 9. * dpi,
                b.top + b.height() * 10. + 9. * dpi,
            ),
            dpi,
        );
        let Extra::Text(text) = &object.extra else {
            unreachable!()
        };
        let measured =
            crate::annotation_text::text_bounds((object.bounds.left, object.bounds.top), text, dpi);
        assert!((object.bounds.width() - measured.width()).abs() < 0.01);
        assert!((object.bounds.height() - measured.height()).abs() < 0.01);
        object.toggle_text_arrow(dpi);
        let midpoint = object.edit_handles(dpi)[5];
        object.edit_handle(5, (midpoint.0, midpoint.1 - 90.), dpi);
        let mut session = Session::new();
        session.add(object);
        let frame = render(
            &session,
            Rect {
                left: 0,
                top: 0,
                right: 1200,
                bottom: 700,
            },
            dpi,
            None,
            None,
        )
        .unwrap();
        assert!(frame.pixels().iter().any(|p| p.alpha() > 0));
    }

    #[test]
    fn geometry_hover_follows_rectangle_and_ellipse_without_edit_handles() {
        let monitor = Rect {
            left: 0,
            top: 0,
            right: 100,
            bottom: 100,
        };
        for kind in [Kind::Rectangle, Kind::Ellipse] {
            let mut session = Session::new();
            session.add(Object {
                image_basis: Default::default(),
                erased: Vec::new(),
                id: Default::default(),
                kind,
                points: Vec::new(),
                bounds: Bounds::from_corners((20., 20.), (80., 70.)),
                style: crate::annotation::Style {
                    color: [217, 71, 43],
                    width: 12.,
                    rounding: 16.,
                    ..Default::default()
                },
                extra: Default::default(),
            });
            session.selected = None;
            let ordinary = render(&session, monitor, 1., None, None).unwrap();
            let hover = render(&session, monitor, 1., None, Some(0)).unwrap();
            let edge = if kind == Kind::Ellipse {
                (50, 20)
            } else {
                (20, 45)
            };
            assert!(
                ordinary.pixel(edge.0, edge.1).unwrap().red()
                    > ordinary.pixel(edge.0, edge.1).unwrap().blue()
            );
            assert!(
                hover.pixel(edge.0, edge.1).unwrap().blue()
                    > hover.pixel(edge.0, edge.1).unwrap().red()
            );
            assert_eq!(hover.pixel(10, 10).unwrap().alpha(), 0);
        }
    }

    #[test]
    fn highlighter_hover_adds_only_a_blue_outline() {
        let monitor = Rect {
            left: 0,
            top: 0,
            right: 100,
            bottom: 100,
        };
        let mut session = Session::new();
        session.add(Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            kind: Kind::HighlightRectangle,
            points: Vec::new(),
            bounds: Bounds::from_corners((20., 20.), (80., 70.)),
            style: Default::default(),
            extra: Default::default(),
        });
        session.selected = None;
        let ordinary = render(&session, monitor, 1., None, None).unwrap();
        let hover = render(&session, monitor, 1., None, Some(0)).unwrap();
        assert_eq!(ordinary.pixel(20, 40).unwrap().alpha(), 77);
        let blue = hover.pixel(20, 40).unwrap();
        assert!(blue.blue() > blue.red());
        // The resize square is only present after selection.
        assert_eq!(hover.pixel(16, 16).unwrap().alpha(), 0);
        session.selected = Some(0);
        let selected = render(&session, monitor, 1., None, None).unwrap();
        assert!(selected.pixel(16, 16).unwrap().alpha() > 0);
    }
    #[test]
    fn round_caps_leave_visible_gaps_between_polyline_dots() {
        let monitor = Rect::new(0, 0, 300, 64);
        let points = vec![(20., 32.), (280., 32.)];
        let mut object = Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            kind: Kind::Polyline,
            points: points.clone(),
            bounds: Bounds::from_corners(points[0], points[1]),
            style: Default::default(),
            extra: Default::default(),
        };
        object.style.width = 10.;
        object.style.dash = 2;
        let mut pixels = Pixmap::new(300, 64).unwrap();
        draw_line_annotation_prepared(&mut pixels, &object, monitor, 1., &points);
        let row: Vec<_> = (26..274)
            .map(|x| pixels.pixel(x, 32).unwrap().alpha())
            .collect();
        let empty = row.iter().filter(|&&a| a == 0).count();
        assert!(
            (75..=150).contains(&empty),
            "empty centerline pixels {empty}"
        );
        assert!(row.contains(&255));
    }

    #[test]
    fn brush_dashes_round_caps_and_alpha() {
        let monitor = Rect {
            left: -50,
            top: -50,
            right: 250,
            bottom: 100,
        };
        let mut object = Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            kind: Kind::Pencil,
            points: vec![(0., 0.), (200., 0.)],
            bounds: Bounds::from_corners((0., 0.), (200., 0.)),
            style: crate::annotation::Style::default(),
            extra: Default::default(),
        };
        object.style.width = 10.;
        let mut counts = Vec::new();
        for dash in 0..5 {
            object.style.dash = dash;
            let mut s = Session::new();
            s.add(object.clone());
            s.selected = None;
            let p = render(&s, monitor, 1., None, None).unwrap();
            counts.push(
                p.data()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| p[3] > 0)
                    .count(),
            );
            assert!(
                p.pixel(47, 50).unwrap().alpha() > 0,
                "round cap extends before endpoint"
            );
        }
        assert!(counts[1..].iter().all(|c| *c < counts[0]));
        object.kind = Kind::HighlightLine;
        let mut s = Session::new();
        s.add(object.clone());
        s.selected = None;
        let p = render(&s, monitor, 1., None, None).unwrap();
        assert_eq!(p.pixel(100, 50).unwrap().alpha(), 77);
        s.add(object);
        s.selected = None;
        let p = render(&s, monitor, 1., None, None).unwrap();
        assert!(p.pixel(100, 50).unwrap().alpha() > 77);
    }
    #[test]
    fn watermark_ink_survives_spotlight_holes_shadows_and_edges() {
        use crate::annotation::{Watermark, WatermarkPosition};
        let monitor = Rect {
            left: -160,
            top: -120,
            right: 160,
            bottom: 120,
        };
        for scale in [1., 1.25] {
            for opacity in [35, 100] {
                let mut session = Session::new();
                session.displays = vec![monitor];
                session.watermark = Some(Watermark {
                    template: "WATERMARK".into(),
                    content: "WATERMARK".into(),
                    font_family: "Arial".into(),
                    font_size: 32.,
                    opacity,
                    color: [240, 60, 30],
                    position: WatermarkPosition::Center,
                });
                let mut ink = Pixmap::new(320, 240).unwrap();
                draw_backdrop(&mut ink, &session, monitor, scale, None).unwrap();
                assert!(ink.pixels().iter().filter(|p| p.red() > 0).count() > 100);
                for kind in [Kind::SpotlightRectangle, Kind::SpotlightEllipse] {
                    // Entire ink inside the hole, outside it, and across its edge.
                    for bounds in [
                        Bounds::from_corners((-150., -100.), (150., 100.)),
                        Bounds::from_corners((-150., -100.), (-120., -70.)),
                        Bounds::from_corners((-150., -100.), (0., 100.)),
                    ] {
                        session.objects.clear();
                        session.add(Object {
                            image_basis: Default::default(),
                            erased: Vec::new(),
                            id: Default::default(),
                            points: Vec::new(),
                            bounds,
                            kind,
                            style: Default::default(),
                            extra: Default::default(),
                        });
                        let mut actual = Pixmap::new(320, 240).unwrap();
                        draw_backdrop(&mut actual, &session, monitor, scale, None).unwrap();
                        // Black shadow contributes no RGB: watermark ink must retain
                        // exactly its own premultiplied color, including translucency.
                        for (a, b) in actual.pixels().iter().zip(ink.pixels()) {
                            assert_eq!(
                                (a.red(), a.green(), a.blue()),
                                (b.red(), b.green(), b.blue())
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn renders_negative_origin_and_multiple_spotlights() {
        let monitor = Rect {
            left: -100,
            top: -100,
            right: 100,
            bottom: 100,
        };
        let mut session = Session::new();
        for left in [-80., 20.] {
            session.add(Object {
                image_basis: Default::default(),
                erased: Vec::new(),
                id: Default::default(),
                points: Vec::new(),
                bounds: Bounds::from_corners((left, -40.), (left + 30., 0.)),
                kind: Kind::SpotlightEllipse,
                style: Default::default(),
                extra: Default::default(),
            });
        }
        let pixels = render(&session, monitor, 1., None, None).unwrap();
        assert_eq!(pixels.width(), 200);
        let pixel = |x: usize, y: usize| pixels.data()[(y * 200 + x) * 4 + 3];
        assert_eq!(pixel(35, 80), 0, "first spotlight reveals the live desktop");
        assert_eq!(
            pixel(135, 80),
            0,
            "second spotlight reveals the live desktop"
        );
        assert!(pixel(100, 100) > 20, "outside both regions is dimmed");
    }

    #[test]
    fn endpoint_choices_distinguish_open_closed_and_absent_heads() {
        let monitor = Rect {
            left: -32,
            top: 24,
            right: 128,
            bottom: 104,
        };
        let pixels = |head, start, end| {
            let mut image = Pixmap::new(160, 80).unwrap();
            let line = Object {
                image_basis: Default::default(),
                erased: Vec::new(),
                id: Default::default(),
                bounds: Bounds::from_corners((0., 64.), (96., 64.)),
                kind: Kind::Arrow,
                points: vec![(0., 64.), (96., 64.)],
                style: crate::annotation::Style {
                    width: 5.,
                    ..Default::default()
                },
                extra: Extra::Arrow {
                    curved: false,
                    head,
                    start,
                    end,
                },
            };
            draw_line_annotation(&mut image, &line, monitor, 1.);
            image.take()
        };
        use Endpoint::*;
        let tips = [
            None,
            OpenArrow,
            Arrow,
            FilledArrow,
            Circle,
            OpenCircle,
            Diamond,
            OpenDiamond,
            Bar,
        ];
        let plain = pixels(false, OpenArrow, FilledArrow);
        let mut failures = Vec::new();
        let filled = pixels(true, FilledArrow, FilledArrow);
        // The cap belongs behind the tip, not in front of the triangle.
        for x in [30, 129] {
            if filled[4 * (40 * 160 + x) + 3] != 0 {
                failures.push("round cap extends past the arrow point");
            }
        }
        for (tip, inset) in [(OpenCircle, 0), (OpenDiamond, 0), (Arrow, 10)] {
            let image = pixels(true, tip, tip);
            for x in [32 + inset, 127 - inset] {
                if image[4 * (40 * 160 + x) + 3] != 0 {
                    failures.push("shaft obscures the hollow center");
                }
            }
        }
        if pixels(true, None, None) != plain {
            failures.push("None inserts an arrow");
        }
        for which in [true, false] {
            let mut seen = std::collections::HashSet::new();
            for tip in tips {
                let result = if which {
                    pixels(true, tip, None)
                } else {
                    pixels(true, None, tip)
                };
                if !seen.insert(result) {
                    failures.push(if which {
                        "duplicate start"
                    } else {
                        "duplicate end"
                    });
                }
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    }

    #[test]
    fn arrow_and_filled_polyline_render_on_negative_origin_monitor() {
        let monitor = Rect {
            left: -100,
            top: -100,
            right: 100,
            bottom: 100,
        };
        let mut session = Session::new();
        session.add(Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            bounds: Bounds::from_corners((-80., -70.), (40., -70.)),
            kind: Kind::Arrow,
            points: vec![(-80., -70.), (40., -70.)],
            style: crate::annotation::Style {
                width: 5.,
                dash: 1,
                ..Default::default()
            },
            extra: Extra::Arrow {
                curved: false,
                head: true,
                start: Endpoint::None,
                end: Endpoint::FilledArrow,
            },
        });
        session.add(Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            bounds: Bounds::from_corners((-50., -20.), (50., 60.)),
            kind: Kind::Polyline,
            points: vec![(-50., -20.), (50., -20.), (0., 60.)],
            style: crate::annotation::Style {
                fill: true,
                ..Default::default()
            },
            extra: Extra::Polyline {
                curved: false,
                head: false,
                start: Endpoint::None,
                end: Endpoint::None,
            },
        });
        session.selected = None;
        let pixels = render(&session, monitor, 1., None, None).unwrap();
        assert!(
            pixels.pixel(95, 120).unwrap().alpha() > 0,
            "polygon interior is filled"
        );
        assert!(
            pixels.pixel(135, 30).unwrap().alpha() > 0,
            "arrow head reaches endpoint"
        );
        assert_eq!(pixels.pixel(5, 5).unwrap().alpha(), 0);
    }

    #[test]
    fn arrow_midpoint_ring_follows_visible_line_and_keeps_its_center_open() {
        let monitor = Rect {
            left: 0,
            top: 0,
            right: 120,
            bottom: 100,
        };
        for (points, curved, center) in [
            (vec![(10., 30.), (90., 30.)], false, (50, 30)),
            (vec![(10., 30.), (90., 30.), (50., 70.)], true, (50, 50)),
        ] {
            let mut session = Session::new();
            session.add(Object {
                image_basis: Default::default(),
                erased: Vec::new(),
                id: Default::default(),
                bounds: Bounds::from_corners(points[0], points[1]),
                kind: Kind::Arrow,
                points,
                style: crate::annotation::Style {
                    color: [220, 30, 10],
                    width: 5.,
                    ..Default::default()
                },
                extra: Extra::Arrow {
                    curved,
                    head: true,
                    start: Endpoint::None,
                    end: Endpoint::FilledArrow,
                },
            });
            let selected = render(&session, monitor, 1., None, None).unwrap();
            let center_pixel = selected.pixel(center.0, center.1).unwrap();
            assert!(center_pixel.red() > 150 && center_pixel.green() < 100);
            assert!(selected.pixel(center.0, center.1 - 8).unwrap().alpha() > 0);
            session.selected = None;
            let plain = render(&session, monitor, 1., None, None).unwrap();
            assert_eq!(plain.pixel(center.0, center.1 - 8).unwrap().alpha(), 0);
        }
    }

    #[test]
    fn magnifier_connector_anchors_respect_rectangle_and_ellipse() {
        let b = Bounds::from_corners((-40., -20.), (40., 20.));
        assert_eq!(frame_anchor(b, false, (100., 0.)), (40., 0.));
        assert_eq!(frame_anchor(b, true, (100., 0.)), (40., 0.));
        let diagonal = frame_anchor(b, true, (40., 20.));
        assert!((diagonal.0 - 28.284).abs() < 0.01);
        assert!((diagonal.1 - 14.142).abs() < 0.01);
        assert_eq!(frame_anchor(b, false, (0., 0.)), (0., 0.));
    }

    #[test]
    fn magnifier_connector_stays_outside_output_frame() {
        let source = Bounds::from_corners((0., 20.), (60., 80.));
        for ellipse in [false, true] {
            for connector in [
                MagnifierConnector::Plain,
                MagnifierConnector::Dot,
                MagnifierConnector::Frame,
                MagnifierConnector::None,
            ] {
                let separated = Bounds::from_corners((100., 10.), (200., 90.));
                assert_eq!(
                    magnifier_connector_segment(source, separated, ellipse, connector).is_some(),
                    connector != MagnifierConnector::None
                );
                let covered = Bounds::from_corners((20., 10.), (120., 90.));
                assert!(magnifier_connector_segment(source, covered, ellipse, connector).is_none());
                let touching = Bounds::from_corners((30., 10.), (130., 90.));
                assert!(
                    magnifier_connector_segment(source, touching, ellipse, connector).is_none()
                );
                let overlapping = Bounds::from_corners((40., 10.), (140., 90.));
                if matches!(
                    connector,
                    MagnifierConnector::Plain | MagnifierConnector::Dot
                ) {
                    let (_, end) =
                        magnifier_connector_segment(source, overlapping, ellipse, connector)
                            .unwrap();
                    assert!((end.0 - 40.).abs() < 0.01);
                } else {
                    assert!(
                        magnifier_connector_segment(source, overlapping, ellipse, connector)
                            .is_none()
                    );
                }
            }
        }
    }

    #[test]
    fn magnifier_erase_removes_only_enlarged_annotations_and_none_hides_line() {
        let monitor = Rect {
            left: 0,
            top: 0,
            right: 110,
            bottom: 70,
        };
        let source = Bounds::from_corners((10., 10.), (30., 30.));
        let output = Bounds::from_corners((50., 10.), (90., 50.));
        let mut session = Session::new();
        session.add(Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            kind: Kind::Rectangle,
            bounds: Bounds::from_corners((15., 15.), (25., 25.)),
            points: vec![],
            style: crate::annotation::Style {
                color: [0, 220, 40],
                fill: true,
                ..Default::default()
            },
            extra: Extra::None,
        });
        session.add(Object {
            image_basis: Default::default(),
            erased: Vec::new(),
            id: Default::default(),
            kind: Kind::Magnifier,
            bounds: source,
            points: vec![],
            style: crate::annotation::Style {
                color: [220, 20, 0],
                width: 2.,
                ..Default::default()
            },
            extra: Extra::Magnifier {
                output,
                zoom: 2.,
                ellipse: false,
                connector: MagnifierConnector::None,
                erase_annotations: false,
                antialias: true,
                shadow: false,
            },
        });
        session.selected = None;
        let shown = render(&session, monitor, 1., None, None).unwrap();
        assert!(shown.pixel(70, 30).unwrap().green() > 180);
        assert_eq!(
            shown.pixel(40, 24).unwrap().alpha(),
            0,
            "none draws no connector"
        );
        if let Extra::Magnifier {
            erase_annotations, ..
        } = &mut session.objects[1].extra
        {
            *erase_annotations = true;
        }
        let erased = render(&session, monitor, 1., None, None).unwrap();
        assert_eq!(erased.pixel(70, 30).unwrap().alpha(), 0);
        assert!(
            erased.pixel(20, 20).unwrap().green() > 180,
            "source marks stay visible"
        );
    }

    #[test]
    fn magnifier_shadow_is_soft_and_outside_the_content_for_both_shapes() {
        let monitor = Rect {
            left: 0,
            top: 0,
            right: 220,
            bottom: 150,
        };
        for ellipse in [false, true] {
            let mut session = Session::new();
            session.add(Object {
                image_basis: Default::default(),
                erased: Vec::new(),
                id: Default::default(),
                kind: Kind::Magnifier,
                bounds: Bounds::from_corners((10., 20.), (50., 60.)),
                points: vec![],
                style: crate::annotation::Style {
                    color: [230, 40, 20],
                    width: 2.,
                    ..Default::default()
                },
                extra: Extra::Magnifier {
                    output: Bounds::from_corners((80., 20.), (180., 100.)),
                    zoom: 2.,
                    ellipse,
                    connector: MagnifierConnector::None,
                    erase_annotations: true,
                    antialias: true,
                    shadow: true,
                },
            });
            session.selected = None;
            let with_shadow = render(&session, monitor, 1., None, None).unwrap();
            let near = with_shadow.pixel(130, 103).unwrap().alpha();
            let far = with_shadow.pixel(130, 115).unwrap().alpha();
            assert!(near > far, "the shadow fades away from the bottom edge");
            assert_eq!(with_shadow.pixel(130, 60).unwrap().alpha(), 0);

            if let Extra::Magnifier {
                shadow, antialias, ..
            } = &mut session.objects[0].extra
            {
                *shadow = false;
                *antialias = false;
            }
            let without_shadow = render(&session, monitor, 1., None, None).unwrap();
            assert_eq!(without_shadow.pixel(130, 103).unwrap().alpha(), 0);
            if let Extra::Magnifier { antialias, .. } = &mut session.objects[0].extra {
                *antialias = true;
            }
            let antialias_on = render(&session, monitor, 1., None, None).unwrap();
            assert_eq!(antialias_on.data(), without_shadow.data());
        }
    }
}
