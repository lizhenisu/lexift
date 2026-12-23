use super::{
    AREA, Check, HOLE, ORDER, Rect, Role, Screen, cards, guard, pair, require, source::Source,
};
use cards::Window;
use lexift_capture::{
    Frozen, Image, Layer, Point,
    combine::Mode,
    layers::{self, DraftOutput, Selection},
};
use lexift_desktop_capture::{Options, Scene, restrict_capture_for_test, snapshot};
use lexift_platform::freeze;
use std::{fs::OpenOptions, io::Write, sync::atomic::AtomicBool};

fn scene() -> Check<Scene> {
    let scene = snapshot(Options {
        windows: true,
        cursor: false,
    })
    .map_err(|_| "snapshot")?;
    scene.retire_queries();
    Ok(scene)
}

pub(super) fn store(label: &str, image: &Image) -> Check<()> {
    guard()?;
    let png = image.png().map_err(|_| "encode")?;
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(format!("{label}.png"))
        .map_err(|_| "new-artifact")?;
    file.write_all(&png).map_err(|_| "write")
}

pub(super) fn rgb_at(x: i32, y: i32) -> [u8; 3] {
    let point = Point { x, y };
    let mut result = Role::Screen.rgb();
    for role in ORDER {
        if !role.rect().contains(point) || role == Role::Near && HOLE.contains(point) {
            continue;
        }
        let alpha = u32::from(role.opacity().unwrap_or(255));
        for (dst, src) in result.iter_mut().zip(role.rgb()) {
            *dst = ((u32::from(*dst) * (255 - alpha) + u32::from(src) * alpha + 127) / 255) as u8;
        }
    }
    result
}

fn matches_pixels(frame: &Image) -> bool {
    frame
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .all(|(i, pixel)| {
            let x = (i % AREA.width() as usize) as i32;
            let y = (i / AREA.width() as usize) as i32;
            let tolerance = u8::from(Role::Glass.rect().contains(Point { x, y }));
            pixel[3] == 255
                && rgb_at(x, y)
                    .iter()
                    .zip(pixel)
                    .all(|(a, b)| a.abs_diff(*b) <= tolerance)
        })
}

fn child_test(cards: &[Window], layout: [Screen; 2]) -> Check<Vec<Window>> {
    let mut children = Vec::new();
    for (card, screen) in cards.iter().zip(layout) {
        for role in ORDER {
            children.push(Window::layer(screen, role, Some(card))?);
        }
    }
    cards::settle()?;
    let desktop = freeze::desktop().map_err(|_| "child-client")?;
    let frozen = Scene::from_desktop(desktop)
        .frozen()
        .map_err(|_| "frames")?;
    let mut valid = true;
    for screen in layout {
        let image = frozen.crop(screen.area(AREA)).map_err(|_| "child-area")?;
        store(&format!("{}-children", screen.dpi), &image)?;
        let correct = matches_pixels(&image);
        let index = (123 * AREA.width() as usize + 90) * 4;
        let sample = &image.pixels[index..index + 3];
        println!(
            "children {} {} {} {} {}",
            screen.dpi, correct, sample[0], sample[1], sample[2]
        );
        valid &= correct;
    }
    require(valid, "child-omission")?;
    Ok(children)
}

fn find(layers: &[Layer], id: isize) -> Check<usize> {
    layers
        .iter()
        .position(|layer| layer.candidate.window.0 == id)
        .ok_or("missing-layer")
}

fn masked(frozen: &Frozen, rect: Rect, selection: &Selection) -> Check<Image> {
    let mut image = frozen.crop(rect).map_err(|_| "crop")?;
    layers::clip_pixels(
        &mut image.pixels,
        rect,
        &selection.mask,
        &AtomicBool::new(false),
    )
    .map_err(|_| "visibility")?;
    Ok(image)
}

fn selection(layers: &[Layer]) -> Selection {
    Selection {
        layers: layers.to_vec(),
        ..Default::default()
    }
}

