//! Shared by the recording toolbar and the finalized artifact preview.
//! Only the logical source and a closed failure enum cross into the UI.
use gpui_kit::SharedString;
use lexift_media::{AudioFailure, AudioFault, AudioMode, Interruption};
use lexift_ui::Language;

pub fn audio_failure(failure: AudioFailure, language: Language) -> SharedString {
    let source = match failure.source {
        AudioMode::Silent => language.text("声音", "Audio"),
        AudioMode::Microphone => language.text("麦克风", "Microphone"),
        AudioMode::System => language.text("系统声音", "System audio"),
        AudioMode::Mixed => language.text("混合音频", "Mixed audio"),
    };
    let reason = match failure.kind {
        AudioFault::MissingEndpoint => language.text("未找到设备", "No device found"),
        AudioFault::InitializationFailed => language.text("无法启动设备", "Device failed to start"),
        AudioFault::PermissionDenied => language.text("没有访问权限", "Access denied"),
        AudioFault::DeviceChanged => language.text("默认设备已更改", "Default device changed"),
        AudioFault::DeviceDisconnected => language.text("设备已断开", "Device disconnected"),
        AudioFault::ServiceUnavailable => {
            language.text("音频服务不可用", "Audio service unavailable")
        }
        AudioFault::UnsupportedFormat => language.text("不支持此格式", "Unsupported format"),
        AudioFault::Backlog => language.text("音频缓冲区已满", "Audio buffer full"),
        AudioFault::NoSamples => language.text("未收到音频数据", "No audio received"),
        AudioFault::Unresponsive => language.text("设备无响应", "Device not responding"),
        AudioFault::Timing => language.text("音频同步失败", "Audio sync failed"),
    };
    format!("{source} · {reason}").into()
}

pub(crate) fn interruption(reason: Interruption, l: Language) -> SharedString {
    match reason {
        Interruption::Audio(failure) => audio_failure(failure, l),
        Interruption::LayoutChanged => l.text("显示布局已更改", "Display layout changed").into(),
        Interruption::CaptureClosed => l.text("录制来源已关闭", "Capture source closed").into(),
        Interruption::CaptureUnavailable => l
            .text("画面采集不可用", "Screen capture unavailable")
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn preview_and_toolbar_identify_the_same_logical_source_and_failure() {
        let mut messages = BTreeSet::new();
        for language in [Language::English, Language::SimplifiedChinese] {
            for source in [AudioMode::System, AudioMode::Microphone, AudioMode::Mixed] {
                for kind in [
                    AudioFault::MissingEndpoint,
                    AudioFault::InitializationFailed,
                    AudioFault::PermissionDenied,
                    AudioFault::DeviceChanged,
                    AudioFault::DeviceDisconnected,
                    AudioFault::ServiceUnavailable,
                    AudioFault::UnsupportedFormat,
                    AudioFault::Backlog,
                    AudioFault::NoSamples,
                    AudioFault::Unresponsive,
                    AudioFault::Timing,
                ] {
                    let cause = AudioFailure { source, kind };
                    let label = audio_failure(cause, language);
                    assert_eq!(label, interruption(Interruption::Audio(cause), language));
                    assert!(messages.insert(label.to_string()));
                }
            }
            for reason in [
                Interruption::CaptureClosed,
                Interruption::CaptureUnavailable,
                Interruption::LayoutChanged,
            ] {
                assert!(messages.insert(interruption(reason, language).to_string()));
            }
        }
        assert_eq!(messages.len(), 72);
    }
}
