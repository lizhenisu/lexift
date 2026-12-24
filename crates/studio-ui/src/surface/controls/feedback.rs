use super::*;

/// Keep the top-centre position whenever possible. A nearest unobstructed
/// placement lies on the viewport edge or on one of the reserved edges.
fn slot(
    view: Size<Pixels>,
    desired: Size<Pixels>,
    controls: &[Bounds<Pixels>],
    selection: Option<Bounds<Pixels>>,
) -> Bounds<Pixels> {
    let gap = px(12.);
    let width = desired.width.min((view.width - gap * 2.).max(px(1.)));
    let height = desired.height.min((view.height - gap * 2.).max(px(1.)));
    let centre = ((view.width - width) / 2.).max(gap);
    let right = (view.width - gap - width).max(gap);
    let bottom = (view.height - gap - height).max(gap);
    let top = px(24.).min(bottom);
    let edges = || controls.iter().copied().chain(selection);
    let xs = [centre, gap, right]
        .into_iter()
        .chain(edges().flat_map(|r| [r.left() - gap - width, r.right() + gap]));
    let ys = [top, gap, bottom]
        .into_iter()
        .chain(edges().flat_map(|r| [r.top() - gap - height, r.bottom() + gap]));
    let make = |x, y| Bounds::new(point(x, y), size(width, height));
    let mut best = make(centre, top);
    let mut score = (usize::MAX, true, px(f32::MAX));
    // Only visible control groups are passed in. No measurements or layout
    // state outlive this frame, even when dragging to another display.
    for y in ys.filter(|y| *y >= gap && *y <= bottom) {
        for x in xs.clone().filter(|x| *x >= gap && *x <= right) {
            let rect = make(x, y);
            let guard = rect.dilate(gap - px(1.));
            let rank = (
                controls.iter().filter(|r| guard.intersects(r)).count(),
                selection.is_some_and(|r| guard.intersects(&r)),
                (y - top).abs() * 3. + (x - centre).abs(),
            );
            if rank < score {
                if rank == (0, false, px(0.)) {
                    return rect;
                }
                best = rect;
                score = rank;
            }
        }
    }
    best
}

pub(super) fn feedback(
    detail: &'static str,
    window: &Window,
    controls: &[Bounds<Pixels>],
    selection: Option<Bounds<Pixels>>,
    cx: &App,
) -> AnyElement {
    let view = window.viewport_size();
    let rem = window.rem_size();
    let run = TextRun {
        len: detail.len(),
        font: font(cx.theme().font_family.clone()),
        color: cx.theme().popover_foreground,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let text_width = window
        .text_system()
        .shape_line(detail.into(), rem * 0.875, &[run], None)
        .width;
    let padding = rem * 2. + px(10.);
    let available = (view.width - px(24.) - padding).max(px(1.));
    let lines = if text_width > available {
        (text_width.as_f32() / available.as_f32()).ceil() + 1.
    } else {
        1.
    };
    let desired = size(text_width + padding, rem * (1. + 1.5 * lines) + px(6.));
    let bounds = slot(view, desired, controls, selection);
    h_flex()
        .absolute()
        .left(bounds.left())
        .top(bounds.top())
        .w(bounds.size.width)
        .justify_center()
        .child(
            card(cx)
                .min_w_0()
                .max_w(bounds.size.width)
                .px_4()
                .py_2()
                .text_sm()
                .whitespace_normal()
                .id("capture-feedback")
                .test_support()
                .accessibility_id("capture-feedback")
                .role(Role::Status)
                .aria_label(detail)
                .child(detail),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Bounds, point, px, size, slot};

    #[test]
    fn top_edge_message_avoids_the_label_rail_and_moved_controls() {
        let r = |x, y, w, h| Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
        for (view, label, rail, tools, area) in [
            (
                (1920., 1080.),
                r(656., 12., 136., 28.),
                r(662., 48., 44., 150.),
                r(12., 378., 956., 56.),
                r(8., 4., 640., 360.),
            ),
            (
                (900., 610.),
                r(370., 8., 136., 28.),
                r(375., 48., 44., 150.),
                r(12., 270., 870., 56.),
                r(6., 0., 355., 250.),
            ),
            (
                (640., 460.),
                r(130., 8., 136., 28.),
                r(152., 48., 44., 150.),
                r(24., 320., 592., 56.),
                r(0., 0., 125., 300.),
            ),
            (
                (800., 550.),
                r(334., 75., 136., 28.),
                r(335., 110., 44., 150.),
                r(12., 12., 770., 56.),
                r(0., 80., 325., 420.),
            ),
        ] {
            let limits = size(px(view.0), px(view.1));
            let reserved = [label, rail, tools];
            for width in [120., 340., 516., 650.] {
                let placed = slot(limits, size(px(width), px(72.)), &reserved, Some(area));
                for blocker in reserved {
                    assert!(!placed.dilate(px(8.)).intersects(&blocker));
                }
                assert!(placed.left() >= px(12.) && placed.right() <= limits.width - px(12.));
                assert!(placed.top() >= px(12.) && placed.bottom() <= limits.height - px(12.));
            }
        }
        let base = slot(
            size(px(1920.), px(1080.)),
            size(px(180.), px(46.)),
            &[],
            None,
        );
        assert_eq!(base.origin, point(px(870.), px(24.)));
    }
}
