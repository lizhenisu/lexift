use super::*;

pub(super) fn region(rect: Rect) -> Region {
    Region::new(
        rect.x(),
        rect.y(),
        rect.x() + rect.width(),
        rect.y() + rect.height(),
    )
}
pub(super) fn native(rect: Region) -> Rect {
    Rect::new(
        rect.left,
        rect.top,
        rect.width() as i32,
        rect.height() as i32,
    )
}
pub(super) fn toolbar(
    monitor: Monitor,
    selection: Region,
    width: i32,
    height: i32,
    tools: bool,
) -> Rect {
    let full = monitor.position(width, height, 0.5);
    let gap = (monitor.dpi() as f32 / 96. * 10.).round() as i32;
    around(
        monitor.work_area(),
        selection,
        full.width(),
        full.height(),
        gap,
        tools,
    )
}
fn around(work: Rect, s: Region, w: i32, h: i32, gap: i32, above: bool) -> Rect {
    let x_min = work.x();
    let x_max = work.x() + work.width() - w;
    let x = (s.left + (s.width() as i32 - w) / 2).clamp(x_min, x_max);
    let top = work.y();
    let bottom = work.y() + work.height() - h;
    let before = s.top - h - gap;
    let after = s.bottom + gap;
    let y = match (before >= top, after <= bottom, above) {
        (true, _, true) => before,
        (_, true, false) => after,
        (_, _, true) => top + gap,
        (_, _, false) => bottom - gap,
    };
    Rect::new(x, y.clamp(top, bottom), w, h)
}
#[cfg(test)]
mod tests {
    use super::{Rect, Region, around};
    #[test]
    fn virtual_monitor_and_fullscreen_controls_remain_accessible() {
        let work = Rect::new(-1920, -128, 1920, 1010);
        let all = Region::new(-1920, -180, 0, 900);
        assert_eq!(
            around(work, all, 780, 68, 12, false),
            Rect::new(-1350, 802, 780, 68)
        );
        assert_eq!(
            around(work, all, 780, 68, 12, true),
            Rect::new(-1350, -116, 780, 68)
        );
        let small = Region::new(-134, 150, -4, 240);
        assert_eq!(
            around(work, small, 780, 68, 12, false),
            Rect::new(-780, 252, 780, 68)
        );
        assert_eq!(
            around(work, small, 780, 68, 12, true),
            Rect::new(-780, 70, 780, 68)
        );
    }
}
