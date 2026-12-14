use super::{Checked, require, wait};
use lexift_platform::{
    FeatureHotkeys,
    FeatureKey::{Ocr, Pin, Translate},
    Shortcut,
};
use windows_sys::Win32::Foundation::ERROR_HOTKEY_ALREADY_REGISTERED;

/// The OS arbitrates the registrations on two separate thread queues. Never
/// emit or sample keyboard events. Application dispatch has a separate test.
pub fn run() -> Checked<()> {
    let first = FeatureHotkeys::start().map_err(|_| "primary-thread")?;
    let second = FeatureHotkeys::start().map_err(|_| "competing-thread")?;
    let get = |key| Shortcut::new(true, true, true, false, key).map_err(|_| "shortcut");
    let (a, b, c) = (get("F21")?, get("F22")?, get("F23")?);
    wait(first.bind(Translate, a))?.map_err(|_| "bind-first")?;
    wait(first.bind(Ocr, b))?.map_err(|_| "bind-second")?;
    wait(second.bind(Pin, c))?.map_err(|_| "bind-third")?;
    let conflict = wait(first.bind(Translate, c))?
        .err()
        .and_then(|e| e.raw_os_error());
    require(
        conflict == Some(ERROR_HOTKEY_ALREADY_REGISTERED as i32),
        "os-conflict",
    )?;
    require(
        first.active(Translate) == Some(a) && first.active(Ocr) == Some(b),
        "preserve-on-conflict",
    )?;
    wait(second.unbind(Pin))?.map_err(|_| "unbind")?;
    let draft = wait(first.begin_rebind(Translate, Some(c)))?.map_err(|_| "stage")?;
    for chord in [a, b, c] {
        require(
            wait(second.bind(Pin, chord))?.is_err_and(|e| e.raw_os_error() == Some(1409)),
            "active-reservation",
        )?;
    }
    wait(draft.rollback())?.map_err(|_| "rollback")?;
    require(first.active(Translate) == Some(a), "preserve-on-rollback")?;
    wait(second.bind(Pin, c))?.map_err(|_| "release-draft")?;
    wait(second.unbind(Pin))?.map_err(|_| "unbind-draft")?;
    wait(first.bind(Translate, c))?.map_err(|_| "commit")?;
    wait(second.bind(Pin, a))?.map_err(|_| "release-old")?;
    first.shutdown();
    require(
        first.events().is_closed() && first.active(Translate).is_none(),
        "shutdown",
    )?;
    wait(second.bind(Ocr, b))?.map_err(|_| "release-ocr")?;
    wait(second.bind(Translate, c))?.map_err(|_| "release-translation")?;
    second.shutdown();
    println!("passed registrations conflict rollback commit release");
    Ok(())
}
