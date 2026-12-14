use super::*;
use lexift_settings::shortcuts::FeatureStatus;
impl Desktop {
    pub(in crate::desktop) async fn start_translations(&mut self, cx: &mut AsyncApp) {
        if self.profile.saved.selection_toolbar() {
            let _ = self.install_selection_monitor(cx).await;
        }
        self.publish_toolbar(cx);
    }
    pub(in crate::desktop) fn publish_toolbar(&self, cx: &mut AsyncApp) {
        let enabled = self.profile.saved.selection_toolbar();
        cx.update(|cx| {
            let state = cx.global_mut::<FeatureStatus>();
            state.toolbar = enabled;
            state.failed = enabled && self.translation.feed.is_none();
            state.pending = None;
        });
    }
    async fn install_selection_monitor(&mut self, cx: &mut AsyncApp) -> io::Result<()> {
        if self.translation.feed.is_some() {
            return Ok(());
        }
        if !self.features.physical {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let monitor = cx
            .background_spawn(async { SelectionMonitor::start() })
            .await?;
        let events = monitor.events();
        let id = self.translation.next();
        self.translation.feed_id = id;
        let send = self.dispatch.clone();
        self.translation.feed = Some(MonitorFeed {
            _monitor: monitor,
            _events: cx.spawn(async move |_| {
                while let Ok(event) = events.recv().await {
                    if send
                        .send(ActionRequest::Translation(Input::Selection(id, event)))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            }),
        });
        Ok(())
    }

    pub(in crate::desktop) fn stop_selection_monitor(&mut self, cx: &mut AsyncApp) {
        self.translation.feed = None;
        self.translation.pending = None;
        self.close_bar(cx);
    }

    pub(super) async fn toggle_toolbar(&mut self, enabled: bool, cx: &mut AsyncApp) {
        let previous = self.profile.saved.selection_toolbar();
        cx.update(|cx| {
            let status = cx.global_mut::<FeatureStatus>();
            status.pending = Some(enabled);
        });
        let unavailable = enabled && self.install_selection_monitor(cx).await.is_err();
        if unavailable
            || self
                .profile
                .apply(Change::SelectionToolbar(enabled), cx)
                .await
                .is_err()
        {
            if !previous {
                self.stop_selection_monitor(cx);
            }
            notify(cx, Msg::SelectionToolbarSaveFailed);
        } else if !enabled {
            self.stop_selection_monitor(cx);
        }
        self.publish_toolbar(cx);
    }
}
