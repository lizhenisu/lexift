use super::{ExportAudio, Language, audio, export_audio};

#[test]
fn compact_export_audio_labels_distinguish_track_removal_from_missing_input() {
    use ExportAudio::{HalfVolume, Original, RemoveTrack};
    for (locale, prefix, values) in [
        (
            Language::SimplifiedChinese,
            "成品声音",
            [
                ("原声", "原声", "原声"),
                ("50%", "50% 音量", "50% 音量"),
                ("已移除", "已移除音轨", "移除音轨"),
                ("无音轨", "没有音轨", "没有音轨"),
            ],
        ),
        (
            Language::English,
            "Export audio",
            [
                ("Original", "Original", "Original"),
                ("50%", "50% volume", "50% volume"),
                ("Removed", "Audio removed", "Remove audio"),
                ("No track", "No audio track", "No audio track"),
            ],
        ),
    ] {
        for (mode, (short, full, option)) in
            [Some(Original), Some(HalfVolume), Some(RemoveTrack), None]
                .into_iter()
                .zip(values)
        {
            let accessible = format!("{prefix}  {option}");
            assert_eq!(
                export_audio(mode, locale, false),
                (short, accessible.clone())
            );
            assert_eq!(export_audio(mode, locale, true), (full, accessible));
            if let Some(value) = mode {
                assert_eq!(audio(value, locale), option);
            }
        }
    }
}
