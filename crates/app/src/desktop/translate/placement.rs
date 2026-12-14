use super::*;

fn fit(work: Rect, x: i32, y: i32, width: i32, height: i32) -> Rect {
    let width = width.clamp(1, work.width());
    let height = height.clamp(1, work.height());
    Rect::new(
        x.clamp(work.x(), work.x() + work.width() - width),
        y.clamp(work.y(), work.y() + work.height() - height),
        width,
        height,
    )
}

fn overlap(a: Rect, b: Rect) -> i64 {
    let interval = |lo1: i32, n1: i32, lo2: i32, n2: i32| {
        ((i64::from(lo1) + i64::from(n1)).min(i64::from(lo2) + i64::from(n2))
            - i64::from(lo1.max(lo2)))
        .max(0)
    };
    interval(a.x(), a.width(), b.x(), b.width()) * interval(a.y(), a.height(), b.y(), b.height())
}

pub(super) fn initial(monitor: Monitor, cursor: Option<(i32, i32)>, occupied: &[Rect]) -> Rect {
    let work = monitor.work_area();
    let center = monitor.position(ui::WIDTH, ui::HEIGHT, 0.32);
    let gap = (monitor.dpi() as i32 * 14 + 48) / 96;
    let (w, h) = (center.width(), center.height());
    let mut candidates = Vec::with_capacity(12 + 5 * occupied.len());
    if let Some((x, y)) = cursor {
        for left in [x + gap, x - w - gap] {
            for top in [y + gap, y - h - gap] {
                if left >= work.x()
                    && top >= work.y()
                    && left + w <= work.x() + work.width()
                    && top + h <= work.y() + work.height()
                {
                    candidates.push(Rect::new(left, top, w, h));
                }
            }
        }
        let left = if x + gap + w <= work.x() + work.width() {
            x + gap
        } else {
            x - w - gap
        };
        let top = if y + gap + h <= work.y() + work.height() {
            y + gap
        } else {
            y - h - gap
        };
        candidates.push(fit(work, left, top, w, h));
    }
    candidates.push(center);
    for r in occupied {
        for (x, y) in [
            (r.x() + r.width() + gap, r.y()),
            (r.x() - w - gap, r.y()),
            (r.x(), r.y() + r.height() + gap),
            (r.x(), r.y() - h - gap),
            (r.x() + 2 * gap, r.y() + 2 * gap),
        ] {
            candidates.push(fit(work, x, y, w, h));
        }
    }
    *candidates
        .iter()
        .min_by_key(|&&r| occupied.iter().map(|&other| overlap(r, other)).sum::<i64>())
        .unwrap_or(&center)
}

/// Track logical size, not just the last physical size. Moving across
/// monitors can change both physical dimensions without a manual resize.
pub(super) struct Automatic(Option<(i32, i32)>);
impl Default for Automatic {
    fn default() -> Self {
        Self(Some((ui::WIDTH, ui::HEIGHT)))
    }
}
impl Automatic {
    pub(super) fn resize(
        &mut self,
        wanted: i32,
        window: &mut Window,
        cx: &mut App,
    ) -> io::Result<()> {
        let Some((last_w, last_h)) = self.0 else {
            return Ok(());
        };
        let rect = NativeWindow::from_window(window)?.bounds()?;
        let monitor = Monitor::at_point(rect.x() + rect.width() / 2, rect.y() + rect.height() / 2)?;
        let expected = monitor.position(last_w, last_h, 0.);
        if rect.width().abs_diff(expected.width()) > 2
            || rect.height().abs_diff(expected.height()) > 2
        {
            self.0 = None;
            return Ok(());
        }
        let ideal = monitor.position(last_w, wanted, 0.);
        let next = fit(
            monitor.work_area(),
            rect.x(),
            rect.y(),
            rect.width(),
            ideal.height(),
        );
        if next != rect {
            surface::place(window, cx, next)?;
        }
        self.0 = Some((last_w, wanted));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Rect, fit, overlap};
    #[test]
    fn work_area_origin_and_overlap_are_physical() {
        let work = Rect::new(-1280, -220, 1240, 998);
        let top = fit(work, -1300, -400, 635, 470);
        assert_eq!(top, Rect::new(-1280, -220, 635, 470));
        assert_eq!(overlap(top, work), 635 * 470);
        assert_eq!(overlap(top, fit(work, 0, 800, 635, 470)), 0);
        assert_eq!(fit(work, -10, 1, 4000, 2000), work);
    }
}
