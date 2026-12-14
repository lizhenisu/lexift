use crate::{Monitor, Rect};

/// Keep the complete toolbar in the release monitor's physical work area,
/// outside a 12 DIP exclusion zone around *every* selected line.
pub fn toolbar_bounds(
    monitor: Monitor,
    rects: &[Rect],
    end: (i32, i32),
    width_dip: i32,
    height_dip: i32,
) -> Option<Rect> {
    let dpi = i64::from(monitor.dpi());
    if dpi == 0 || width_dip <= 0 || height_dip <= 0 || rects.is_empty() {
        return None;
    }
    let scaled = |n: i32| (i64::from(n) * dpi + 95) / 96;
    let (w, h, gap, margin) = (scaled(width_dip), scaled(height_dip), scaled(12), scaled(8));
    let work = monitor.work_area();
    let (x0, y0) = (i64::from(work.x()), i64::from(work.y()));
    let (left, top) = (x0 + margin, y0 + margin);
    let (right, bottom) = (
        x0 + i64::from(work.width()) - margin,
        y0 + i64::from(work.height()) - margin,
    );
    if right - left < w || bottom - top < h {
        return None;
    }
    let (ex, ey) = (i64::from(end.0), i64::from(end.1));
    let mut blocked = Vec::with_capacity(rects.len().min(256) + 1);
    let mut union = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    for &r in rects {
        if r.width() <= 0 || r.height() <= 0 {
            return None;
        }
        let (l, t) = (i64::from(r.x()) - gap, i64::from(r.y()) - gap);
        let (x2, y2) = (
            i64::from(r.x().checked_add(r.width())?) + gap,
            i64::from(r.y().checked_add(r.height())?) + gap,
        );
        union = (
            union.0.min(l),
            union.1.min(t),
            union.2.max(x2),
            union.3.max(y2),
        );
        if rects.len() <= 256 {
            blocked.push((l, t, x2, y2));
        }
    }
    if rects.len() > 256 {
        blocked.push(union);
    }
    // The mouse release itself is also an obstacle. Otherwise an unrelated
    // rectangle on another monitor could place a button beneath the pointer.
    blocked.push((ex - gap, ey - gap, ex + gap, ey + gap));
    let mut levels = vec![ey, ey - h, top, bottom - h];
    for &(_, t, _, b) in &blocked {
        levels.extend([t - h, b]);
    }
    for y in &mut levels {
        *y = (*y).clamp(top, bottom - h);
    }
    levels.sort_unstable();
    levels.dedup();
    let mut occupied = Vec::with_capacity(blocked.len());
    let mut best = None;
    for y in levels {
        // Sweep vertically distinct rows. Between two adjacent obstacle
        // boundaries the horizontal free intervals do not change.
        occupied.clear();
        occupied.extend(blocked.iter().filter_map(|&(l, t, r, b)| {
            (t < y + h && y < b && r > left && l < right).then_some((l.max(left), r.min(right)))
        }));
        occupied.sort_unstable();
        let mut first = left;
        for (l, r) in occupied.iter().copied().chain([(right, right)]) {
            if l - first >= w {
                for x in [
                    first,
                    l - w,
                    ex.clamp(first, l - w),
                    (ex - w).clamp(first, l - w),
                ] {
                    let dx = i128::from((x - ex).max(ex - x - w).max(0));
                    let dy = i128::from((y - ey).max(ey - y - h).max(0));
                    let d = dx * dx + dy * dy;
                    let close = d <= i128::from(scaled(24)).pow(2);
                    let diagonal =
                        (x + w <= union.0 || x >= union.2) && (y + h <= union.1 || y >= union.3);
                    // Prefer a nearby diagonal, then the closest reachable
                    // side. Never move a distant corner ahead of a near line.
                    let score = (
                        !close,
                        close && !diagonal,
                        d,
                        !diagonal,
                        y < ey,
                        x < ex,
                        y,
                        x,
                    );
                    if best.is_none_or(|(old, _, _)| score < old) {
                        best = Some((score, x, y));
                    }
                }
            }
            first = first.max(r);
        }
    }
    let (_, x, y) = best?;
    let result = Rect::new(
        x.try_into().ok()?,
        y.try_into().ok()?,
        w.try_into().ok()?,
        h.try_into().ok()?,
    );
    (toolbar_opacity(result, end, monitor.dpi()) > 0).then_some(result)
}

