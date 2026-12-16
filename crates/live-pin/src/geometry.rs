use super::{Failure, MAX_BYTES, POOL_SIZE, Pause, Rect, Request, SLOT_BYTES};

/// The source frame and drawable client in absolute desktop pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    pub frame: Rect,
    pub client: Rect,
    pub dpi: u32,
}
impl Geometry {
    fn valid(self) -> bool {
        self.frame.valid()
            && self.client.valid()
            && (48..=1536).contains(&self.dpi)
            && self.frame.right.checked_sub(self.frame.left).is_some()
            && self.frame.bottom.checked_sub(self.frame.top).is_some()
    }
    pub fn accept(self, request: Request) -> Result<Region, Failure> {
        if !self.valid() || self.frame != request.candidate.bounds {
            return Err(Failure::Changed);
        }
        let region = match request.region {
            Some(area) if self.client.contains_rect(area) => Region::Client {
                initial_dpi: self.dpi,
                offsets: translate(
                    area,
                    -i64::from(self.client.left),
                    -i64::from(self.client.top),
                )
                .ok_or(Failure::Selection)?,
            },
            Some(_) => return Err(Failure::Selection),
            None => Region::Full,
        };
        region.project(self, 0).map_err(|reason| match reason {
            Pause::Limit => Failure::Limit,
            _ => Failure::Selection,
        })?;
        Ok(region)
    }
}
fn translate(rect: Rect, x: i64, y: i64) -> Option<Rect> {
    let add = |edge: i32, d: i64| i32::try_from(i64::from(edge) + d).ok();
    Some(Rect::new(
        add(rect.left, x)?,
        add(rect.top, y)?,
        add(rect.right, x)?,
        add(rect.bottom, y)?,
    ))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Full,
    Client { initial_dpi: u32, offsets: Rect },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub surface: Rect,
    pub crop: Rect,
    pub dpi: u32,
    pub bytes: usize,
}
impl Region {
    fn crop(self, g: Geometry, surface: Rect) -> Option<Rect> {
        match self {
            Self::Full => Some(surface),
            Self::Client {
                initial_dpi,
                offsets,
            } => {
                if initial_dpi == 0 || offsets.left < 0 || offsets.top < 0 || !offsets.valid() {
                    return None;
                }
                let scale = |edge: i32| {
                    let d = i64::from(initial_dpi);
                    i32::try_from((i64::from(edge) * i64::from(g.dpi) + d / 2) / d).ok()
                };
                let current = Rect::new(
                    scale(offsets.left)?,
                    scale(offsets.top)?,
                    scale(offsets.right)?,
                    scale(offsets.bottom)?,
                );
                let absolute =
                    translate(current, i64::from(g.client.left), i64::from(g.client.top))?;
                if !g.client.contains_rect(absolute) || !g.frame.contains_rect(absolute) {
                    return None;
                }
                translate(absolute, -i64::from(g.frame.left), -i64::from(g.frame.top))
            }
        }
    }
    pub fn project(self, g: Geometry, previous: usize) -> Result<Slot, Pause> {
        if !g.valid() {
            return Err(Pause::OutsideClient);
        }
        let surface = Rect::new(
            0,
            0,
            g.frame.right - g.frame.left,
            g.frame.bottom - g.frame.top,
        );
        let crop = self.crop(g, surface).ok_or(Pause::OutsideClient)?;
        let bytes = crop.pixel_bytes().map_err(|_| Pause::Limit)?;
        let full = surface.pixel_bytes().map_err(|_| Pause::Limit)? as u64;
        // Two WGC surfaces, one staging texture, one private IPC slot, and
        // original/next/presented storage including renderer uploads.
        let projected = full
            .saturating_mul(u64::from(POOL_SIZE))
            .saturating_add((bytes.max(previous) as u64).saturating_mul(7));
        if bytes > SLOT_BYTES || projected > MAX_BYTES {
            return Err(Pause::Limit);
        }
        Ok(Slot {
            surface,
            crop,
            bytes,
            dpi: g.dpi,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use lexift_capture::{WindowCandidate, WindowToken};
    fn fixture() -> Geometry {
        Geometry {
            frame: Rect::new(-512, -10, 120, 396),
            client: Rect::new(-508, 20, 116, 392),
            dpi: 96,
        }
    }
    fn request(region: Option<Rect>) -> Request {
        Request::new(
            WindowCandidate {
                window: WindowToken(42),
                process_id: 1,
                bounds: fixture().frame,
                order: 0,
            },
            region,
        )
        .unwrap()
    }
    #[test]
    fn exact_client_edges_and_single_pixel_fail_closed() {
        let g = fixture();
        let full = g.accept(request(None)).unwrap().project(g, 0).unwrap();
        assert_eq!(full.crop, Rect::new(0, 0, 632, 406));
        let r = g.accept(request(Some(g.client))).unwrap();
        assert_eq!(r.project(g, 0).unwrap().crop, Rect::new(4, 30, 628, 402));
        for bad in [
            Rect {
                left: -509,
                ..g.client
            },
            Rect {
                top: 19,
                ..g.client
            },
            Rect {
                bottom: 393,
                ..g.client
            },
            Rect {
                right: 117,
                ..g.client
            },
        ] {
            assert_eq!(g.accept(request(Some(bad))), Err(Failure::Selection));
        }
    }
    #[test]
    fn move_dpi_shrink_pause_restore_without_drift() {
        let g = fixture();
        let r = g
            .accept(request(Some(Rect::new(-498, 36, -338, 156))))
            .unwrap();
        let moved = Geometry {
            frame: Rect::new(725, 0, 1525, 600),
            client: Rect::new(730, 36, 1520, 595),
            dpi: 120,
        };
        let projected = r.project(moved, 0).unwrap();
        assert_eq!(projected.crop, Rect::new(18, 56, 218, 206));
        let small = Geometry {
            client: Rect {
                right: 810,
                ..moved.client
            },
            ..moved
        };
        assert_eq!(r.project(small, 0), Err(Pause::OutsideClient));
        assert_eq!(r.project(moved, 0), Ok(projected));
        assert_eq!(moved.accept(request(None)), Err(Failure::Changed));
    }
    #[test]
    fn account_for_both_buffers_and_previous_crop() {
        let mut g = fixture();
        g.frame = Rect::new(0, 0, 1920, 1080);
        assert!(Region::Full.project(g, 0).is_ok());
        assert_eq!(Region::Full.project(g, usize::MAX), Err(Pause::Limit));
        g.frame = Rect::new(0, 0, 3840, 2160);
        assert_eq!(Region::Full.project(g, 0), Err(Pause::Limit));
        g.frame = Rect::new(i32::MIN, 1, i32::MAX, 4);
        assert_eq!(Region::Full.project(g, 0), Err(Pause::OutsideClient));
    }
}
