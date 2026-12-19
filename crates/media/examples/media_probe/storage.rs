//! Exercise late publication failures and sealed-file lifetime using only the
//! one synthetic scratch file generated inside this test invocation.
use lexift_media::{
    Artifact, Destination, Edit, Error, Export, ExportStage, Format, FrameCrop, Range, Result,
};
use std::{
    cell::{Cell, RefCell},
    fs::{self, File},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};

const EXISTING: &[u8] = b"prior synthetic output";

/// Keep a live encoder or sealed recording while the controlling process
/// checks its private file and terminates only this dedicated child.
pub fn hold<T>(owner: T, stage: &str) -> Result<()> {
    use std::io::{Read, Write};
    println!("holding {stage}");
    std::io::stdout().flush()?;
    let _ = std::io::stdin().read(&mut [0]);
    drop(owner);
    Err(Error::Cancelled)
}

pub fn hold_writer(root: &Path) -> Result<()> {
    use lexift_media::{AudioMode, FrameRate, Quality, Video, clock::Clock, codec::Writer};
    let video = Video {
        frame_rate: FrameRate::Fps30,
        quality: Quality::High,
    };
    let writer = Writer::new(root, 640, 360, AudioMode::Silent, video)?;
    let clock = Clock::new(30, std::time::Duration::ZERO).ok_or(Error::Encode)?;
    let mut image = vec![128; 640 * 360 * 3 / 2];
    // Produce a bounded changing test pattern. Confirm actual encoded
    // samples and a nonempty file before exercising process termination.
    for index in 0..300 {
        for (i, value) in image[..640 * 360].iter_mut().enumerate() {
            let (x, y) = (i % 640, i / 640);
            *value = 16 + ((x * y + (x ^ y) * (index as usize + 1)) % 220) as u8;
        }
        let (pts, duration) = clock.sample(index).ok_or(Error::Encode)?;
        writer.write(&image, pts, duration)?;
        if index % 10 == 9
            && writer.encoded_samples()? > 0
            && File::open(controlled_path(root)?)?.metadata()?.len() >= 4096
        {
            return hold(writer, "writing");
        }
    }
    Err(Error::new("no live output bytes"))
}

fn publish_after_lock(
    root: &Path,
    source: &Artifact,
    name: &str,
    edit: Edit,
    format: Format,
) -> Result<()> {
    let path = root.join(format!("{name}.{}", format.extension()));
    fs::write(&path, EXISTING)?;
    let job = || {
        let dest = Destination::new(path.clone(), format, true)?;
        Export::new(source.clone(), edit, dest)
    };
    let cancel = AtomicBool::new(false);
    let lock = RefCell::new(None);
    let published = Cell::new(false);
    let result = job()?.run(&cancel, |progress| {
        if progress.stage == ExportStage::Publishing {
            if progress.completed == 0 {
                // Allow the final identity read. Block only the replacement.
                *lock.borrow_mut() = File::options()
                    .read(true)
                    .share_mode(FILE_SHARE_READ.0)
                    .open(&path)
                    .ok();
            } else {
                published.set(true);
            }
        }
    });
    if lock.into_inner().is_none()
        || published.get()
        || !matches!(result, Err(Error::PermissionDenied | Error::Io(_)))
        || fs::read(&path)? != EXISTING
        || !clean(root)?
    {
        return Err(Error::new("late lock was not recovered"));
    }
    job()?.run(&cancel, |_| {})?;
    println!("passed late-lock {name}");
    Ok(())
}

fn clean(root: &Path) -> Result<bool> {
    for file in fs::read_dir(root)? {
        if file?
            .file_name()
            .to_string_lossy()
            .starts_with(".lexift-next-")
        {
            return Ok(false);
        }
    }
    Ok(true)
}

fn missing_directory(root: &Path, source: &Artifact) -> Result<()> {
    let parent = root.join("retry");
    let path = parent.join("late.mp4");
    let export = || {
        let destination = Destination::new(path.clone(), Format::Mp4, false)?;
        Export::new(source.clone(), source.edit(), destination)?
            .run(&AtomicBool::new(false), |_| {})
    };
    if !matches!(export(), Err(Error::Io(std::io::ErrorKind::NotFound))) || parent.exists() {
        return Err(Error::new("missing output directory admitted"));
    }
    fs::create_dir(&parent)?;
    export()?;
    if !clean(&parent)? {
        return Err(Error::new("retry temp leak"));
    }
    println!("passed missing-directory retry");
    Ok(())
}

fn controlled_path(dir: &Path) -> Result<PathBuf> {
    let mut entries = fs::read_dir(dir)?;
    let file = entries.next().ok_or(Error::Unavailable)??;
    let name = file.file_name();
    let name = name.to_str().ok_or(Error::PermissionDenied)?;
    if entries.next().is_some()
        || !file.file_type()?.is_file()
        || file.path().parent() != Some(dir)
        || !name.starts_with("lexift-next-")
        || !name.ends_with(".part.mp4")
    {
        return Err(Error::PermissionDenied);
    }
    Ok(file.path())
}

