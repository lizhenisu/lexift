//! UI Automation returns an owned SAFEARRAY of (left, top, width, height)
//! in physical desktop pixels. Round outwards to protect every selected glyph.
use super::{Error, IUIAutomationTextRange};
use crate::Rect;
use windows::Win32::System::{
    Com::SAFEARRAY,
    Ole::{
        SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetDim, SafeArrayGetElemsize,
        SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayGetVartype, SafeArrayUnaccessData,
    },
    Variant::VT_R8,
};

const MAX_SAMPLES: usize = 65_536;

struct Array(*mut SAFEARRAY);
impl Drop for Array {
    fn drop(&mut self) {
        // SAFETY: This is the sole owning reference from GetBoundingRectangles.
        if !self.0.is_null() {
            unsafe {
                let _ = SafeArrayDestroy(self.0);
            }
        }
    }
}
struct Access<'a>(&'a Array);
impl Drop for Access<'_> {
    fn drop(&mut self) {
        // SAFETY: The array outlives the successful exclusive access.
        unsafe {
            let _ = SafeArrayUnaccessData(self.0.0);
        }
    }
}

#[derive(Default)]
pub(super) struct Bounds {
    lines: Vec<Rect>,
    union: Option<(i32, i32, i32, i32)>,
    seen: usize,
}
impl Bounds {
    pub fn capture(&mut self, range: &IUIAutomationTextRange) -> Result<(), Error> {
        // SAFETY: Only a verified UIA range in the isolated helper's MTA.
        let array = Array(unsafe { range.GetBoundingRectangles() }.map_err(super::classify)?);
        self.read(array)
    }

    fn read(&mut self, array: Array) -> Result<(), Error> {
        // SAFETY: Validate array dimension, scalar storage, count and alignment
        // before borrowing any element. The RAII guards unlock before destroy.
        unsafe {
            if array.0.is_null()
                || SafeArrayGetDim(array.0) != 1
                || SafeArrayGetElemsize(array.0) != size_of::<f64>() as u32
                || SafeArrayGetVartype(array.0).ok() != Some(VT_R8)
            {
                return Err(Error::Unavailable);
            }
            let low = SafeArrayGetLBound(array.0, 1).map_err(super::classify)?;
            let high = SafeArrayGetUBound(array.0, 1).map_err(super::classify)?;
            let n = usize::try_from(i64::from(high) - i64::from(low) + 1)
                .map_err(|_| Error::Unavailable)?;
            if n == 0 || !n.is_multiple_of(4) {
                return Err(Error::Unavailable);
            }
            if n / 4 > MAX_SAMPLES - self.seen {
                return Err(Error::TooLarge);
            }
            let mut values = std::ptr::null_mut();
            SafeArrayAccessData(array.0, &mut values).map_err(super::classify)?;
            let _access = Access(&array);
            let ptr = values.cast::<f64>();
            if ptr.is_null() || !ptr.is_aligned() {
                return Err(Error::Unavailable);
            }
            for &box_ in std::slice::from_raw_parts(ptr, n).as_chunks::<4>().0 {
                self.push(box_)?;
            }
        }
        Ok(())
    }
    fn push(&mut self, [x, y, w, h]: [f64; 4]) -> Result<(), Error> {
        let right = (x + w).ceil();
        let bottom = (y + h).ceil();
        if ![x, y, w, h, right, bottom].iter().all(|v| v.is_finite())
            || w <= 0.
            || h <= 0.
            || x < f64::from(i32::MIN)
            || y < f64::from(i32::MIN)
            || right > f64::from(i32::MAX)
            || bottom > f64::from(i32::MAX)
        {
            return Err(Error::Unavailable);
        }
        let (l, t, r, b) = (
            x.floor() as i32,
            y.floor() as i32,
            right as i32,
            bottom as i32,
        );
        let rect = make(l, t, r, b)?;
        self.union = Some(match self.union {
            Some((left, top, right, bottom)) => {
                (l.min(left), t.min(top), r.max(right), b.max(bottom))
            }
            None => (l, t, r, b),
        });
        self.seen += 1;
        if self.seen <= super::super::MAX_RECTS {
            self.lines.push(rect);
        }
        Ok(())
    }
    pub fn finish(self) -> Result<Vec<Rect>, Error> {
        if self.seen <= super::super::MAX_RECTS {
            return Ok(self.lines);
        }
        let (left, top, right, bottom) = self.union.ok_or(Error::Unavailable)?;
        Ok(vec![make(left, top, right, bottom)?])
    }
}
fn make(x: i32, y: i32, right: i32, bottom: i32) -> Result<Rect, Error> {
    let w = right
        .checked_sub(x)
        .filter(|v| *v > 0)
        .ok_or(Error::Unavailable)?;
    let h = bottom
        .checked_sub(y)
        .filter(|v| *v > 0)
        .ok_or(Error::Unavailable)?;
    Ok(Rect::new(x, y, w, h))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn physical_bounds_round_outwards_and_preserve_disjoint_ranges() {
        let mut set = Bounds::default();
        set.push([-10.2, 2.4, 5.1, 8.2]).unwrap();
        set.push([20., 40., 10., 10.]).unwrap();
        assert_eq!(
            set.finish().unwrap(),
            [Rect::new(-11, 2, 6, 9), Rect::new(20, 40, 10, 10)]
        );
        let mut set = Bounds::default();
        for n in 0..256 {
            set.push([f64::from(n), 0., 1., 1.]).unwrap();
        }
        assert_eq!(set.lines.len(), 256);
        set.push([-100., -20., 1., 1.]).unwrap();
        set.push([500., 100., 1., 1.]).unwrap();
        assert_eq!(set.finish().unwrap(), [Rect::new(-100, -20, 601, 121)]);
    }
    #[test]
    fn reject_nonfinite_empty_and_overflowing_boxes() {
        for v in [
            [0., 0., 0., 1.],
            [0., 0., 1., -1.],
            [1., f64::NAN, 2., 3.],
            [0., 0., f64::INFINITY, 1.],
            [i32::MAX as f64, 0., 1., 1.],
            [i32::MIN as f64, 0., i32::MAX as f64 + 1., 1.],
        ] {
            assert!(Bounds::default().push(v).is_err());
        }
    }
    #[test]
    fn private_safearray_validates_dimensions_without_a_provider() {
        use windows::Win32::System::{Ole::SafeArrayCreateVector, Variant::VT_I4};
        let mut out = Bounds::default();
        // SAFETY: Each test array is private, of a known element type, and
        // handed to read exactly once for destruction. No target UI is queried.
        unsafe {
            for (kind, count) in [(VT_I4, 4), (VT_R8, 0), (VT_R8, 3)] {
                let array = Array(SafeArrayCreateVector(kind, 3, count));
                assert!(out.read(array).is_err());
            }
            let array = Array(SafeArrayCreateVector(VT_R8, -3, 4));
            let mut ptr = std::ptr::null_mut();
            SafeArrayAccessData(array.0, &mut ptr).unwrap();
            std::ptr::copy_nonoverlapping([-5.1, 3., 8., 5.].as_ptr(), ptr.cast::<f64>(), 4);
            SafeArrayUnaccessData(array.0).unwrap();
            out.read(array).unwrap();
        }
        assert_eq!(out.finish().unwrap(), [Rect::new(-6, 3, 9, 5)]);
    }
}
