use super::*;
#[cfg(feature = "native-tests")]
use lexift_ocr::Pack;

pub(super) fn status(profile: &Profile, active: bool) -> OcrStatus {
    let saved = profile.saved;
    let state = OcrStatus::new(
        profile.ocr.clone(),
        saved.ocr_enabled(),
        saved.ocr_language(),
        saved.ocr_korean_auto(),
    )
    .with_capture_busy(active);
    #[cfg(feature = "native-tests")]
    if profile.translations.is_isolated() {
        return match &profile.ocr_archives {
            None => state.offline(),
            Some(path) => state.with_archives(
                path.join(Pack::Base.filename()),
                path.join(Pack::Korean.filename()),
            ),
        };
    }
    state
}

impl Desktop {
    pub(in crate::desktop) fn publish_ocr(
        &self,
        busy: Option<OcrChange>,
        failure: Option<OcrChange>,
        cx: &mut AsyncApp,
    ) {
        cx.update(|cx| {
            cx.set_global(
                status(&self.profile, self.ocr_busy())
                    .with_busy(busy)
                    .with_error(failure),
            )
        });
        self.refresh_picture_ocr(cx);
    }
    pub(in crate::desktop) fn ocr_strategy(&self) -> lexift_ocr::Result<Strategy> {
        let settings = self.profile.saved;
        let lang = match settings.language() {
            lexift_storage::Language::English => "en-US",
            lexift_storage::Language::SimplifiedChinese => "zh-CN",
        };
        Strategy::from_settings(settings.ocr_language(), lang, settings.ocr_korean_auto())
    }

    pub(super) async fn ocr_settings(
        &mut self,
        owner: AnyWindowHandle,
        event: OcrEvent,
        cx: &mut AsyncApp,
    ) {
        if self.settings.map(Into::into) != Some(owner) {
            return;
        }
        match event {
            OcrEvent::ResourceBusy(value) => self.ocr.resources_busy = value,
            OcrEvent::Resources(resources) => {
                if let Some(resources) = resources
                    && !resources.korean.ready()
                {
                    let engine = self.profile.ocr.clone();
                    cx.background_spawn(async move { engine.release_korean() })
                        .await;
                }
            }
            OcrEvent::Change(edit) => {
                let change = match edit {
                    OcrChange::Enabled(value) => Change::OcrEnabled(value),
                    OcrChange::Language(code) => Change::OcrLanguage(code),
                    OcrChange::KoreanAuto(value) => Change::OcrKoreanAuto(value),
                };
                self.publish_ocr(Some(edit), None, cx);
                let failure = self.profile.apply(change, cx).await.err().map(|_| edit);
                self.publish_ocr(None, failure, cx);
                if failure.is_none() {
                    let engine = self.profile.ocr.clone();
                    if !self.profile.saved.ocr_enabled() {
                        cx.background_spawn(async move { engine.release() }).await;
                    } else if self
                        .ocr_strategy()
                        .is_ok_and(|choice| !choice.requires_korean())
                    {
                        cx.background_spawn(async move { engine.release_korean() })
                            .await;
                    }
                }
            }
        }
    }
}