fn prove(
    source: &Source,
    screen: Screen,
    layers: &[Layer],
    frozen: &Frozen,
    lane: Option<&str>,
) -> Check<()> {
    let prefix = match lane {
        Some(name) => format!("{}-{name}", screen.dpi),
        None => screen.dpi.to_string(),
    };
    let layout = frozen.layout();
    let role_id = |role| source.hwnd(screen, role);
    for role in ORDER {
        if role == Role::Invisible {
            require(
                !layers
                    .iter()
                    .any(|layer| layer.candidate.window.0 == role_id(role)),
                "invisible",
            )?;
            continue;
        }
        let layer = &layers[find(layers, role_id(role))?];
        require(
            layer.candidate.process_id == source.pid()
                && layer.candidate.bounds == screen.area(role.rect())
                && layer.selectable
                    == matches!(
                        role,
                        Role::Front | Role::Back | Role::Hidden | Role::Detached
                    ),
            "layer-role",
        )?;
        if role == Role::Near {
            require(layer.coverage.len() > 1, "region-shape")?;
        }
    }
    let mut clicked = selection(layers);
    let hidden = find(layers, role_id(Role::Hidden))?;
    let hidden_mask = clicked
        .output_target(DraftOutput::Window(hidden), &layout)
        .map_err(|_| "hidden-output")?;
    require(hidden_mask.is_empty(), "covered-layer-not-empty")?;
    for (x, y, role) in [
        (24, 24, Some(Role::Back)),
        (180, 84, Some(Role::Front)),
        (90, 123, None),
        (273, 160, None),
        (298, 172, Some(Role::Front)),
        (300, 188, Some(Role::Back)),
        (575, 55, None),
        (714, 127, Some(Role::Detached)),
    ] {
        let hit = clicked
            .candidate_at(screen.point(x, y))
            .map(|(_, layer)| layer.candidate.window.0);
        require(hit == role.map(role_id), "selection-hit")?;
    }
    clicked
        .pick(screen.point(32, 66), &layout)
        .map_err(|_| "pick-back")?;
    let back = masked(frozen, screen.area(Role::Back.rect()), &clicked)?;
    store(&format!("{prefix}-back"), &back)?;
    clicked.adjustment = Some(Mode::Add);
    clicked
        .pick(screen.point(405, 72), &layout)
        .map_err(|_| "pick-front")?;
    let both = masked(frozen, screen.area(AREA), &clicked)?;
    store(&format!("{prefix}-both"), &both)?;
    clicked.adjustment = Some(Mode::Remove);
    clicked
        .pick(screen.point(405, 72), &layout)
        .map_err(|_| "remove-front")?;
    let restored = masked(frozen, screen.area(Role::Back.rect()), &clicked)?;
    require(restored == back, "remove-changed")?;
    if lane.is_some() {
        store(&format!("{prefix}-restored"), &restored)?;
    }
    let mut drag = selection(layers);
    drag.adjust_rect(screen.area(AREA), &layout)
        .map_err(|_| "drag")?;
    let result = masked(frozen, screen.area(AREA), &drag)?;
    require(matches_pixels(&result), "drag-colors")?;
    store(&format!("{prefix}-drag"), &result)?;
    println!(
        "selected {prefix} {} true true true",
        screen.area(AREA).left < 0 || screen.area(AREA).top < 0
    );
    Ok(())
}

fn gap(frozen: &Frozen) -> Check<()> {
    let layout = frozen.layout();
    for r in &layout {
        for x in [r.left, r.right] {
            for y in [r.top, r.bottom] {
                let test = Rect::new(x - 52, y - 42, x + 52, y + 42);
                let parts: Vec<_> = layout.iter().filter_map(|s| s.intersection(test)).collect();
                if parts.len() != 2 || !frozen.bounds().contains_rect(test) {
                    continue;
                }
                let occupied: u32 = parts.iter().map(|p| p.width() * p.height()).sum();
                let area = test.width() * test.height();
                if occupied >= area {
                    continue;
                }
                let mut drag = Selection::default();
                drag.adjust_rect(test, &layout).map_err(|_| "seam")?;
                let image = masked(frozen, test, &drag)?;
                let clear = image
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| p[3] == 0)
                    .count();
                require(clear == (area - occupied) as usize, "gap-alpha")?;
                store("seam", &image)?;
                // Record only intersections inside the tiny sample, never
                // the actual display origin, names or desktop coordinates.
                for piece in parts {
                    println!(
                        "clip {} {} {} {}",
                        piece.left - test.left,
                        piece.top - test.top,
                        piece.right - test.left,
                        piece.bottom - test.top
                    );
                }
                println!("seam 2 {clear}");
                return Ok(());
            }
        }
    }
    println!("seam 0 0");
    Ok(())
}

