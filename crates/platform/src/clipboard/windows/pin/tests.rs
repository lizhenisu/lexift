use super::*;
use crate::clipboard::image::tests::{PIXELS, PNG, transparent_v5};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use windows_sys::Win32::Graphics::Gdi::{CreateDIBSection, DeleteObject, HBITMAP};

const PNG_ID: u32 = 0xc00a;
const V5: u32 = CF_DIBV5 as u32;
const DIB: u32 = CF_DIB as u32;
const BITMAP_ID: u32 = CF_BITMAP as u32;

struct Bitmap(HBITMAP);
impl Bitmap {
    fn sample() -> Self {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 3,
                biHeight: -2,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut address = null_mut();
        // SAFETY: Private, unselected 3*2*4-byte top-down 32-bit DIB.
        // No desktop or system clipboard APIs are called by the fixture.
        unsafe {
            let h = CreateDIBSection(
                null_mut(),
                &info,
                DIB_RGB_COLORS,
                &mut address,
                null_mut(),
                0,
            );
            assert!(!h.is_null() && !address.is_null());
            for (i, src) in PIXELS.as_chunks::<4>().0.iter().enumerate() {
                address
                    .cast::<[u8; 4]>()
                    .add(i)
                    .write([src[2], src[1], src[0], 0]);
            }
            Self(h)
        }
    }
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: This object owns only the original private test bitmap.
        unsafe {
            assert_ne!(DeleteObject(self.0), 0);
        }
    }
}

#[derive(Default)]
struct Fixture {
    data: Vec<(u32, Kind, Vec<u8>)>,
    bitmap: Option<Bitmap>,
    changes_on: Option<u32>,
    change_after_decode: bool,
    swap_on_retry: bool,
    exclude_on_retry: bool,
    changed: Cell<bool>,
    held: Cell<bool>,
    attempts: Cell<usize>,
    reads: RefCell<Vec<u32>>,
}
struct Guard(Rc<Fixture>);
impl Drop for Guard {
    fn drop(&mut self) {
        assert!(self.0.held.replace(false));
    }
}
impl Access for Guard {
    fn stamp(&self) -> Option<u32> {
        Some(if self.0.changed.get() { 8 } else { 7 })
    }
    fn source(&self) -> Option<u32> {
        Some(if self.0.swap_on_retry && self.0.attempts.get() > 1 {
            2
        } else {
            1
        })
    }
    fn formats(&self) -> Result<Vec<(u32, Kind)>, Error> {
        let mut list = self
            .0
            .data
            .iter()
            .map(|(id, k, _)| (*id, *k))
            .collect::<Vec<_>>();
        if self.0.exclude_on_retry && self.0.attempts.get() > 1 {
            list.push((100, Kind::Excluded));
        }
        Ok(list)
    }
    fn bytes(&self, id: u32, max: usize) -> Result<Vec<u8>, Error> {
        self.0.reads.borrow_mut().push(id);
        if self.0.changes_on == Some(id) {
            self.0.changed.set(true);
        }
        let item = self
            .0
            .data
            .iter()
            .find(|(i, _, _)| *i == id)
            .ok_or(Error::Invalid)?;
        if item.2.len() > max {
            return Err(Error::TooLarge);
        }
        Ok(item.2.clone())
    }
    fn prepare(&self, id: u32, kind: Kind, max: usize) -> Result<Prepared, Error> {
        self.0.reads.borrow_mut().push(id);
        assert!(id == BITMAP_ID && kind == Kind::Bitmap);
        Prepared::capture(id, kind, self.0.bitmap.as_ref().unwrap().0, max)
    }
}
fn run(f: &Rc<Fixture>) -> Result<Option<PinImage>, Error> {
    import(
        7,
        || {
            assert!(!f.held.replace(true));
            f.attempts.set(f.attempts.get() + 1);
            Ok(Guard(f.clone()))
        },
        || {
            assert!(!f.held.get());
            Some(if f.changed.get() || f.change_after_decode {
                8
            } else {
                7
            })
        },
    )
}
fn media() -> Fixture {
    Fixture {
        data: vec![
            (BITMAP_ID, Kind::Bitmap, vec![]),
            (DIB, Kind::Dib, transparent_v5()),
            (V5, Kind::Dib, transparent_v5()),
            (PNG_ID, Kind::Png, PNG.to_vec()),
        ],
        ..Default::default()
    }
}

