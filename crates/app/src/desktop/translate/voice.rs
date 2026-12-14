use super::*;
use lexift_platform::{Speech, SpeechError, SpeechSide, SpeechState};

#[derive(Default)]
pub(super) struct Voice {
    engine: Option<Speech>,
    current: Option<Playing>,
    reader: Option<Task<()>>,
}

struct Playing {
    session: u64,
    request: u64,
    view: WeakEntity<Translator>,
}

impl Voice {
    pub(super) fn retire(&mut self, cx: &mut Context<Self>) {
        self.reader = None;
        self.current = None;
        if let Some(engine) = self.engine.take() {
            cx.background_spawn(async move { engine.shutdown() })
                .detach();
        }
    }

    fn reset(&mut self, failure: Option<SpeechError>, cx: &mut App) {
        if let Some(active) = self.current.take() {
            let _ = active.view.update(cx, |view, cx| {
                view.set_speaking(None, cx);
                match failure {
                    Some(SpeechError::NoVoice) => view.report(Notice::NoVoice, cx),
                    Some(_) => view.report(Notice::SpeechFailed, cx),
                    None => {}
                }
            });
        }
    }

    fn init(&mut self, cx: &mut Context<Self>) -> io::Result<()> {
        if self.engine.is_some() {
            return Ok(());
        }
        let engine = Speech::start()?;
        let events = engine.events();
        self.engine = Some(engine);
        self.reader = Some(cx.spawn(async move |owner, cx| {
            while let Ok(event) = events.recv().await {
                let _ = owner.update(cx, |this, cx| {
                    if this.current.as_ref().is_none_or(|playing| {
                        playing.session != event.session || playing.request != event.request
                    }) {
                        return;
                    }
                    match event.state {
                        SpeechState::Speaking => {}
                        SpeechState::Stopped => this.reset(None, cx),
                        SpeechState::Failed(err) => this.reset(Some(err), cx),
                    }
                });
            }
        }));
        Ok(())
    }

    pub(super) fn speak(
        &mut self,
        session: u64,
        view: &Entity<Translator>,
        side: Side,
        cx: &mut Context<Self>,
    ) -> Option<Speech> {
        let state = view.read(cx);
        if state.speaking() == Some(side) {
            if let Some(engine) = &self.engine {
                engine.stop(session)
            }
            self.reset(None, cx);
            return None;
        }
        let text = state.content(side, cx)?;
        let Some(language) = state.speech_language(side) else {
            view.update(cx, |view, cx| view.report(Notice::NoVoice, cx));
            return None;
        };
        let target = match side {
            Side::Source => SpeechSide::Source,
            Side::Output => SpeechSide::Translation,
        };
        let result = self
            .init(cx)
            .map_err(|_| SpeechError::Unavailable)
            .and_then(|_| {
                self.engine
                    .as_ref()
                    .ok_or(SpeechError::Unavailable)?
                    .speak(session, target, language, &text)
            });
        match result {
            Ok(request) => {
                self.reset(None, cx);
                self.current = Some(Playing {
                    session,
                    request,
                    view: view.downgrade(),
                });
                view.update(cx, |view, cx| view.set_speaking(Some(side), cx));
                self.engine.clone()
            }
            Err(_) => {
                view.update(cx, |view, cx| view.report(Notice::SpeechFailed, cx));
                None
            }
        }
    }
}