fn perturb(source: &mut Source, before: &Scene, layout: [Screen; 2]) -> Check<()> {
    let original = before.layers.as_deref().ok_or("unreliable")?;
    for (command, role, accepted) in [
        ("disjoint", Role::Detached, true),
        ("overlap", Role::Front, false),
    ] {
        source.command(command)?;
        let observed = scene()?;
        let new = observed.layers.as_deref().ok_or("order-transition")?;
        for screen in layout {
            let target = source.hwnd(screen, role);
            let back = source.hwnd(screen, Role::Back);
            let prior = find(original, target)?;
            let after = find(new, target)?;
            require(
                prior < find(original, back)?
                    && after > find(new, back)?
                    && original[prior].candidate.bounds == new[after].candidate.bounds,
                "order-change",
            )?;
            let hit = selection(new)
                .candidate_at(screen.point(180, 84))
                .map(|(_, l)| l.candidate.window.0);
            let top = if accepted { Role::Front } else { Role::Hidden };
            require(hit == Some(source.hwnd(screen, top)), "order-hit")?;
        }
        require(layers::stable(original, new) == accepted, "order-stability")?;
        println!("order {command} {accepted}");
        source.command("stack")?;
        require(
            scene()?.layers.as_deref() == Some(original),
            "order-recovery",
        )?;
    }
    for (command, role, accepted) in [
        ("far", Role::Far, true),
        ("near", Role::Near, false),
        ("front", Role::Front, false),
    ] {
        source.command(command)?;
        let observed = scene()?;
        let new = observed.layers.as_deref().ok_or("transition")?;
        for screen in layout {
            let id = source.hwnd(screen, role);
            let old = original[find(original, id)?].candidate;
            let now = new[find(new, id)?].candidate;
            require(
                now.bounds.left == old.bounds.left + 31,
                "geometry-not-updated",
            )?;
            if role == Role::Front {
                require(
                    !before.is_current(old) && observed.is_current(now),
                    "old-target-retained",
                )?;
            }
        }
        require(
            layers::stable(original, new) == accepted,
            "visibility-stability",
        )?;
        println!("moved {command} {accepted}");
        source.command("restore")?;
    }
    source.command("pulse")?;
    let mut refused = 0;
    for _ in 0..6 {
        if scene()?.layers.is_none() {
            refused += 1;
            break;
        }
    }
    source.command("stop")?;
    let restored = scene()?;
    require(
        restored
            .layers
            .as_ref()
            .is_some_and(|new| layers::stable(original, new)),
        "recovery",
    )?;
    println!("inconsistent {refused} recovered");
    require(refused == 1, "unstable-not-observed")
}

