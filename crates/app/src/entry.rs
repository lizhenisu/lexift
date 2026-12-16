//! Process-level boot precedes the GPUI event loop. Duplicate launches never
//! initialize graphics, open a database, or attempt to register a second key.
use crate::profile::{self, Profile};
use lexift_commands::{Catalog, Hotkey, OPEN_GUIDE, OPEN_SETTINGS, QUIT};
use lexift_platform::Startup;
use lexift_platform::{
    Instance, NativeShell, ShellStatus, Shortcut, TrayIcon, TrayLabels, data_directory,
};
use lexift_settings::shortcuts::{ShortcutError, ShortcutStatus};
use lexift_storage::Store;
use lexift_ui::{Language, Msg};
use std::{io, path::PathBuf};

const ICON: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/lexift-next.ico"));

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Target {
    #[cfg(feature = "native-tests")]
    TestResult(OcrFixture),
    Background,
    Panel,
    Settings,
    Translation,
    TranslationSettings,
    OcrSettings,
    CaptureSettings,
    HistorySettings,
    ClipboardHistory,
    ImageHistory,
    OpenImage,
    PinImage,
    PinText,
    Capture,
    Annotate,
    CustomCapture,
    Ocr,
}

#[cfg(feature = "native-tests")]
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum OcrFixture {
    Ready,
    Long,
    Failed,
    Busy,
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
    fail_startup: bool,
    #[cfg(feature = "native-tests")]
    fail_startup_read: bool,
    #[cfg(feature = "native-tests")]
    fail_link: bool,
    #[cfg(feature = "native-tests")]
    preview: bool,
    #[cfg(feature = "native-tests")]
    live_clipboard: bool,
    #[cfg(feature = "native-tests")]
    translation_port: Option<u16>,
    #[cfg(feature = "native-tests")]
    selection_source: Option<u32>,
    #[cfg(feature = "native-tests")]
    ocr_source: Option<(u32, Vec<isize>)>,
    #[cfg(feature = "native-tests")]
    ocr_archives: Option<PathBuf>,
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
            fail_startup: false,
            #[cfg(feature = "native-tests")]
            fail_startup_read: false,
            #[cfg(feature = "native-tests")]
            fail_link: false,
            #[cfg(feature = "native-tests")]
            preview: false,
            #[cfg(feature = "native-tests")]
            live_clipboard: false,
            #[cfg(feature = "native-tests")]
            translation_port: None,
            #[cfg(feature = "native-tests")]
            selection_source: None,
            #[cfg(feature = "native-tests")]
            ocr_source: None,
            #[cfg(feature = "native-tests")]
            ocr_archives: None,
        };
        #[cfg(feature = "native-tests")]
        let mut wants_profile = false;
        #[cfg(feature = "native-tests")]
        let mut wants_port = false;
        #[cfg(feature = "native-tests")]
        let mut wants_source = false;
        #[cfg(feature = "native-tests")]
        let mut wants_desktop = false;
        #[cfg(feature = "native-tests")]
        let mut wants_archives = false;
        #[cfg(feature = "native-tests")]
        let mut wants_result = false;
        for value in std::env::args().skip(1) {
            #[cfg(feature = "native-tests")]
            if wants_result {
                launch.target = Target::TestResult(match value.as_str() {
                    "ready" => OcrFixture::Ready,
                    "long" => OcrFixture::Long,
                    "failed" => OcrFixture::Failed,
                    "busy" => OcrFixture::Busy,
                    _ => anyhow::bail!("invalid OCR fixture"),
                });
                wants_result = false;
                continue;
            }
            #[cfg(feature = "native-tests")]
            if wants_archives {
                launch.ocr_archives = Some(PathBuf::from(value));
                wants_archives = false;
                continue;
            }
            #[cfg(feature = "native-tests")]
            if wants_desktop {
                let (process, windows) = value
                    .split_once(',')
                    .ok_or_else(|| anyhow::anyhow!("missing source list"))?;
                let windows = windows
                    .split(',')
                    .map(str::parse::<isize>)
                    .collect::<Result<Vec<_>, _>>()?;
                anyhow::ensure!(
                    (1..=64).contains(&windows.len()) && !windows.contains(&0),
                    "invalid test windows"
                );
                launch.ocr_source = Some((process.parse()?, windows));
                wants_desktop = false;
                continue;
            }
            #[cfg(feature = "native-tests")]
            if wants_source {
                launch.selection_source = Some(value.parse()?);
                wants_source = false;
                continue;
            }
            #[cfg(feature = "native-tests")]
            if wants_port {
                launch.translation_port = Some(value.parse()?);
                wants_port = false;
                continue;
            }
            #[cfg(feature = "native-tests")]
            if wants_profile {
                launch.test_profile = Some(value);
                wants_profile = false;
                continue;
            }
            match value.as_str() {
                "--settings" => launch.target = Target::Settings,
                "--panel" => launch.target = Target::Panel,
                "--translate" => launch.target = Target::Translation,
                "--translation-settings" => launch.target = Target::TranslationSettings,
                "--ocr-settings" => launch.target = Target::OcrSettings,
                "--capture-settings" => launch.target = Target::CaptureSettings,
                "--history-settings" => launch.target = Target::HistorySettings,
                "--clipboard-history" => launch.target = Target::ClipboardHistory,
                "--image-history" => launch.target = Target::ImageHistory,
                "--open-image" => launch.target = Target::OpenImage,
                "--pin-image" => launch.target = Target::PinImage,
                "--pin-text" => launch.target = Target::PinText,
                "--capture" => launch.target = Target::Capture,
                "--annotate" => launch.target = Target::Annotate,
                "--custom-capture" => launch.target = Target::CustomCapture,
                "--ocr" => launch.target = Target::Ocr,
                #[cfg(feature = "native-tests")]
                "--test-ocr-source" => wants_desktop = true,
                #[cfg(feature = "native-tests")]
                "--test-ocr-result" => wants_result = true,
                #[cfg(feature = "native-tests")]
                "--test-ocr-archives" => wants_archives = true,
                #[cfg(feature = "native-tests")]
                "--test-translation-port" => wants_port = true,
                #[cfg(feature = "native-tests")]
                "--test-selection-source" => wants_source = true,
                "--background" => launch.target = Target::Background,
                #[cfg(feature = "native-tests")]
                "--test-fail-link" => launch.fail_link = true,
                #[cfg(feature = "native-tests")]
                "--test-fail-startup" => launch.fail_startup = true,
                #[cfg(feature = "native-tests")]
                "--test-fail-startup-read" => launch.fail_startup_read = true,
                "--en" => launch.language = Language::English,
                "--zh" => launch.language = Language::SimplifiedChinese,
                #[cfg(feature = "native-tests")]
                "--test-profile" => wants_profile = true,
                #[cfg(feature = "native-tests")]
                "--test-live-clipboard" => launch.live_clipboard = true,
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
                !wants_result
                    && (!matches!(launch.target, Target::TestResult(_))
                        || (launch.test_profile.is_some()
                            && !launch.preview
                            && !launch.live_clipboard
                            && launch.ocr_source.is_none())),
                "isolate OCR result tests"
            );
            anyhow::ensure!(
                !wants_archives
                    && !wants_desktop
                    && ((launch.ocr_archives.is_none() && launch.ocr_source.is_none())
                        || (launch.test_profile.is_some()
                            && !launch.live_clipboard
                            && !launch.preview
                            && launch.selection_source.is_none())),
                "isolate OCR test inputs"
            );
            anyhow::ensure!(
                !wants_source
                    && launch.selection_source != Some(0)
                    && (launch.selection_source.is_none()
                        || (launch.test_profile.is_some()
                            && !launch.live_clipboard
                            && !launch.preview)),
                "isolate test selection"
            );
            anyhow::ensure!(
                !wants_port && launch.translation_port != Some(0),
                "invalid loopback port"
            );
            anyhow::ensure!(
                launch.translation_port.is_none()
                    || (launch.test_profile.is_some() && !launch.preview && !launch.live_clipboard),
                "use an isolated translation profile"
            );
            anyhow::ensure!(
                !launch.live_clipboard || (launch.test_profile.is_some() && !launch.preview),
                "live testing requires an isolated profile"
            );
            anyhow::ensure!(
                !(launch.fail_host
                    || launch.fail_tray
                    || launch.fail_link
                    || launch.fail_startup
                    || launch.fail_startup_read)
                    || launch.test_profile.is_some(),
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
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .ancestors()
                        .nth(2)
                        .ok_or(io::ErrorKind::InvalidInput)?
                        .join("target/m3/profiles")
                        .join(id),
                ));
            }
        }
        data_directory().map(Some)
    }

    pub(super) fn load(&self) -> io::Result<Profile> {
        let system = profile::store_language(self.language);
        let directory = self.directory()?;
        let translations = self.translations(directory.clone().unwrap_or_default())?;
        let ocr_root = directory
            .as_ref()
            .map(|dir| dir.join("ocr"))
            .unwrap_or_default();
        let ocr = lexift_ocr::LocalOcr::new(ocr_root);
        let history_root = directory
            .as_ref()
            .map(|path| path.join("history"))
            .unwrap_or_default();
        let store = directory.map(|path| Store::new(path, system));
        let mut profile = Profile::load(store, system, self.startup().ok(), translations, ocr);
        profile.history_root = history_root;
        #[cfg(feature = "native-tests")]
        if self.test_profile.is_some() {
            let mut profile = profile;
            profile.evidence = self.directory()?;
            #[cfg(windows)]
            if let Some(id) = self
                .test_profile
                .as_deref()
                .and_then(|s| s.rsplit('-').next())
                && id.len() == 32
                && id.as_bytes().iter().all(u8::is_ascii_hexdigit)
            {
                lexift_media::restrict_dialog_for_test(id)
                    .map_err(|_| io::ErrorKind::InvalidInput)?;
            }
            profile.ocr_archives = self.ocr_archives.clone();
            #[cfg(windows)]
            if let Some((pid, windows)) = &self.ocr_source {
                lexift_platform::freeze::restrict_desktop_for_test(*pid, windows)?;
                lexift_desktop_capture::restrict_capture_for_test(*pid)?;
                lexift_desktop_capture::restrict_viewport_for_test(*pid, windows)?;
                lexift_recorder::restrict_recording_for_test(*pid, windows)
                    .map_err(|_| io::ErrorKind::InvalidInput)?;
                lexift_platform::restrict_selection_for_test(*pid)?;
                profile.test_selection = true;
            }
            #[cfg(windows)]
            if let Some(process) = self.selection_source {
                lexift_platform::restrict_selection_for_test(process)?;
                profile.test_selection = true;
            }
            if self.live_clipboard {
                lexift_platform::clipboard::authorize_live_for_test()
                    .map_err(|_| io::Error::from(io::ErrorKind::PermissionDenied))?;
                profile.live_clipboard = true;
            }
            profile.fail_link = self.fail_link;
            if self.fail_startup_read {
                profile.startup_enabled = None;
            }
            return Ok(profile);
        }
        Ok(profile)
    }

    fn translations(&self, directory: PathBuf) -> io::Result<lexift_translation::Store> {
        use lexift_translation::Store;
        #[cfg(feature = "native-tests")]
        if self.preview || self.test_profile.is_some() {
            let mut store = Store::isolated(directory);
            if let Some(port) = self.translation_port {
                use lexift_translation::{Change, Provider, Secret};
                store = store.with_deepl_fixture(port).map_err(io::Error::other)?;
                let sample =
                    Secret::new(b"lexift-local-fixture:fx".to_vec()).map_err(io::Error::other)?;
                let config = store.load().map_err(io::Error::other)?;
                store
                    .save(
                        &config,
                        &Change::SetKey(Provider::DeepL, std::sync::Arc::new(sample)),
                    )
                    .map_err(io::Error::other)?;
            }
            return Ok(store);
        }
        Ok(Store::system(directory))
    }

    fn startup(&self) -> io::Result<Startup> {
        #[cfg(feature = "native-tests")]
        {
            if self.preview {
                return Err(io::ErrorKind::Unsupported.into());
            }
            if let Some(id) = &self.test_profile {
                let startup = Startup::for_test(id)?;
                return Ok(if self.fail_startup {
                    startup.with_write_failure_for_test()
                } else {
                    startup
                });
            }
        }
        Startup::current()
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

pub(super) fn catalog() -> Catalog {
    let mut catalog = Catalog::builtins();
    lexift_panel::register(&mut catalog).expect("valid panel command metadata");
    lexift_tools::register(&mut catalog).expect("valid local tool metadata");
    lexift_translate_ui::register(&mut catalog).expect("valid translation metadata");
    lexift_screen_ui::register(&mut catalog).expect("valid screen metadata");
    lexift_studio_ui::register(&mut catalog).expect("valid capture metadata");
    crate::desktop::actions::register(&mut catalog).expect("valid desktop commands");
    catalog
}

pub(super) fn labels(language: Language, active: Option<Hotkey>) -> TrayLabels {
    let catalog = Catalog::builtins();
    let title = |id| {
        let command = catalog.get(id).expect("registered shell action");
        language.text(command.zh(), command.en())
    };
    let panel = language.label(Msg::OpenPanel);
    let panel = active.map_or_else(|| panel.to_owned(), |key| format!("{panel}\t{key}"));
    TrayLabels::new(&panel, title(OPEN_SETTINGS), title(QUIT)).with_guide(title(OPEN_GUIDE))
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
