//! One registry for panel, selection and tray entry points. If a pin changes
//! while the native menu is open, execution checks its availability again.
use super::*;
use lexift_commands::{Command, Intent, RegistrationError};
use lexift_platform::TrayLabels;
use lexift_ui::Language;

pub(super) const OPEN: CommandId = CommandId::new("image.open");
pub(super) const IMAGES: CommandId = CommandId::new("history.images");
pub(super) const TEXT: CommandId = CommandId::new("history.clipboard");
pub(super) const PIN: CommandId = CommandId::new("pin.image");
pub(super) const PIN_TEXT: CommandId = CommandId::new("pin.text");
pub(super) const VISIBILITY: CommandId = CommandId::new("pin.toggle-visibility");
pub(super) const RESTORE: CommandId = CommandId::new("pin.restore");
pub(super) const RECOVER: CommandId = CommandId::new("pin.recover-input");

pub(super) const MANAGE: CommandId = CommandId::new("pin.manage");
const CAPTURE: [CommandId; 5] = [
    lexift_studio_ui::ANNOTATE,
    lexift_studio_ui::SCREENSHOT,
    lexift_studio_ui::CUSTOM,
    lexift_studio_ui::REGIONS,
    lexift_studio_ui::MULTIPLE,
];
const WINDOWS: [CommandId; 9] = [
    OPEN, IMAGES, TEXT, PIN, PIN_TEXT, MANAGE, VISIBILITY, RESTORE, RECOVER,
];

pub(crate) fn register(catalog: &mut Catalog) -> Result<(), RegistrationError> {
    for command in [
        Command::new(
            OPEN,
            "打开图片…",
            "Open image…",
            "file-image",
            Intent::OpenWindow,
        )
        .with_aliases(&[
            "edit image",
            "import",
            "picture",
            "打开图像",
            "编辑图片",
            "dakaitupian",
            "dktp",
        ]),
        Command::new(
            IMAGES,
            "图片历史",
            "Image history",
            "images",
            Intent::OpenWindow,
        )
        .with_aliases(&["screenshot history", "截图历史", "tupianlishi", "tpls"]),
        Command::new(
            TEXT,
            "剪贴板历史",
            "Clipboard history",
            "clipboard-list",
            Intent::OpenWindow,
        )
        .with_aliases(&[
            "text history",
            "文字历史",
            "剪切板",
            "jiantiebanlishi",
            "jtbls",
        ]),
        Command::new(
            PIN_TEXT,
            "文字贴图",
            "Pin text",
            "file-text",
            Intent::OpenWindow,
        )
        .when(|s| matches!(s, Source::Selection(_) | Source::ClipboardText(_)))
        .with_aliases(&["text pin", "pin text", "文字贴图", "wenzitietu", "wztt"]),
        Command::new(
            PIN,
            "贴出剪贴板图片",
            "Pin clipboard image",
            "pin",
            Intent::OpenWindow,
        )
        .with_aliases(&["pin image", "贴图", "钉图", "tietu", "tt"]),
        Command::new(
            MANAGE,
            "管理贴图",
            "Manage pins",
            "layers",
            Intent::OpenWindow,
        )
        .with_aliases(&["pin manager", "贴图管理", "guanlitietu", "gltt"]),
        Command::new(
            VISIBILITY,
            "隐藏或显示贴图",
            "Hide or show pins",
            "eye",
            Intent::CloseOnSuccess,
        )
        .with_aliases(&["toggle pins", "隐藏贴图", "显示贴图", "yincangtietu"]),
        Command::new(
            RESTORE,
            "恢复上次关闭的贴图",
            "Restore last pin",
            "rotate-ccw",
            Intent::OpenWindow,
        )
        .with_aliases(&["reopen pin", "恢复贴图", "huifutietu"]),
        Command::new(
            RECOVER,
            "取消全部贴图穿透",
            "Restore interaction on all pins",
            "mouse-pointer-2",
            Intent::CloseOnSuccess,
        )
        .with_aliases(&["click through", "穿透", "quxiaochuantou"]),
    ] {
        catalog.register(command)?;
    }
    Ok(())
}

pub(super) fn is_window_command(id: CommandId) -> bool {
    WINDOWS.contains(&id)
}

