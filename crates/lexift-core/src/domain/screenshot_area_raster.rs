use super::{
    geometry::{Point, Rect},
    screenshot_mask::Coverage,
};
use crate::{Error, Result};
use std::collections::BTreeMap;

type Vertex = (f64, f64);
const CELL: i64 = 256;
const MAX_CELLS: usize = 262_144;
const MAX_STEPS: usize = 4_194_304;

/// Flatten a quadratic in physical pixels before quantizing its vertices. Use cubic
/// control points to measure deviation consistently, including nearly closed curves.
pub(super) fn flatten(path: &mut Vec<Vertex>, control: Vertex, end: Vertex) {
    let start = *path.last().unwrap();
    let cubic_control = |p: Vertex| ((p.0 + 2.0 * control.0) / 3.0, (p.1 + 2.0 * control.1) / 3.0);
    flatten_cubic(
        path,
        [start, cubic_control(start), cubic_control(end), end],
        9,
    );
}

fn flatten_cubic(path: &mut Vec<Vertex>, [a, b, c, d]: [Vertex; 4], remaining: u8) {
    let distance = |(x, y): Vertex| x.abs() + y.abs();
    let delta = (d.0 - a.0, d.1 - a.1);
    let length = distance(delta);
    let (deviation, chord) = if length > 1.0 {
        let cross = |p: Vertex| ((p.0 - a.0) * delta.1 - (p.1 - a.1) * delta.0).abs();
        (cross(b) + cross(c), length)
    } else {
        (
            distance((b.0 - a.0, b.1 - a.1)) + distance((c.0 - a.0, c.1 - a.1)),
            1.0,
        )
    };
    if remaining == 0 || deviation < 0.25 * chord {
        path.push(d);
        return;
    }
    let midpoint = |p: Vertex, q: Vertex| ((p.0 + q.0) * 0.5, (p.1 + q.1) * 0.5);
    let (ab, bc, cd) = (midpoint(a, b), midpoint(b, c), midpoint(c, d));
    let (abc, bcd) = (midpoint(ab, bc), midpoint(bc, cd));
    let center = midpoint(abc, bcd);
    flatten_cubic(path, [a, ab, abc, center], remaining - 1);
    flatten_cubic(path, [center, bcd, cd, d], remaining - 1);
}

#[derive(Default)]
struct Cell {
    winding: i64,
    moment: i64,
}

fn cells_along(
    mut start: i64,
    end: i64,
    mut visit: impl FnMut(i64, i64) -> Result<()>,
) -> Result<()> {
    // Visit a zero-width span as well: a vertical edge still crosses a pixel row.
    loop {
        let next = if start < end {
            ((start.div_euclid(CELL) + 1) * CELL).min(end)
        } else if start > end {
            ((start - 1).div_euclid(CELL) * CELL).max(end)
        } else {
            end
        };
        visit(start, next)?;
        if next == end {
            return Ok(());
        }
        start = next;
    }
}

/// Rasterize a nonzero-winding contour by retaining only cells crossed by an
/// edge. The running signed area also supplies complete spans between edges.
pub(super) fn rasterize(path: &[Vertex], origin: Point, clips: &[Rect]) -> Result<Coverage> {
    rasterize_edges(
        path.windows(2).map(|pair| (pair[0], pair[1])),
        origin,
        clips,
        false,
    )
}

pub(super) fn rasterize_edges(
    edges: impl Iterator<Item = (Vertex, Vertex)>,
    origin: Point,
    clips: &[Rect],
    even_odd: bool,
) -> Result<Coverage> {
    let Some(bounds) = super::screenshot_polygon::bounds(clips) else {
        return Ok(Coverage::default());
    };
    let fixed = |value: f64, origin: i32| {
        ((value * 64.0 + 0.5).floor() as i64) * 4 + i64::from(origin) * CELL
    };
    let mut cells = BTreeMap::<(i32, i32), Cell>::new();
    let mut steps = 0;
    for (a, b) in edges {
        let (x0, y0) = (fixed(a.0, origin.x), fixed(a.1, origin.y));
        let (x1, y1) = (fixed(b.0, origin.x), fixed(b.1, origin.y));
        if y0 == y1 {
            continue;
        }
        let top = i64::from(bounds.top) * CELL;
        let bottom = i64::from(bounds.bottom) * CELL;
        let from = y0.clamp(top, bottom);
        let to = y1.clamp(top, bottom);
        if from == to {
            continue;
        }
        cells_along(from, to, |ya, yb| {
            let row = ya.min(yb).div_euclid(CELL) as i32;
            if row < bounds.top || row >= bounds.bottom {
                return Ok(());
            }
            let xa = x0 + interpolate(x1 - x0, ya - y0, y1 - y0);
            let xb = x0 + interpolate(x1 - x0, yb - y0, y1 - y0);
            cells_along(xa, xb, |a, b| {
                steps += 1;
                if steps > MAX_STEPS || cells.len() == MAX_CELLS {
                    return Err(Error::new("Polygon selection is too complex"));
                }
                let col = a.min(b).div_euclid(CELL) as i32;
                if col >= bounds.right {
                    return Ok(());
                }
                let crossing = if xa == xb {
                    yb - ya
                } else {
                    interpolate(yb - ya, b - xa, xb - xa) - interpolate(yb - ya, a - xa, xb - xa)
                };
                let cell = cells
                    .entry((row, col.max(bounds.left.saturating_sub(1))))
                    .or_default();
                cell.winding += crossing;
                if col >= bounds.left {
                    cell.moment += (a + b - 2 * i64::from(col) * CELL) * crossing;
                }
                Ok(())
            })
        })?;
    }
    let mut result = Coverage::default();
    let mut row = bounds.top;
    let mut last = bounds.left;
    let mut winding = 0;
    let opacity = |winding, moment| opacity(winding, moment, even_odd);
    let mut clips = clips.to_vec();
    clips.sort_unstable_by_key(|clip| clip.left);
    let mut emit = |y: i32, left: i32, right: i32, alpha: u8| {
        if alpha == 0 || left >= right {
            return Ok(());
        }
        let mut next_left = left;
        for clip in clips
            .iter()
            .filter(|clip| (clip.top..clip.bottom).contains(&y))
        {
            let end = right.min(clip.right);
            result.push(y, next_left.max(clip.left), end, alpha)?;
            next_left = next_left.max(end);
        }
        Ok::<(), Error>(())
    };
    for ((y, x), cell) in cells {
        if y != row {
            emit(row, last, bounds.right, opacity(winding, 0))?;
            (row, last, winding) = (y, bounds.left, 0);
        }
        emit(row, last, x, opacity(winding, 0))?;
        winding += cell.winding;
        emit(
            row,
            x.max(bounds.left),
            x + 1,
            opacity(winding, cell.moment),
        )?;
        last = x + 1;
    }
    emit(row, last, bounds.right, opacity(winding, 0))?;
    Ok(result)
}

fn interpolate(delta: i64, offset: i64, span: i64) -> i64 {
    let numerator = i128::from(delta) * i128::from(offset);
    let divisor = i128::from(span);
    if divisor < 0 {
        ((-numerator).div_euclid(-divisor)) as i64
    } else {
        numerator.div_euclid(divisor) as i64
    }
}

fn opacity(winding: i64, moment: i64, even_odd: bool) -> u8 {
    let area = (winding * (2 * CELL) - moment)
        .div_euclid(2 * CELL)
        .unsigned_abs();
    let coverage = if even_odd {
        let phase = area % 512;
        phase.min(512 - phase)
    } else {
        area
    };
    coverage.min(255) as u8
}
