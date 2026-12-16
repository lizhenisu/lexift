//! Bind each platform shortcut once. Settings, shell events and reset all
//! use the same feature registry and two-phase reservation contract.
use super::*;
use lexift_platform::{FeatureHotkeys, FeatureKey, PendingFeatureHotkey};
use lexift_settings::shortcuts::FeatureStatus;
use std::io;

struct External {
    native: FeatureHotkeys,
    _events: Task<()>,
    _shutdown: Subscription,
}

pub(super) struct Host {
    pub(super) physical: bool,
    keys: Option<External>,
    temporary: Option<External>,
    epoch: u64,
}

impl Host {
    pub(super) fn new(profile: &Profile) -> Self {
        #[cfg(feature = "native-tests")]
        let physical = profile.test_selection;
        #[cfg(not(feature = "native-tests"))]
        let physical = !profile.translations.is_isolated();
        Self {
            physical,
            keys: None,
            temporary: None,
            epoch: 0,
        }
    }
}

fn platform(feature: Feature) -> FeatureKey {
    match feature {
        Feature::Translation => FeatureKey::Translate,
        Feature::Ocr => FeatureKey::Ocr,
        Feature::Annotate => FeatureKey::Annotate,
        Feature::Capture => FeatureKey::Capture,
        Feature::CustomCapture => FeatureKey::CustomCapture,
        Feature::RecordPause => FeatureKey::RecordPause,
        Feature::RecordStop => FeatureKey::RecordStop,
    }
}

fn registration(failure: io::Error) -> ShortcutError {
    if failure.raw_os_error() == Some(1409) {
        ShortcutError::Conflict
    } else {
        ShortcutError::Registration
    }
}

impl Desktop {
    pub(super) async fn arm_recording_keys(
        &mut self,
        session: u64,
        cx: &mut AsyncApp,
    ) -> (Option<SharedString>, Option<SharedString>) {
        self.disarm_recording_keys(cx).await;
        if !self.features.physical {
            return (None, None);
        }
        let Ok(native) = cx.background_spawn(async { FeatureHotkeys::start() }).await else {
            return (None, None);
        };
        let receiver = native.events();
        let sender = self.dispatch.clone();
        let events = cx.spawn(async move |_| {
            while let Ok(event) = receiver.recv().await {
                let finish = match event.key {
                    FeatureKey::RecordPause => false,
                    FeatureKey::RecordStop => true,
                    _ => continue,
                };
                let action = recording::Input::Hotkey { session, finish };
                if sender.send(ActionRequest::Recording(action)).await.is_err() {
                    return;
                }
            }
        });
        let control = native.clone();
        let shutdown = cx.update(|cx| {
            cx.on_app_quit(move |_| {
                control.shutdown();
                std::future::ready(())
            })
        });
        let mut values = [None, None];
        let mut errors = [None, None];
        let features = [Feature::RecordPause, Feature::RecordStop];
        for (i, f) in features.into_iter().enumerate() {
            let key = self.profile.saved.feature_hotkey(f);
            let ok = match entry::shortcut(key) {
                Ok(combo) => native.bind(platform(f), combo).await,
                Err(error) => Err(error),
            };
            match ok {
                Ok(()) => values[i] = Some(key.to_string().into()),
                Err(error) => errors[i] = Some(registration(error)),
            }
        }
        self.features.temporary = Some(External {
            native,
            _events: events,
            _shutdown: shutdown,
        });
        for (f, e) in features.into_iter().zip(errors) {
            self.publish_feature(f, e, cx);
        }
        let [pause, stop] = values;
        (pause, stop)
    }
    pub(super) async fn disarm_recording_keys(&mut self, cx: &mut AsyncApp) {
        let Some(host) = self.features.temporary.take() else {
            return;
        };
        for feature in [Feature::RecordPause, Feature::RecordStop] {
            if host.native.active(platform(feature)).is_some() {
                let _ = host.native.unbind(platform(feature)).await;
            }
            self.publish_feature(feature, None, cx);
        }
        host.native.shutdown();
    }
    pub(super) async fn start_features(&mut self, cx: &mut AsyncApp) {
        cx.update(|cx| cx.set_global(FeatureStatus::default()));
        for feature in Feature::ALL {
            let key = self.profile.saved.feature_hotkey(feature);
            let error = self.bind_feature(feature, key, false, cx).await.err();
            self.publish_feature(feature, error, cx);
        }
    }

