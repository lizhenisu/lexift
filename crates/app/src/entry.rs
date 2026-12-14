//! Process-level boot precedes the GPUI event loop. Duplicate launches never
//! initialize graphics, open a database, or attempt to register a second key.
use crate::profile::{self, Profile};
use lexift_commands::{Catalog, Hotkey, OPEN_SETTINGS, QUIT};
use lexift_platform::{
    Instance, NativeShell, ShellStatus, Shortcut, TrayIcon, TrayLabels, data_directory,
};
use lexift_settings::shortcuts::{ShortcutError, ShortcutStatus};
use lexift_storage::Store;
use lexift_ui::Language;
use std::{io, path::PathBuf};

const ICON: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/lexift-next.ico"));

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Target {
    Background,
    Panel,
    Settings,
}

pub(super) struct Launch {
    pub(super) target: Target,
    language: Language,
    #[cfg(feature = "native-tests")]
    test_profile: Option<String>,
    #[cfg(feature = "native-tests")]
    fail_tray: bool,
    #[cfg(feature = "native-tests")]
    fail_host: bool,
    #[cfg(feature = "native-tests")]
    preview: bool,
}

impl Launch {
    pub(super) fn parse() -> anyhow::Result<Self> {
        let mut launch = Self {
            language: Language::from_locale(&sys_locale::get_locale().unwrap_or_default()),
            target: Target::Background,
            #[cfg(feature = "native-tests")]
            test_profile: None,
            #[cfg(feature = "native-tests")]
            fail_tray: false,
            #[cfg(feature = "native-tests")]
            fail_host: false,
            #[cfg(feature = "native-tests")]
            preview: false,
        };
        #[cfg(feature = "native-tests")]
        let mut wants_profile = false;
        for value in std::env::args().skip(1) {
            #[cfg(feature = "native-tests")]
            if wants_profile {
                launch.test_profile = Some(value);
                wants_profile = false;
                continue;
            }
            match value.as_str() {
                "--settings" => launch.target = Target::Settings,
                "--panel" => launch.target = Target::Panel,
                "--en" => launch.language = Language::English,
                "--zh" => launch.language = Language::SimplifiedChinese,
                #[cfg(feature = "native-tests")]
                "--test-profile" => wants_profile = true,
                #[cfg(feature = "native-tests")]
                "--test-fail-tray" => launch.fail_tray = true,
                #[cfg(feature = "native-tests")]
                "--test-fail-host" => launch.fail_host = true,
                #[cfg(feature = "native-tests")]
                "--ui-fixture" => launch.preview = true,
                _ => anyhow::bail!("unknown launch option"),
            }
        }
        #[cfg(feature = "native-tests")]
        {
            anyhow::ensure!(!wants_profile, "missing test profile");
            anyhow::ensure!(
                !(launch.fail_host || launch.fail_tray) || launch.test_profile.is_some(),
                "isolate fault injection"
            );
            if launch.preview && launch.target == Target::Background {
                launch.target = Target::Panel;
            }
        }
        Ok(launch)
    }

    pub(super) fn acquire(&self) -> io::Result<Option<Instance>> {
        #[cfg(feature = "native-tests")]
        {
            if self.preview {
                return Instance::for_test(&format!("ui-{}", std::process::id()));
            }
            if let Some(id) = &self.test_profile {
                return Instance::for_test(id);
            }
        }
        Instance::acquire()
    }

    fn directory(&self) -> io::Result<Option<PathBuf>> {
        #[cfg(feature = "native-tests")]
        {
            if self.preview {
                return Ok(None);
            }
            if let Some(id) = &self.test_profile {
                // The per-test mutex validated this plain name before any path operation.
                return Ok(Some(
                    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("../../target/m3/profiles")
                        .join(id),
                ));
            }
        }
        data_directory().map(Some)
    }

    pub(super) fn load(&self) -> io::Result<Profile> {
        let system = profile::store_language(self.language);
        let store = self.directory()?.map(|path| Store::new(path, system));
        let profile = Profile::load(store, system);
        #[cfg(feature = "native-tests")]
        if self.test_profile.is_some() {
            let mut profile = profile;
            profile.evidence = self.directory()?;
            return Ok(profile);
        }
        Ok(profile)
    }

    pub(super) fn standalone(&self) -> bool {
        #[cfg(feature = "native-tests")]
        {
            self.preview
        }
        #[cfg(not(feature = "native-tests"))]
        {
            false
        }
    }

    pub(super) fn start(&self, profile: &Profile) -> io::Result<Option<NativeShell>> {
        #[cfg(feature = "native-tests")]
        if self.fail_host {
            return Err(io::ErrorKind::NotConnected.into());
        }
        #[cfg(feature = "native-tests")]
        if self.preview {
            return Ok(None);
        }
        #[cfg(feature = "native-tests")]
        if self.fail_tray {
            let initial = labels(profile::appearance(profile.saved).language(), None);
            return NativeShell::start_for_test(
                shortcut(profile.saved.hotkey())?,
                initial,
                TrayIcon::ico(ICON),
                true,
            )
            .map(Some);
        }
        reconnect(profile.saved).map(Some)
    }
}

pub(super) fn reconnect(saved: lexift_storage::Settings) -> io::Result<NativeShell> {
    let initial = labels(profile::appearance(saved).language(), None);
    NativeShell::start(shortcut(saved.hotkey())?, initial, TrayIcon::ico(ICON))
}

pub(super) fn shortcut(key: Hotkey) -> io::Result<Shortcut> {
    Shortcut::new(key.ctrl(), key.alt(), key.shift(), key.win(), key.key())
}

pub(super) fn labels(language: Language, active: Option<Hotkey>) -> TrayLabels {
    let catalog = Catalog::builtins();
    let title = |id| {
        let command = catalog.get(id).expect("registered shell action");
        language.text(command.zh(), command.en())
    };
    let panel = language.text("打开快捷面板", "Open command panel");
    let panel = active.map_or_else(|| panel.to_owned(), |key| format!("{panel}\t{key}"));
    TrayLabels::new(&panel, title(OPEN_SETTINGS), title(QUIT))
}

pub(super) fn status(
    configured: Hotkey,
    status: Option<ShellStatus>,
    failure: Option<ShortcutError>,
) -> ShortcutStatus {
    let tray = status
        .and_then(ShellStatus::tray_error)
        .map(|_| ShortcutError::Tray);
    let error = status.and_then(ShellStatus::hotkey_error).map(|code| {
        if code == 1409 {
            ShortcutError::Conflict
        } else {
            ShortcutError::Registration
        }
    });
    ShortcutStatus::new(
        configured,
        error.is_none().then_some(configured),
        failure.or(error),
        tray,
    )
}
