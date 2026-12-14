//! Opt-in tests. Only an attested, non-interactive child touches its clipboard.
mod cases;
mod station;

#[test]
#[ignore = "requires a dedicated test process and a new non-interactive station"]
fn isolated_station_preflight() -> std::io::Result<()> {
    station::broker("clipboard::windows::native::attachment_check")
}

#[test]
#[ignore = "private station child only"]
fn attachment_check() -> std::io::Result<()> {
    let verified = station::Verified::child()?;
    verified.record("verified-attachment")
}

#[test]
#[ignore = "requires the verified child of a fresh, private non-interactive station"]
fn isolated_station_clipboard() -> std::io::Result<()> {
    station::broker("clipboard::windows::native::exercise_child")
}

#[test]
#[ignore = "private station child only"]
fn exercise_child() -> Result<(), Box<dyn std::error::Error>> {
    let session = station::Verified::child()?;
    super::live::allow_private_station();
    session.record("verified-attachment")?;
    cases::exercise(&session)?;
    session.record("native-cases-complete")?;
    Ok(())
}

#[test]
#[ignore = "private station child only"]
fn competing_child() -> Result<(), Box<dyn std::error::Error>> {
    let session = station::Verified::child()?;
    super::live::allow_private_station();
    cases::competing_copy(&session)?;
    session.record("competing-process-copied")?;
    Ok(())
}