/// Before publishing, try to reopen only this test's unique staging file.
/// A successful write is a failure, even when a later check rejects the job.
fn check_staged_exclusion(dir: &Path, format: Format) -> Result<()> {
    let mut entries = fs::read_dir(dir)?;
    let file = entries.next().ok_or(Error::Unavailable)??;
    let name = file.file_name();
    let name = name.to_str().ok_or(Error::PermissionDenied)?;
    if entries.next().is_some()
        || !file.file_type()?.is_file()
        || file.path().parent() != Some(dir)
        || !name.starts_with(".lexift-next-")
        || !name.ends_with(&format!(".tmp.{}", format.extension()))
    {
        return Err(Error::PermissionDenied);
    }
    let path = file.path();
    match File::options()
        .write(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(&path)
    {
        Ok(staging) => {
            if staging.metadata()?.len() < 4096 {
                return Err(Error::new("unexpected staging size"));
            }
            staging.set_len(96)?;
            return Err(Error::new("staged file writable at publication"));
        }
        Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => {}
        Err(e) => return Err(e.into()),
    }
    if fs::rename(path, dir.join("moved")).is_ok() {
        return Err(Error::new("staged file renamed at publication"));
    }
    Ok(())
}

fn staging(root: &Path, source: &Artifact, name: &str, edit: Edit, format: Format) -> Result<()> {
    let dir = root.join(name);
    fs::create_dir(&dir)?;
    let path = dir.join(format!("asset.{}", format.extension()));
    let destination = Destination::new(path.clone(), format, false)?;
    let protected = Cell::new(None);
    let result =
        Export::new(source.clone(), edit, destination)?.run(&AtomicBool::new(false), |p| {
            if p.stage == ExportStage::Publishing && p.completed == 0 {
                protected.set(Some(check_staged_exclusion(&dir, format)));
            }
        });
    if result.is_ok() && fs::metadata(&path)?.len() == 96 {
        return Err(Error::new("damaged staging admitted"));
    }
    protected.get().ok_or(Error::new("missing publication"))??;
    result?;
    if fs::read_dir(dir)?.count() != 1 {
        return Err(Error::new("staged output retained"));
    }
    println!("passed protected-output {name}");
    Ok(())
}

fn changed_existing(root: &Path, source: &Artifact) -> Result<()> {
    use lexift_platform::export::FileIdentity;
    use std::io::Write;
    let dir = root.join("changed");
    fs::create_dir(&dir)?;
    let path = dir.join("asset.mp4");
    fs::write(&path, b"old-data")?;
    let identity = |file: &File| FileIdentity::read(file).map_err(|_| Error::PermissionDenied);
    let original = File::open(&path)?;
    let id = identity(&original)?;
    let modified = original.metadata()?.modified()?;
    drop(original);
    let export = || {
        Export::new(
            source.clone(),
            source.edit(),
            Destination::new(path.clone(), Format::Mp4, true)?,
        )
    };
    let pending = export()?;
    let cancel = AtomicBool::new(false);
    // Force distinct NTFS change ticks, even on a fast in-memory volume.
    std::thread::sleep(std::time::Duration::from_millis(40));
    let changed = Cell::new(None);
    let update = || -> Result<()> {
        let mut file = File::options().write(true).open(&path)?;
        if identity(&file)? != id {
            return Err(Error::Stale);
        }
        file.write_all(b"new-data")?;
        file.sync_all()?;
        file.set_modified(modified)?;
        drop(file);
        let observed = File::open(&path)?;
        if identity(&observed)? != id
            || observed.metadata()?.modified()? != modified
            || fs::read(&path)? != b"new-data"
        {
            return Err(Error::Stale);
        }
        Ok(())
    };
    let result = pending.run(&cancel, |progress| {
        if progress.stage == ExportStage::Publishing && progress.completed == 0 {
            changed.set(Some(update()));
        }
    });
    changed
        .get()
        .ok_or(Error::new("no publication callback"))??;
    if result != Err(Error::Stale) || fs::read(&path)? != b"new-data" || !clean(&dir)? {
        return Err(Error::new("changed target accepted"));
    }
    export()?.run(&cancel, |_| {})?;
    if !clean(&dir)? {
        return Err(Error::new("stale target retry leak"));
    }
    println!("passed changed-target same-file retry");
    Ok(())
}

pub fn run(root: &Path, source: Artifact, crop: FrameCrop) -> Result<()> {
    let edit = Edit {
        range: Range { start: 7, end: 55 },
        crop: Some(crop),
        ..source.edit()
    };
    publish_after_lock(root, &source, "copy", source.edit(), Format::Mp4)?;
    publish_after_lock(root, &source, "clip", edit, Format::Mp4)?;
    publish_after_lock(root, &source, "share", edit, Format::Gif)?;
    missing_directory(root, &source)?;
    staging(root, &source, "direct", source.edit(), Format::Mp4)?;
    staging(root, &source, "converted", edit, Format::Mp4)?;
    staging(root, &source, "animated", edit, Format::Gif)?;
    changed_existing(root, &source)?;

    let path = controlled_path(&root.join("scratch"))?;
    let last = source.clone();
    drop(source);
    let cancel = AtomicBool::new(false);
    if let Ok(file) = File::options().write(true).open(&path) {
        // This branch is a regression witness only. Never touch a file outside
        // the fresh scratch directory, nor a caller-supplied media filename.
        file.set_len(96)?;
        drop(file);
        let dest = Destination::new(root.join("invalid.mp4"), Format::Mp4, false)?;
        if Export::new(last.clone(), last.edit(), dest)?
            .run(&cancel, |_| {})
            .is_ok()
        {
            return Err(Error::new("damaged copy admitted"));
        }
        return Err(Error::new("sealed source still writable"));
    }
    if fs::rename(&path, root.join("unexpected.mp4")).is_ok()
        || last.frame(17, None, &cancel)?.index != 17
    {
        return Err(Error::new("sealed source moved"));
    }
    drop(last);
    if path.exists() || fs::read_dir(root.join("scratch"))?.next().is_some() || !clean(root)? {
        return Err(Error::new("private source retained"));
    }
    println!("passed immutable-source and retirement");
    println!("passed release");
    Ok(())
}
