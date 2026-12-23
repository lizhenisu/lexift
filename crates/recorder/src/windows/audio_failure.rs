//! Shared by the endpoint thread and the controlled recording fixtures.
//! Only categorized errors cross the apartment, never the OS error text.
use crate::{AudioFailure, AudioFault, AudioMode, Error};
use windows::{
    Win32::{
        Foundation::*,
        Media::{Audio::*, MediaFoundation::MF_E_INVALIDMEDIATYPE},
    },
    core::HRESULT,
};

pub(super) fn source(system: bool) -> AudioMode {
    if system {
        AudioMode::System
    } else {
        AudioMode::Microphone
    }
}

pub(super) fn failure(source: AudioMode, kind: AudioFault) -> Error {
    Error::AudioCapture(AudioFailure { source, kind })
}

pub(super) fn classify(code: HRESULT, initialized: bool) -> AudioFault {
    match code {
        E_ACCESSDENIED => AudioFault::PermissionDenied,
        AUDCLNT_E_DEVICE_INVALIDATED => AudioFault::DeviceDisconnected,
        AUDCLNT_E_RESOURCES_INVALIDATED => AudioFault::DeviceChanged,
        AUDCLNT_E_SERVICE_NOT_RUNNING => AudioFault::ServiceUnavailable,
        AUDCLNT_E_UNSUPPORTED_FORMAT | MF_E_INVALIDMEDIATYPE => AudioFault::UnsupportedFormat,
        AUDCLNT_E_BUFFER_TOO_LARGE => AudioFault::Backlog,
        _ if code == HRESULT::from_win32(ERROR_SERVICE_NOT_ACTIVE.0) => {
            AudioFault::ServiceUnavailable
        }
        _ if code == HRESULT::from_win32(ERROR_NOT_FOUND.0) => {
            if initialized {
                AudioFault::DeviceDisconnected
            } else {
                AudioFault::MissingEndpoint
            }
        }
        _ if !initialized => AudioFault::InitializationFailed,
        _ => AudioFault::Timing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_errors_are_localizable_without_attaching_os_messages() {
        for (code, ready, kind) in [
            (
                HRESULT::from_win32(ERROR_NOT_FOUND.0),
                false,
                AudioFault::MissingEndpoint,
            ),
            (
                HRESULT::from_win32(ERROR_NOT_FOUND.0),
                true,
                AudioFault::DeviceDisconnected,
            ),
            (E_ACCESSDENIED, false, AudioFault::PermissionDenied),
            (
                AUDCLNT_E_ENDPOINT_CREATE_FAILED,
                false,
                AudioFault::InitializationFailed,
            ),
            (
                AUDCLNT_E_DEVICE_INVALIDATED,
                true,
                AudioFault::DeviceDisconnected,
            ),
            (
                AUDCLNT_E_RESOURCES_INVALIDATED,
                true,
                AudioFault::DeviceChanged,
            ),
            (
                AUDCLNT_E_SERVICE_NOT_RUNNING,
                true,
                AudioFault::ServiceUnavailable,
            ),
            (
                HRESULT::from_win32(ERROR_SERVICE_NOT_ACTIVE.0),
                false,
                AudioFault::ServiceUnavailable,
            ),
            (
                AUDCLNT_E_UNSUPPORTED_FORMAT,
                false,
                AudioFault::UnsupportedFormat,
            ),
            (MF_E_INVALIDMEDIATYPE, false, AudioFault::UnsupportedFormat),
            (AUDCLNT_E_BUFFER_TOO_LARGE, true, AudioFault::Backlog),
            (E_FAIL, true, AudioFault::Timing),
        ] {
            assert_eq!(classify(code, ready), kind);
        }
    }
}
