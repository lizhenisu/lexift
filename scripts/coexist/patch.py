"""Minimal, checked changes to the exported rc.18 sources only."""
from pathlib import Path

from archive import HERE, confined, require

APP = "crates/lexift-app/src"
PLATFORM = "crates/lexift-platform/src"


def once(source: str, old: str, replacement: str) -> str:
    require(source.count(old) == 1, "unexpected rc.18 marker: " + old[:65])
    return source.replace(old, replacement)


def region(source: str, start: str, stop: str, replacement: str = "") -> str:
    require(source.count(start) == 1 and source.count(stop) == 1, "unexpected rc.18 region: " + start)
    i = source.index(start)
    j = source.index(stop, i + len(start))
    return source[:i] + replacement + source[j:]


def capabilities(source: str) -> str:
    # No production capabilities exist in this test composition. The old
    # ScreenPort reports monitor/work-area geometry, not screen pixels.
    return region(source, "    pub fn new() -> Self {", "    pub fn selection(&self)", """
    pub fn new() -> Self { Self::mock() }

    pub fn mock() -> Self {
        Self {
            hotkey: Some(Arc::new(crate::windows::WindowsHotkeyPort::new())),
            screen: Some(Arc::new(crate::windows::WindowsScreenPort::new())),
            tray: Some(Arc::new(crate::windows::WindowsTrayPort::new())),
            instance: Some(Arc::new(crate::windows::WindowsInstancePort::new())),
            credential_store: None, selection: None, clipboard: None, autostart: None, speech: None,
        }
    }

""")


def instance(source: str, suffix: str) -> str:
    for name in [r"Local\\Lexift.SingleInstance.0.1", "LexiftInstanceWindow",
                 "Lexift Instance Coordinator", "LexiftOpenMainWindow"]:
        source = once(source, name, f"{name}.Coexist.{suffix}")
    # A second launch is allowed to notify only the original child identified
    # by this runner. Production Lexift can never match the class or message.
    return once(source, "            let _ = unsafe { PostMessageW(Some(hwnd), activation_message(),", """
            let mut owner = 0;
            unsafe { ::windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, Some(&mut owner)); }
            let expected = std::env::var("LEXIFT_PAIR_PRIMARY").ok().and_then(|s| s.parse::<u32>().ok());
            if owner == 0 || expected != Some(owner) { return; }
            let _ = unsafe { PostMessageW(Some(hwnd), activation_message(),""")


def wiring(source: str) -> str:
    source = once(source, "let settings_store: Arc<dyn SettingsStore> = Arc::new(EphemeralSettingsStore::default());",
                  "let settings_store: Arc<dyn SettingsStore> = Arc::new(crate::fixture::settings()?);")
    return once(source, "lexift_translate::ProviderRegistry::with_mock().default_translator(),",
                  "lexift_translate::ProviderRegistry::with_mock().default_translator(),\n            platform.hotkey(),")


def runtime(source: str) -> str:
    source = once(source, "pub(crate) fn demo(config: RuntimeConfig, translator: Arc<dyn TranslatorPort>) -> Self {",
                  """pub(crate) fn demo(config: RuntimeConfig, translator: Arc<dyn TranslatorPort>,
        hotkey: Option<Arc<dyn lexift_core::ports::hotkey::HotkeyPort>>) -> Self {""")
    return once(source, "hotkey: HotkeyRuntimeManager::new(None),", "hotkey: HotkeyRuntimeManager::new(hotkey),")


def boot(source: str) -> str:
    source = once(source, "    lexift_observability::init();\n", "")
    source = region(source, "    services\n        .state\n        .lock()", "    let initial_state")
    source = region(source, "    let magnifier_for_annotation", "    let renderer_for_annotation")
    source = region(source, "    let history_runtime =", "    let ui = lexift_ui::Ui::new(",
                    "    let history_supported = false;\n")
    source = region(source, "        .with_about_links(", "        .with_pinned_image_policy(",
                    "        .with_about_links(|_| false)\n")
    source = region(source, "        .with_llm_query(", "        .with_countdown_handoff(")
    source = region(source, "        .with_annotation_magnifier(", "        .with_annotation_renderer(",
                    "        .with_annotation_screen_capture(None)\n        .with_annotation_export_support(false)\n")
    source = region(source, "        .with_history(history_runtime)", "    if let Some(speech) =",
                    "        .with_history(None).with_screenshot(None).with_annotation_export(None).with_ocr(None),\n    );\n")
    source = region(source, "    controller.start_history();", "    let annotation_ui = ui.handle();")
    source = once(source, "    ui.handle()\n        .set_annotation_hotkey_status(match annotation_result {",
                  "    let registered = annotation_result.is_ok();\n    ui.handle()\n        .set_annotation_hotkey_status(match annotation_result {")
    source = region(source, "    let screenshot_controller = Arc::downgrade(&controller);",
                    "    controller.dispatch(lexift_core::AppEvent::HotkeyRegistrationsChanged(")
    source = once(source, "    ui.set_background_mode(tray_registered);",
                  "    crate::fixture::ready(tray_registered, registered)?;\n    ui.set_background_mode(tray_registered);")
    for forbidden in ["lexift_observability::", "LEXIFT_DEEPSEEK", "clipboard_history_capabilities",
                      "annotation_screen_capture_port", "annotation_magnifier_port", "annotation_save_port",
                      "local_ocr_port", "start_history", "RefreshResources", "start_selection_monitor",
                      "reconcile_autostart", "open_web_link", "discovery_callback", "start_ocr_hotkey",
                      "start_screenshot_hotkey", "register_custom_screenshot_hotkey"]:
        require(forbidden not in source, "unexpected legacy wiring: " + forbidden)
    return source


def apply(source: Path) -> list[str]:
    changes = {
        "crates/lexift-app/Cargo.toml": lambda s: once(once(s, '\nname = "lexift"\n',
            '\nname = "lexift-coexist-rc18"\n'), 'OriginalFilename = "lexift.exe"',
            'OriginalFilename = "lexift-coexist-rc18.exe"'),
        f"{APP}/main.rs": lambda s: region(once(s, "mod bootstrap;", "mod bootstrap;\nmod fixture;"),
            "    if let Some(code) = lexift_platform::run_recording_dialog_host()",
            "    bootstrap::run()", "    fixture::authorize()?;\n"),
        f"{APP}/bootstrap.rs": boot,
        f"{APP}/runtime/mod.rs": runtime,
        f"{APP}/wiring.rs": wiring,
        f"{PLATFORM}/capabilities.rs": capabilities,
        f"{PLATFORM}/windows/instance.rs": lambda s: instance(s, source.name.split("-")[-1]),
        f"{PLATFORM}/windows/hotkey.rs": lambda s: once(s, "    let (ready_sender, ready_receiver) = mpsc::sync_channel(1);",
            """    if config != HotkeyConfig::annotation_default() {
        return Err(Error::new("Only the controlled annotation key may be registered"));
    }
    let (ready_sender, ready_receiver) = mpsc::sync_channel(1);"""),
    }
    for name, patch in changes.items():
        path = confined(source / name)
        text = patch(path.read_text(encoding="utf-8"))
        path.write_text(text, encoding="utf-8", newline="\n")
    fixture = f"{APP}/fixture.rs"
    file = confined(source / fixture)
    require(not file.exists(), "fixture already exists")
    file.write_bytes((HERE / "fixture.rs.in").read_bytes())
    return sorted([*changes, fixture])