#[test]
fn select_png_then_v5_then_dib_under_one_version() {
    for index in 0..=2 {
        let mut f = media();
        if index > 0 {
            f.data[3].2[50] ^= 1;
        }
        if index > 1 {
            f.data[2].2.truncate(20);
        }
        let f = Rc::new(f);
        let image = run(&f).unwrap().unwrap();
        assert_eq!((image.width, image.height), (3, 2));
        assert_eq!(image.rgba, PIXELS);
        assert_eq!(&*f.reads.borrow(), &[PNG_ID, V5, DIB][..=index]);
        assert!(!f.held.get());
    }
}
#[test]
fn bitmap_fallback_is_opaque_and_original_gdi_object_remains_reusable() {
    let mut f = media();
    for (_, _, data) in &mut f.data {
        data.clear();
    }
    f.bitmap = Some(Bitmap::sample());
    let f = Rc::new(f);
    let mut opaque = PIXELS.to_vec();
    for p in opaque.as_chunks_mut::<4>().0 {
        p[3] = 255;
    }
    for _ in 0..2 {
        let image = run(&f).unwrap().unwrap();
        assert_eq!(image.rgba, opaque);
    }
    assert_eq!(&*f.reads.borrow(), &[PNG_ID, V5, DIB, BITMAP_ID].repeat(2));
}

#[test]
fn no_text_read_and_sensitive_content_stops_before_pixels() {
    let f = Rc::new(Fixture {
        data: vec![(13, Kind::Text, vec![0; 2])],
        ..Default::default()
    });
    assert!(run(&f).unwrap().is_none());
    assert!(f.reads.borrow().is_empty());
    let mut f = media();
    f.data.push((100, Kind::Excluded, vec![]));
    let f = Rc::new(f);
    assert_eq!(run(&f).err(), Some(Error::Sensitive));
    assert!(f.reads.borrow().is_empty());
}
#[test]
fn never_mix_versions_or_continue_after_authority_changes() {
    for phase in 0..4 {
        let mut f = media();
        f.data[3].2[50] ^= 1;
        match phase {
            0 => f.changes_on = Some(PNG_ID),
            1 => f.change_after_decode = true,
            2 => f.swap_on_retry = true,
            _ => f.exclude_on_retry = true,
        }
        let f = Rc::new(f);
        assert_eq!(
            run(&f).err(),
            Some(if phase == 3 {
                Error::Sensitive
            } else {
                Error::Changed
            })
        );
        assert_eq!(&*f.reads.borrow(), &[PNG_ID]);
        assert!(!f.held.get());
    }
}

#[cfg(feature = "native-tests")]
#[test]
fn native_test_application_does_not_open_the_real_clipboard_for_pins() {
    assert_eq!(
        crate::clipboard::image_for_pin(7).err(),
        Some(Error::Unavailable)
    );
}

#[test]
fn oversized_inventory_and_denied_permission_skip_image_materialization() {
    let mut denied = media();
    denied
        .data
        .push((91, Kind::Permission, 0u32.to_le_bytes().to_vec()));
    let denied = Rc::new(denied);
    assert_eq!(run(&denied).err(), Some(Error::Sensitive));
    assert_eq!(&*denied.reads.borrow(), &[91]);
    let mut many = media();
    many.data
        .extend((110..175).map(|id| (id, Kind::Unknown, Vec::new())));
    let many = Rc::new(many);
    assert_eq!(run(&many).err(), Some(Error::TooLarge));
    assert!(many.reads.borrow().is_empty());
}
