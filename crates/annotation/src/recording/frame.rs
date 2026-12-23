use super::*;

/// The complete visible set of disjoint, straight RGBA tiles. A backend
/// can reuse unchanged Arc identities and retire any tiles no longer present.
#[derive(Debug)]
pub struct Frame {
    region: Rect,
    tiles: Vec<Arc<Image>>,
}

impl Frame {
    pub(super) fn new(region: Rect, tiles: Vec<Arc<Image>>) -> Self {
        Self { region, tiles }
    }

    pub fn bounds(&self) -> Rect {
        self.region
    }

    pub fn tiles(&self) -> &[Arc<Image>] {
        &self.tiles
    }

    pub(super) fn tile(&self, bounds: Rect) -> Option<&Arc<Image>> {
        self.tiles
            .binary_search_by_key(&(bounds.top, bounds.left), |t| {
                (t.bounds.top, t.bounds.left)
            })
            .ok()
            .map(|ix| &self.tiles[ix])
    }

    /// Overlay these marks exactly once over a fresh opaque BGRA frame.
    /// Cursor composition, if requested, belongs to the consumer afterwards.
    pub fn composite_bgra(&self, dst: &mut [u8]) -> Result<()> {
        if dst.len() != self.region.pixel_bytes()? {
            return Err(Error::new("Invalid recording destination dimensions"));
        }
        let pitch = self.region.width() as usize * 4;
        for tile in &self.tiles {
            let x = (tile.bounds.left - self.region.left) as usize * 4;
            let y = (tile.bounds.top - self.region.top) as usize;
            let width = tile.width() as usize * 4;
            for (row, src) in tile.pixels.chunks_exact(width).enumerate() {
                let start = (y + row) * pitch + x;
                let output = &mut dst[start..start + width];
                for (p, &[r, g, b, alpha]) in output
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(src.as_chunks::<4>().0)
                {
                    if alpha == 0 {
                        continue;
                    }
                    if alpha == 255 {
                        *p = [b, g, r, alpha];
                        continue;
                    }
                    let a = u32::from(alpha);
                    let inv = 255 - a;
                    for (dst, src) in p.iter_mut().zip([b, g, r]) {
                        *dst = ((u32::from(src) * a + u32::from(*dst) * inv + 127) / 255) as u8;
                    }
                    p[3] = 255;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_over_uses_straight_alpha_without_swapping_red_and_blue() {
        let area = Rect::new(-6, -9, -2, -8);
        let tile = Image::new(
            area,
            vec![
                255, 0, 0, 128, 255, 0, 0, 128, 10, 11, 12, 0, 255, 0, 0, 128,
            ],
        )
        .unwrap();
        let frame = Frame::new(area, vec![Arc::new(tile)]);
        let mut target = [255, 0, 0, 255, 255, 0, 0, 128, 9, 8, 7, 6, 0, 0, 255, 0];
        frame.composite_bgra(&mut target).unwrap();
        assert_eq!(
            target,
            [
                127, 0, 128, 255, 127, 0, 128, 255, 9, 8, 7, 6, 0, 0, 255, 255
            ]
        );
    }
}
