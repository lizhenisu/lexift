use ico::{IconDir, IconDirEntry, IconImage, ResourceType};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg,
};
use std::{env, fs::File, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=../../assets/lexift-next.svg");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    let source = include_bytes!("../../assets/lexift-next.svg");
    let tree = usvg::Tree::from_data(source, &usvg::Options::default())?;
    let path = out.join("lexift-next.ico");
    let mut images = IconDir::new(ResourceType::Icon);
    for size in [16, 20, 24, 32, 40, 48, 64, 128, 256] {
        let mut raster = Pixmap::new(size, size).expect("icon canvas");
        let scale = size as f32 / tree.size().width();
        resvg::render(
            &tree,
            Transform::from_scale(scale, scale),
            &mut raster.as_mut(),
        );
        let image = IconImage::from_rgba_data(size, size, raster.take_demultiplied());
        images.add_entry(IconDirEntry::encode(&image)?);
    }
    images.write(File::create(&path)?)?;
    if env::var("CARGO_CFG_TARGET_OS")? == "windows" {
        let version = env!("CARGO_PKG_VERSION");
        winresource::WindowsResource::new()
            .set_icon(path.to_str().ok_or("invalid build directory")?)
            .set("ProductName", "Lexift Next")
            .set("FileDescription", "Lexift Next")
            .set("InternalName", "LexiftNext")
            .set("OriginalFilename", "lexift-next.exe")
            .set("ProductVersion", version)
            .set("FileVersion", version)
            .compile()?;
    }
    Ok(())
}
