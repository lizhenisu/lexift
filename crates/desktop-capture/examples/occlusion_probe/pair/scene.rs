//! Materialize the actual post-composition pixels used by the selection test.
//! Each method has a separate outcome. Never fill a missing sample from another.
use super::{AREA, Card, Check, Screen, cards, gdi, require, sample, wgc};
use lexift_capture::{Frame, Frozen};

pub(in crate::run) struct View {
    pub dpi: u32,
    pub method: &'static str,
    pub frozen: Frozen,
}

fn append(
    views: &mut Vec<View>,
    card: &Card,
    method: &'static str,
    readback: Check<Vec<u8>>,
) -> Check<()> {
    card.checked()?;
    let dpi = card.screen.dpi;
    let image = match readback {
        Ok(rgba) => sample(card, method, rgba)?,
        Err("wgc-unsupported") if method == "wgc" => {
            println!("pair {dpi} wgc unavailable wgc-unsupported");
            None
        }
        Err(stage)
            if (method == "wgc" && stage.starts_with("wgc-"))
                || (method == "print" && stage.starts_with("print-")) =>
        {
            println!("pair {dpi} {method} failed {stage}");
            None
        }
        Err(stage) => return Err(stage),
    };
    if let Some(image) = image {
        // Preserve DPI and physical coordinates. Pixels move, unmodified,
        // from the individually accepted card readback to the real frame.
        let frame = Frame::new(card.screen.area(AREA), dpi, image.pixels.into())
            .map_err(|_| "scene-frame")?;
        let frozen = Frozen::new(vec![frame]).map_err(|_| "scene-frozen")?;
        views.push(View {
            dpi,
            method,
            frozen,
        });
    }
    Ok(())
}

pub(in crate::run) fn read(layout: [Screen; 2]) -> Check<Vec<View>> {
    super::check_roi()?;
    let apartment = wgc::Apartment::open();
    let mut views = Vec::with_capacity(4);
    for display in layout {
        // The real top-level test windows have the same physical origin.
        // All eight children fit inside this fixed opaque client. The scene
        // probe has no top-level or monitor capture fallback.
        let card = Card::at(display, display.rect.left, display.rect.top)?;
        require(card.screen.area(AREA) == display.area(AREA), "scene-origin")?;
        let pixels = match &apartment {
            Ok(reader) => reader.read(&card),
            Err(stage) => Err(*stage),
        };
        append(&mut views, &card, "wgc", pixels)?;
        append(&mut views, &card, "print", gdi::print(&card))?;
        card.retire()?;
        cards::settle()?;
    }
    println!("pair retired");
    Ok(views)
}