impl Desktop {
    pub(super) fn available_windows(&self) -> (bool, bool, bool) {
        (
            self.pictures.has_pins(),
            self.pictures.can_restore(),
            self.pictures.has_passthrough(),
        )
    }
    pub(super) fn window_eligible(&self, id: CommandId) -> bool {
        match id {
            VISIBILITY | MANAGE => self.pictures.has_pins(),
            RESTORE => self.pictures.can_restore(),
            RECOVER => self.pictures.has_passthrough(),
            _ => true,
        }
    }
    pub(super) fn menu_eligible(&self, id: CommandId) -> bool {
        CAPTURE.contains(&id) || (is_window_command(id) && self.window_eligible(id))
    }
    pub(super) fn tray_commands(&self) -> impl Iterator<Item = CommandId> + '_ {
        CAPTURE
            .into_iter()
            .chain(WINDOWS)
            .filter(|id| self.menu_eligible(*id))
    }
    pub(super) fn menu_labels(&self, lang: Language, key: Option<Hotkey>) -> TrayLabels {
        let mut labels = entry::labels(lang, key).with_app_menu();
        for id in self.tray_commands() {
            if let Some(command) = self.catalog.get(id) {
                labels = labels.with_action(id.as_str(), lang.text(command.zh(), command.en()));
            }
        }
        labels
    }
    pub(super) async fn refresh_menu(&self, cx: &mut AsyncApp) {
        if let Some(shell) = &self.shell {
            let (lang, key) = cx.update(|cx| {
                (
                    cx.global::<Appearance>().language(),
                    cx.global::<ShortcutStatus>().active(),
                )
            });
            let _ = shell.native.set_labels(self.menu_labels(lang, key)).await;
        }
    }
    pub(super) async fn window_command(
        &mut self,
        owner: Option<AnyWindowHandle>,
        id: CommandId,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        if !self.window_eligible(id) {
            return Ok(());
        }
        // The image browser has its own policy. An idle, confirmed
        // screenshot can share the list but cannot start another output.
        if id != IMAGES && (self.studio.active() || self.scrolling.active()) {
            self.studio_busy(cx);
            return Ok(());
        }
        if owner.is_some() {
            self.dismiss_panel(cx);
            if self.panel.is_some() {
                return Ok(());
            }
        }
        if id == PIN_TEXT {
            // The unfiltered panel must not inspect clipboard contents.
            // This explicit tray command uses the same versioned read as CLI.
            return self.pin_clipboard_text(cx).await;
        }
        let Some(request) = self.active.begin(id, Source::App) else {
            return Ok(());
        };
        let count = self.pictures.window_count();
        let recovering = (id == RECOVER).then(|| self.pictures.passthrough_count());
        let result = match id {
            OPEN => self.open_image(cx).await,
            IMAGES => self.open_image_history(cx).await,
            TEXT => self.open_text_history(cx).await,
            PIN => self.pin_clipboard_image(cx).await,
            MANAGE => self.manage_pins(cx).await,
            VISIBILITY => self.toggle_pins(cx).await,
            RESTORE => self.restore_pin(cx).await,
            RECOVER => self.recover_pins(cx).await,
            _ => Err(anyhow::anyhow!("unrecognized window action")),
        };
        if !self.active.finish(request) {
            return Ok(());
        }
        if let Err(error) = result {
            let feedback = match id {
                OPEN | PIN | IMAGES => pictures::import_failure(&error),
                _ => recovering.map_or(Msg::ActionFailed, |before| {
                    recovery_error(before, self.pictures.passthrough_count())
                }),
            };
            return self.receipt(feedback, cx).await;
        }
        if matches!(id, OPEN | PIN) && self.pictures.window_count() <= count {
            return Ok(());
        }
        if self.profile.record(id, cx).await.is_err() {
            notify(cx, Msg::HistorySaveFailed);
        }
        self.sync_system(None, cx);
        Ok(())
    }
}

fn recovery_error(before: usize, remaining: usize) -> Msg {
    if (1..before).contains(&remaining) {
        Msg::PinRecoveryPartial
    } else {
        Msg::ActionFailed
    }
}

#[cfg(test)]
mod tests {
    use super::{MANAGE, RECOVER, RESTORE, VISIBILITY, entry};
    use lexift_commands::{QUIT, Source, TOGGLE_THEME};