pub(super) fn run(layout: [Screen; 2], layer_scene: bool) -> Check<()> {
    // First verify that actual foreign top-level test windows occlude the
    // cards and force the standard native guard to refuse all pixel access.
    let cards = layout
        .into_iter()
        .map(Window::screen)
        .collect::<Check<Vec<_>>>()?;
    let ids: Vec<_> = cards.iter().map(|w| w.raw() as isize).collect();
    freeze::restrict_desktop_for_test(std::process::id(), &ids).map_err(|_| "dc-guard")?;
    let mut source = Source::open()?;
    restrict_capture_for_test(source.pid()).map_err(|_| "layout-guard")?;
    for screen in layout {
        source.hits(screen)?;
    }
    require(
        freeze::desktop().is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied),
        "occlusion-not-refused",
    )?;
    println!("guard blocked 18");
    // Return the strict, full-display, private clients to the front. The
    // separate source's own z-order is unchanged. No guard is overridden.
    for card in &cards {
        card.raise(false)?;
        card.redraw()?;
    }
    cards::settle()?;
    let children = if layer_scene {
        // These two single-colour clients supply the layout guard
        // and seam only. The scene's selected pixels come from pair::scene.
        for (card, screen) in cards.iter().zip(layout) {
            card.verify_card(screen, Role::Screen, None)?;
        }
        Vec::new()
    } else {
        match child_test(&cards, layout) {
            Ok(windows) => {
                println!("pixels child-client");
                windows
            }
            Err(cause @ ("create-window" | "alpha" | "child-omission")) => {
                println!("pixels gdi-composite {cause}");
                cards::fallback();
                for card in &cards {
                    card.redraw()?;
                }
                cards::settle()?;
                vec![]
            }
            Err(stage) => return Err(stage),
        }
    };
    let first = scene()?;
    let layers = first.layers.as_deref().ok_or("no-initial-layers")?;
    let frame = first.frozen().map_err(|_| "snapshot-buffer")?;
    require(layers.len() == 14, "unrelated-layer")?;
    let views = if layer_scene {
        let views = pair::scene::read(layout)?;
        // Revalidate the exact controlled top-level sequence on both sides
        // of the two readbacks. No changed or missing layer can be ignored.
        let after = scene()?;
        require(
            after.layers.as_deref() == Some(layers),
            "scene-layout-changed",
        )?;
        println!("scene stable 14");
        Some(views)
    } else {
        None
    };
    source.command("front")?;
    for screen in layout {
        let prior = layers[find(layers, source.hwnd(screen, Role::Front))?].candidate;
        require(!first.is_current(prior), "movement-not-visible")?;
        if let Some(views) = &views {
            for view in views.iter().filter(|v| v.dpi == screen.dpi) {
                prove(&source, screen, layers, &view.frozen, Some(view.method))?;
            }
        } else {
            prove(&source, screen, layers, &frame, None)?;
        }
    }
    source.command("restore")?;
    gap(&frame)?;
    perturb(&mut source, &first, layout)?;
    source.close()?;
    drop(children);
    drop(cards);
    cards::settle()?;
    require(
        !lexift_desktop_capture::is_fixture(source.pid()),
        "retired-geometry",
    )?;
    require(
        freeze::desktop().is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied),
        "retired-pixels",
    )?;
    if layer_scene {
        println!("scene retired");
    } else {
        println!("passed");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_expose_the_right_opaque_or_blended_owner() {
        assert_eq!(rgb_at(24, 24), [34, 118, 191]);
        assert_eq!(rgb_at(180, 84), [242, 154, 58]);
        assert_eq!(rgb_at(90, 123), [119, 91, 147]);
        assert_eq!(rgb_at(204, 121), [223, 109, 81]);
        assert_eq!(rgb_at(273, 160), [62, 195, 146]);
        assert_eq!(rgb_at(298, 172), [242, 154, 58]);
        assert_eq!(rgb_at(298, 188), [34, 118, 191]);
        assert_eq!(rgb_at(419, 211), [35, 50, 74]);
    }

    #[test]
    fn physical_drag_clears_the_missing_quadrant_and_keeps_negative_pixels() {
        use lexift_capture::Frame;
        let screens = Frozen::new(vec![
            Frame::new(
                Rect::new(-64, -56, 0, 56),
                96,
                [34, 118, 191, 255].repeat(64 * 112).into(),
            )
            .unwrap(),
            Frame::new(
                Rect::new(0, 0, 64, 56),
                120,
                [242, 154, 58, 255].repeat(64 * 56).into(),
            )
            .unwrap(),
        ])
        .unwrap();
        let area = Rect::new(-52, -42, 52, 42);
        let mut drag = Selection::default();
        drag.adjust_rect(area, &screens.layout()).unwrap();
        let output = masked(&screens, area, &drag).unwrap();
        for (i, pixel) in output.pixels.as_chunks::<4>().0.iter().enumerate() {
            let expected = match (i % 104 < 52, i / 104 < 42) {
                (true, _) => [34, 118, 191, 255],
                (false, true) => [0; 4],
                (false, false) => [242, 154, 58, 255],
            };
            assert_eq!(*pixel, expected);
        }
    }
}