/// Full opacity within 24 DIPs of the nearest toolbar edge. Zero means close.
pub fn toolbar_opacity(bounds: Rect, point: (i32, i32), dpi: u32) -> u8 {
    if dpi == 0 || bounds.width() <= 0 || bounds.height() <= 0 {
        return 0;
    }
    let gap = |origin: i32, span: i32, coordinate: i32| {
        let x = f64::from(coordinate) - f64::from(origin);
        (-x).max(x - f64::from(span)).max(0.)
    };
    let dx = gap(bounds.x(), bounds.width(), point.0);
    let dy = gap(bounds.y(), bounds.height(), point.1);
    let distance = dx.hypot(dy) * 96. / f64::from(dpi);
    if distance >= 220. {
        return 0;
    }
    (((220. - distance) * 255. / 196.).round().clamp(1., 255.)) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    fn display(dpi: u32) -> Monitor {
        Monitor {
            bounds: Rect::new(-1920, -140, 1920, 1080),
            work_area: Rect::new(-1880, -100, 1880, 1000),
            dpi,
            primary: false,
        }
    }
    #[test]
    fn four_corners_and_disjoint_cross_screen_ranges_stay_clear() {
        for dpi in [96, 120] {
            let screen = display(dpi);
            let gap = if dpi == 96 { 12 } else { 15 };
            let margin = if dpi == 96 { 8 } else { 10 };
            for (x, y) in [(-1880, -100), (-30, -100), (-1880, 880), (-30, 880)] {
                let lines = [
                    Rect::new(x, y, 30, 20),
                    Rect::new(0, -100, 900, 25),
                    Rect::new(-800, 200, 110, 16),
                ];
                let bar = toolbar_bounds(screen, &lines, (x + 6, y + 5), 144, 44).unwrap();
                let (r, b) = (bar.x() + bar.width(), bar.y() + bar.height());
                assert!(
                    bar.x() >= -1880 + margin
                        && bar.y() >= -100 + margin
                        && r <= -margin
                        && b <= 900 - margin
                );
                for line in lines {
                    assert!(
                        r + gap <= line.x()
                            || bar.x() >= line.x() + line.width() + gap
                            || b + gap <= line.y()
                            || bar.y() >= line.y() + line.height() + gap
                    );
                }
            }
        }
    }
    #[test]
    fn no_room_missing_or_malformed_bounds_do_not_cover_the_selection() {
        let screen = display(120);
        for lines in [
            vec![],
            vec![screen.bounds()],
            vec![Rect::new(3, 4, 0, 10)],
            vec![Rect::new(i32::MAX, 0, 1, 1)],
        ] {
            assert_eq!(toolbar_bounds(screen, &lines, (-600, 200), 130, 48), None);
        }
        assert!(
            toolbar_bounds(
                screen,
                &[Rect::new(-330, 195, 25, 11)],
                (-330, 200),
                1900,
                50
            )
            .is_none()
        );
    }
    #[test]
    fn long_selection_collapses_and_fade_distances_are_physical() {
        let lines = (0..300)
            .map(|k| Rect::new(-1470 + k, 14, 2, 32))
            .collect::<Vec<_>>();
        let bar = toolbar_bounds(display(96), &lines, (-1200, 42), 120, 40).unwrap();
        assert!(
            bar.y() >= 58
                || bar.y() + bar.height() <= 2
                || bar.x() >= -1157
                || bar.x() + bar.width() <= -1482
        );
        assert_eq!(toolbar_opacity(bar, (bar.x() - 30, bar.y()), 120), 255);
        assert_eq!(toolbar_opacity(bar, (bar.x() - 275, bar.y()), 120), 0);
        assert!(matches!(
            toolbar_opacity(bar, (bar.x() - 100, bar.y()), 120),
            1..=254
        ));
    }
}