    #[test]
    fn every_registered_command_can_be_rendered_and_invoked_from_a_real_source_kind() {
        use gpui_kit::AssetSource;
        use lexift_ui::LexiftAssets;

        let catalog = entry::catalog();
        let sources = [
            Source::App,
            Source::Selection(1),
            Source::SelectionRequest(2),
            Source::ClipboardText(3),
            Source::ClipboardImage(4),
        ];
        for command in catalog.entries() {
            let id = command.id();
            assert_eq!(catalog.resolve(id.as_str()), Some(id));
            assert!(
                sources.iter().any(|&source| command.is_available(source)),
                "{id:?}"
            );
            let path = format!("icons/{}.svg", command.icon());
            let svg = LexiftAssets
                .load(&path)
                .unwrap()
                .unwrap_or_else(|| panic!("{id:?} {path}"));
            assert!(
                std::str::from_utf8(&svg).unwrap().contains("<svg"),
                "{id:?}"
            );
            for label in [command.zh(), command.en()] {
                assert_eq!(label.trim(), label, "{id:?}");
                assert!(!label.is_empty(), "{id:?}");
            }
        }
        assert!(catalog.resolve("unknown.plugin").is_none());
    }

    #[test]
    fn one_command_identity_survives_panel_filtering_and_duplicate_delivery() {
        use lexift_commands::{InFlight, OPEN_GUIDE, OPEN_SETTINGS};
        use std::collections::HashSet;

        let all = entry::catalog();
        let mut seen = HashSet::new();
        let mut inflight = InFlight::default();
        let filtered = all.filtered(|id| !matches!(id, MANAGE | RECOVER | RESTORE | VISIBILITY));
        for id in [OPEN_SETTINGS, OPEN_GUIDE, QUIT]
            .into_iter()
            .chain(super::CAPTURE)
            .chain(super::WINDOWS)
        {
            assert!(seen.insert(id), "duplicate tray command {id:?}");
            let operation = all.get(id).expect("missing shared action");
            if !matches!(id, MANAGE | RECOVER | RESTORE | VISIBILITY) {
                assert_eq!(filtered.resolve(id.as_str()), Some(id));
            } else {
                assert!(filtered.resolve(id.as_str()).is_none());
            }
            let source = [
                Source::App,
                Source::ClipboardText(4),
                Source::ClipboardImage(5),
            ]
            .into_iter()
            .find(|&s| operation.is_available(s))
            .expect("tray command has no applicable source");
            let first = inflight.begin(id, source).unwrap();
            assert!(inflight.begin(id, source).is_none());
            assert_eq!(inflight.cancel(), Some(first));
            let second = inflight.begin(id, source).unwrap();
            assert!(!inflight.finish(first));
            assert_eq!(inflight.pending(), Some(second));
            assert!(inflight.finish(second));
            assert!(!inflight.finish(second));
        }
    }

    #[test]
    fn recovery_feedback_requires_at_least_one_success_and_one_failure() {
        use super::{Msg, recovery_error};
        for (before, after) in [(0, 0), (1, 1), (3, 3), (3, 0), (1, 2)] {
            assert_eq!(recovery_error(before, after), Msg::ActionFailed);
        }
        for (before, after) in [(2, 1), (3, 2), (3, 1)] {
            assert_eq!(recovery_error(before, after), Msg::PinRecoveryPartial);
        }
    }

    #[test]
    fn search_in_an_empty_workspace_ranks_quit_above_partial_alias_matches() {
        let catalog =
            entry::catalog().filtered(|id| !matches!(id, VISIBILITY | MANAGE | RESTORE | RECOVER));
        for recent in [&[][..], &[TOGGLE_THEME][..]] {
            let ids = |query| {
                catalog
                    .search_targets(query, &[Source::App], None, recent)
                    .into_iter()
                    .map(|target| target.id)
                    .collect::<Vec<_>>()
            };
            assert_eq!(ids("theme"), [TOGGLE_THEME]);
            let quit = ids("quit");
            assert_eq!(quit.len(), 3, "{quit:?}");
            assert_eq!(quit[0], QUIT);
            assert!(quit.contains(&TOGGLE_THEME));
            assert!(quit.contains(&lexift_studio_ui::MULTIPLE), "{quit:?}");
        }
    }
}
