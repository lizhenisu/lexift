//! Isolated native-tests measurement sink. The view sends one bounded set
//! of timing events after retirement. File work stays off the UI thread.
use super::*;
use lexift_picture_ui::timing::{Probe, Report};
use save::destination::Scope;

fn record(scope: Scope, report: Report) -> std::io::Result<()> {
    use std::io::{ErrorKind, Write};
    let root = scope.root.as_ref().ok_or(ErrorKind::InvalidInput)?;
    let target = root.join("picture-times.tsv");
    let stage = root.join("picture-times.part");
    scope.verify(&target).map_err(|_| ErrorKind::InvalidInput)?;
    let output = std::fs::File::create_new(&stage)?;
    let mut writer = std::io::BufWriter::new(output);
    for item in report.events {
        writeln!(writer, "{}\t{}\t{}", item.epoch, item.event, item.micros)?;
    }
    if report.truncated {
        writeln!(writer, "0\toverflow\t0")?;
    }
    writer.flush()?;
    drop(writer);
    std::fs::rename(stage, target)
}

pub(super) async fn meter(profile: &Profile, cx: &mut AsyncApp) -> Probe {
    let scope = Scope::new(profile);
    let marker = scope.clone();
    let active = cx
        .background_spawn(async move { marker.marker("picture-timing").ok() })
        .await;
    let pause = match active.as_deref() {
        Some("enabled") => false,
        Some("cancel") => true,
        _ => return Probe::default(),
    };
    let (tx, rx) = async_channel::bounded(1);
    // Only the opt-in profile creates this one receiver. It ends whether
    // the view retires normally or fails before a renderer is constructed.
    cx.spawn(async move |cx| {
        if let Ok(report) = rx.recv().await {
            let _ = cx
                .background_spawn(async move { record(scope, report) })
                .await;
        }
    })
    .detach();
    Probe::new(pause, move |report| {
        let _ = tx.try_send(report);
    })
}