    async fn start_keys(&mut self, cx: &mut AsyncApp) -> Result<(), ShortcutError> {
        if self.features.keys.is_some() || !self.features.physical {
            return Ok(());
        }
        let native = cx
            .background_spawn(async { FeatureHotkeys::start() })
            .await
            .map_err(|_| ShortcutError::Unavailable)?;
        let receiver = native.events();
        let control = native.clone();
        let id = self.features.epoch.wrapping_add(1);
        self.features.epoch = id;
        let send = self.dispatch.clone();
        let events = cx.spawn(async move |_| {
            while let Ok(event) = receiver.recv().await {
                if send.send(ActionRequest::FeatureKey(event)).await.is_err() {
                    return;
                }
            }
            let _ = send.send(ActionRequest::KeysLost(id)).await;
        });
        let shutdown = cx.update(|cx| {
            cx.on_app_quit(move |_| {
                control.shutdown();
                std::future::ready(())
            })
        });
        self.features.keys = Some(External {
            native,
            _events: events,
            _shutdown: shutdown,
        });
        Ok(())
    }

    pub(super) fn feature_outage(&mut self, id: u64, cx: &mut AsyncApp) {
        if self.features.epoch != id {
            return;
        }
        self.features.keys = None;
        for feature in Feature::ALL {
            if !feature.temporary() {
                self.publish_feature(feature, Some(ShortcutError::Unavailable), cx);
            }
        }
    }

    pub(super) fn publish_feature(
        &self,
        feature: Feature,
        error: Option<ShortcutError>,
        cx: &mut AsyncApp,
    ) {
        let key = self.profile.saved.feature_hotkey(feature);
        let active = if feature.temporary() {
            self.features
                .temporary
                .as_ref()
                .and_then(|h| h.native.active(platform(feature)))
                .filter(|actual| Some(*actual) == entry::shortcut(key).ok())
                .map(|_| key)
        } else if self.features.physical {
            self.features
                .keys
                .as_ref()
                .and_then(|host| host.native.active(platform(feature)))
                .filter(|actual| Some(*actual) == entry::shortcut(key).ok())
                .map(|_| key)
        } else {
            Some(key)
        };
        cx.update(|cx| {
            cx.global_mut::<FeatureStatus>()
                .set(feature, ShortcutStatus::new(key, active, error, None))
        });
    }

    pub(super) async fn feature_shortcut(
        &mut self,
        feature: Feature,
        event: ShortcutEvent,
        cx: &mut AsyncApp,
    ) {
        cx.update(|cx| {
            let status = cx.global_mut::<FeatureStatus>();
            status.set(feature, status.get(feature).with_busy(true));
        });
        let result = match event {
            ShortcutEvent::Apply(key) => self.bind_feature(feature, key, true, cx).await,
            ShortcutEvent::Retry => {
                self.bind_feature(
                    feature,
                    self.profile.saved.feature_hotkey(feature),
                    false,
                    cx,
                )
                .await
            }
            ShortcutEvent::Quit => Ok(()),
        };
        self.publish_feature(feature, result.err(), cx);
    }

    pub(super) async fn reserve_feature(
        &mut self,
        feature: Feature,
        key: Hotkey,
        cx: &mut AsyncApp,
    ) -> Result<Option<PendingFeatureHotkey>, ShortcutError> {
        if feature.temporary() {
            if self.features.temporary.is_some() {
                return Err(ShortcutError::Unavailable);
            }
            return Ok(None);
        }
        self.start_keys(cx).await?;
        let Some(host) = &self.features.keys else {
            return Ok(None);
        };
        let shortcut = entry::shortcut(key).map_err(registration)?;
        host.native
            .begin_rebind(platform(feature), Some(shortcut))
            .await
            .map(Some)
            .map_err(registration)
    }

    async fn bind_feature(
        &mut self,
        feature: Feature,
        key: Hotkey,
        persist: bool,
        cx: &mut AsyncApp,
    ) -> Result<(), ShortcutError> {
        let saved = self.profile.saved;
        if key == saved.hotkey()
            || (feature.fixed() && (persist || key != feature.hotkey()))
            || (!feature.fixed() && key == Hotkey::custom_capture())
            || (persist
                && Feature::ALL
                    .into_iter()
                    .any(|other| other != feature && saved.feature_hotkey(other) == key))
        {
            return Err(ShortcutError::Conflict);
        }
        let pending = self.reserve_feature(feature, key, cx).await?;
        if persist
            && self
                .profile
                .apply(Change::FeatureHotkey(feature, key), cx)
                .await
                .is_err()
        {
            if let Some(pending) = pending {
                let _ = pending.rollback().await;
            }
            return Err(ShortcutError::Storage);
        }
        if let Some(pending) = pending
            && pending.commit().await.is_err()
        {
            if persist {
                let _ = self
                    .profile
                    .apply(
                        Change::FeatureHotkey(feature, saved.feature_hotkey(feature)),
                        cx,
                    )
                    .await;
            }
            return Err(ShortcutError::Unavailable);
        }
        Ok(())
    }
}
