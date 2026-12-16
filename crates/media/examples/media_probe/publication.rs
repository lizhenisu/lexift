//! Real file locks and same-size replacement races on generated fixtures.
use lexift_media::{Artifact, Destination, Edit, Error, Export, ExportStage, Format, Result};
use std::{
    cell::Cell,
    fs::{self, File},
    io::Write,
    os::windows::fs::OpenOptionsExt,
    path::Path,
    sync::atomic::AtomicBool,
};

pub fn inspect(root: &Path, source: &Artifact, crop: Edit) -> Result<()> {
    let root = root
        .parent()
        .ok_or(Error::PermissionDenied)?
        .join("publication");
    fs::create_dir(&root)?;
    let destination = root.join(format!("{} 中文 和 空格.Mp4", "录制片段".repeat(18)));
    let alternate = root.join("录制-GIF-导出.GiF");
    let previous = root.join("prior-target");
    let cancel = AtomicBool::new(false);
    for (name, format) in [
        ("wrong.mp4", Format::Gif),
        ("wrong.gif", Format::Mp4),
        ("hidden.mp4.txt", Format::Mp4),
        ("missing", Format::Gif),
        ("target:stream.mp4", Format::Mp4),
    ] {
        if Destination::new(root.join(name), format, false).is_ok() {
            return Err(Error::new("accepted wrong extension"));
        }
    }
    if Destination::new("relative.mp4".into(), Format::Mp4, false).is_ok() {
        return Err(Error::new("accepted relative path"));
    }

    let fresh_export = || -> Result<Export> {
        Export::new(
            source.clone(),
            source.edit(),
            Destination::new(destination.clone(), Format::Mp4, true)?,
        )
    };
    fs::write(&destination, b"AAAA")?;
    let denied = fresh_export()?;
    let lock = File::options()
        .read(true)
        .share_mode(0)
        .open(&destination)?;
    let blocked = denied.run(&cancel, |_| {});
    drop(lock);
    if blocked.is_ok() || fs::read(&destination)? != b"AAAA" {
        return Err(Error::new("locked target changed"));
    }

    // Preserve the previous file's size and mtime. Only its file identity
    // can tell this replacement from a previously approved destination.
    let modified = fs::metadata(&destination)?.modified()?;
    let injected = Cell::new(false);
    let change_owner = || -> std::io::Result<()> {
        fs::rename(&destination, &previous)?;
        let mut file = File::create_new(&destination)?;
        file.write_all(b"BBBB")?;
        file.set_modified(modified)?;
        Ok(())
    };
    let result = fresh_export()?.run(&cancel, |p| {
        if p.stage == ExportStage::Publishing && p.completed == 0 {
            injected.set(change_owner().is_ok());
        }
    });
    if !injected.get()
        || result != Err(Error::Stale)
        || fs::read(&previous)? != b"AAAA"
        || fs::read(&destination)? != b"BBBB"
        || fs::metadata(&destination)?.modified()? != modified
    {
        return Err(Error::new("replacement identity not respected"));
    }
    if !matches!(
        Destination::new(destination.clone(), Format::Mp4, false),
        Err(Error::Exists)
    ) {
        return Err(Error::new("unexpected overwrite"));
    }
    // A separate explicit confirmation names the new file identity.
    fresh_export()?.run(&cancel, |_| {})?;
    Export::new(
        source.clone(),
        crop,
        Destination::new(alternate, Format::Gif, false)?,
    )?
    .run(&cancel, |_| {})?;
    if fs::read_dir(&root)?.count() != 3 || fs::read(&previous)? != b"AAAA" {
        return Err(Error::new("publication cleanup"));
    }
    println!("passed publication extension=6 locked=1 identity=1 retry=1");
    Ok(())
}
