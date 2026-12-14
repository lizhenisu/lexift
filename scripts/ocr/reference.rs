//! Validation-only adapter for the unchanged, hash-checked legacy CPU engine.
//! No legacy application, UI, system storage, or production service is loaded.
extern crate self as lexift_core;

mod inference;
mod metrics;
mod model_policy;
mod recognition;
mod tiles;

#[derive(Debug)]
pub struct Error;
impl Error {
    pub fn new(_: String) -> Self {
        Self
    }
}
pub type Result<T> = std::result::Result<T, Error>;
pub mod domain {
    pub mod ocr {
        pub enum OcrRecognitionStrategy {
            Automatic,
            AutomaticKorean,
            Language(String),
        }
    }
}
pub mod ports {
    pub mod screen_capture {
        pub struct Bounds {
            pub left: i32,
            pub top: i32,
            pub right: i32,
            pub bottom: i32,
        }
        pub struct CapturedRegion {
            pub bounds: Bounds,
            pub pixels: Vec<u8>,
        }
    }
}

fn main() {
    use domain::ocr::OcrRecognitionStrategy::{Automatic, AutomaticKorean};
    use ports::screen_capture::{Bounds, CapturedRegion};
    use std::{fs, path::Path, sync::atomic::AtomicBool};
    std::panic::set_hook(Box::new(|_| eprintln!("legacy comparator failed")));
    let work = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let root = work.join("models/v1");
    let fixtures = work.join("corpus");
    let mut engine = None;
    let mut run = |img: &image::RgbaImage, dual: bool, reload: bool| {
        if reload {
            engine.take();
        }
        let reader = engine.get_or_insert_with(|| inference::Engine::new(&root).unwrap());
        if !dual {
            reader.release_korean();
        }
        let frame = CapturedRegion {
            bounds: Bounds {
                left: 0,
                top: 0,
                right: img.width() as i32,
                bottom: img.height() as i32,
            },
            pixels: img.to_vec(),
        };
        reader
            .recognize(
                frame,
                if dual { &AutomaticKorean } else { &Automatic },
                &AtomicBool::new(false),
            )
            .unwrap()
    };
    let report = metrics::measure(&fixtures, |img| run(img, true, false));
    fs::write(
        work.join("reference.json"),
        serde_json::to_vec(&report).unwrap(),
    )
    .unwrap();
    let times = metrics::benchmark(&fixtures, |img, reload| run(img, false, reload));
    fs::write(
        work.join("reference-times.json"),
        serde_json::to_vec(&times).unwrap(),
    )
    .unwrap();
}
