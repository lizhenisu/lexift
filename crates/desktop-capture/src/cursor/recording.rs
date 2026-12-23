//! One observation per eligible frame. The metadata and decoder are supplied
//! together by the native adapter, or by a fully synthetic test.
use super::{Cursor, Point, Rect, bounds_at};

fn can_reach(region: Rect, point: Point) -> bool {
    // The hotspot can lie just outside the region while the icon straddles
    // its edge. Widen in i64 so a virtual desktop near i32::MIN is safe.
    let margin = i64::from(Cursor::MAX_SIDE - 1);
    let near = |start: i32, end: i32, coordinate: i32| {
        (i64::from(start) - margin..i64::from(end) + margin).contains(&i64::from(coordinate))
    };
    near(region.left, region.right, point.x) && near(region.top, region.bottom, point.y)
}

pub(super) fn sample<H: Copy + Eq>(
    region: Rect,
    mut metadata: impl FnMut() -> Option<(H, Point)>,
    decode: impl FnOnce(H, Point, Rect) -> Option<Cursor>,
) -> Option<Cursor> {
    region.pixel_bytes().ok()?;
    let (handle, start) = metadata()?;
    if !can_reach(region, start) {
        return None;
    }
    let mut cursor = decode(handle, start, region)?;
    // Never put a departed or replaced shape into the frame. If the same
    // shape moved during conversion keep its physical hotspot offset, without
    // rescaling it or reusing pixels from a previous frame.
    let (current, end) = metadata()?;
    if current != handle || cursor.hotspot != start {
        return None;
    }
    if end != start {
        let previous = cursor.bounds;
        let dx = start.x.checked_sub(previous.left)?.try_into().ok()?;
        let dy = start.y.checked_sub(previous.top)?.try_into().ok()?;
        cursor.bounds = bounds_at(
            end,
            (dx, dy),
            previous.width() as i32,
            previous.height() as i32,
        )?;
        cursor.hotspot = end;
    }
    cursor.intersects(region).then_some(cursor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lexift_capture::cursor::Pixels;

    const REGION: Rect = Rect::new(-120, -10, -20, 50);
    const POINT: Point = Point { x: -121, y: -8 };

    fn image(point: Point, color: u8) -> Cursor {
        Cursor {
            bounds: bounds_at(point, (1, 2), 4, 3).unwrap(),
            hotspot: point,
            pixels: Pixels::Alpha([color, 3, 5, 255].repeat(12)),
        }
    }

    #[test]
    fn invalid_far_and_hidden_samples_stop_before_icon_conversion() {
        for area in [Rect::default(), Rect::new(i32::MIN, -1, i32::MAX, 2)] {
            assert!(
                sample::<u32>(area, || panic!("metadata"), |_, _, _| panic!("shape")).is_none()
            );
        }
        for observation in [
            None,
            Some((
                1,
                Point {
                    x: REGION.left - 512,
                    ..POINT
                },
            )),
            Some((
                1,
                Point {
                    x: REGION.right + 511,
                    ..POINT
                },
            )),
            Some((
                1,
                Point {
                    y: REGION.top - 512,
                    ..POINT
                },
            )),
            Some((
                1,
                Point {
                    y: REGION.bottom + 511,
                    ..POINT
                },
            )),
        ] {
            assert!(sample(REGION, || observation, |_, _, _| panic!("shape")).is_none());
        }
        assert!(can_reach(
            REGION,
            Point {
                x: REGION.left - 511,
                ..POINT
            }
        ));
        assert!(can_reach(
            REGION,
            Point {
                y: REGION.bottom + 510,
                ..POINT
            }
        ));
    }

    #[test]
    fn hotspot_outside_the_region_can_move_while_the_same_shape_is_decoded() {
        for end in [POINT, Point { x: -21, y: 49 }] {
            let mut events = [(9, POINT), (9, end)].into_iter();
            let cursor = sample(
                REGION,
                || events.next(),
                |handle, position, area| {
                    assert_eq!((handle, position, area), (9, POINT, REGION));
                    Some(image(position, 50))
                },
            )
            .unwrap();
            assert_eq!(cursor, image(end, 50));
            assert!(events.next().is_none());
            let mut frame = [9, 10, 11, 255].repeat(6000);
            cursor.compose_bgra(REGION, &mut frame);
            let changed = frame
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|&&p| p == [5, 3, 50, 255])
                .count();
            assert_eq!(changed, 6);
        }
    }

    #[test]
    fn no_stale_shape_survives_replacement_motion_failure_or_empty_overlap() {
        for after in [
            None,
            Some((10, POINT)),
            Some((9, Point { x: -124, ..POINT })),
            Some((
                9,
                Point {
                    x: i32::MIN,
                    ..POINT
                },
            )),
        ] {
            let mut events = [Some((9, POINT)), after].into_iter().flatten();
            assert!(sample(REGION, || events.next(), |_, p, _| Some(image(p, 99))).is_none());
        }
        let current = || Some((9, POINT));
        assert!(sample(REGION, current, |_, _, _| None).is_none());
        for pixels in [
            Pixels::Alpha(vec![0; 48]),
            Pixels::Raster {
                and: vec![255; 12],
                xor: vec![0; 36],
            },
        ] {
            let invisible = Cursor {
                pixels,
                ..image(POINT, 3)
            };
            assert!(sample(REGION, current, |_, _, _| Some(invisible)).is_none());
        }
        // Handle reuse must not cache the first icon, even at the same point.
        for color in [12, 199] {
            let cursor = sample(REGION, current, |_, p, _| Some(image(p, color))).unwrap();
            assert_eq!(cursor, image(POINT, color));
        }
    }

    #[test]
    fn malformed_hotspots_and_overflow_never_wrap_onto_another_monitor() {
        assert_eq!(
            bounds_at(POINT, (1, 2), 4, 3),
            Some(Rect::new(-122, -10, -118, -7))
        );
        for (offset, width, height) in [
            ((0, 0), 0, 3),
            ((0, 0), 4, 513),
            ((0, 0), 513, 3),
            ((4, 2), 4, 3),
            ((1, 3), 4, 3),
            ((u32::MAX, 1), 4, 3),
        ] {
            assert!(bounds_at(POINT, offset, width, height).is_none());
        }
        for edge in [i32::MIN, i32::MAX] {
            assert!(bounds_at(Point { x: edge, ..POINT }, (1, 2), 4, 3).is_none());
            assert!(bounds_at(Point { y: edge, ..POINT }, (1, 2), 4, 3).is_none());
        }
    }
}
