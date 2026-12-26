"""Build one offline comparison program. Never check out or start the old app."""
import difflib
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tomllib
import uuid

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
BASE = ROOT / "target/m14/legacy"
COMMIT = "93921edddc2544df453bd962f0b83ef42eb09f45"
TAG = "v0.0.1-rc.18"
CORE = "crates/lexift-core"
PLATFORM = "crates/lexift-platform/src/windows/"
BLOBS = {
    "recording_capture.rs": "0bbbbc3af6c7857ca9f1e0bc65e3ab30f7b243a0",
    "recording_pixels.rs": "0ae5b7e0099c7358c67e987cad4f92d0aba5271f",
    "screen_capture/activation.rs": "54802344799d321a2f8cec1a9fd7ca3e276444e6",
    "screen_capture/arrival.rs": "06bb520c61dea0ed1f4ff701011058a3bc8ebbfe",
    "screen_capture/capture.rs": "247bf5a5ad508722eba98d92a709831ed3ac2e94",
    "screen_capture/runtime.rs": "d1b9245c6f5c63aadcc167af2cd12715177f09c4",
    "screen_recording/audio.rs": "483eb787658625a5ba45757ddaa7b7adf5a65de6",
    "screen_recording/diagnostics.rs": "150b22789f12a231f75c0eb833d0ad883249c43b",
    "screen_recording/encoder.rs": "8a06a36cc35b76c9d5e21befdb3fa9b85d129ac4",
    "screen_recording/mod.rs": "4b39c52e5e5efc0582f3ecd3f021c6335f96067c",
}
EXE = "lexift-r10-isolated.exe"
ACTUAL = ("crates/recorder", "crates/media", "crates/capture", "crates/platform", "crates/worker", "third_party/accesskit_windows")


def require(ok, why):
    if not ok:
        raise ValueError(why)


def checked(path, *, fresh=False, folder=False):
    require(path.is_relative_to(ROOT) and ".." not in path.parts, "outside workspace")
    current = ROOT
    for part in path.relative_to(ROOT).parts:
        current /= part
        if fresh and current == path:
            try:
                current.lstat()
            except FileNotFoundError:
                return path
            raise ValueError("occupied")
        info = current.lstat()
        require(not (getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT)
                and not stat.S_ISLNK(info.st_mode), "linked component")
        if current != path or folder:
            require(stat.S_ISDIR(info.st_mode), "expected directory")
        else:
            require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, "expected single file")
    return path


def directory(path):
    checked(path, fresh=True).mkdir()
    return checked(path, folder=True)


def identifier(value):
    require(re.fullmatch("[0-9a-f]{32}", value), "invalid identifier")
    return value


def digest(path):
    with checked(path).open("rb") as data:
        return hashlib.file_digest(data, "sha256").hexdigest()


def write(path, data):
    with checked(path, fresh=True).open("xb") as file:
        file.write(data)


def entry(path, payload):
    write(path, json.dumps(payload, indent=2, sort_keys=True, allow_nan=False).encode())


def git(*args):
    require(args[0] in ("ls-tree", "show"), "read-only Git")
    return subprocess.check_output(["git", "--no-replace-objects", *args], cwd=ROOT,
                                   stderr=subprocess.DEVNULL, timeout=30)


def original(path, revision):
    data = git("show", f"{COMMIT}:{path}")
    require(hashlib.sha1(f"blob {len(data)}\0".encode() + data).hexdigest() == revision,
            "archived object mismatch")
    return data


def tag():
    require(git("show", "--no-patch", "--format=%H", TAG + "^{commit}").decode().strip() == COMMIT,
            "wrong rc.18")
    require(git("ls-tree", "--full-tree", COMMIT, CORE).decode().strip() ==
            "040000 tree 4da90a78bf229a0c92722ca492d3ac9fbff8662a\t" + CORE, "legacy core")


def edit(source, replacements):
    # Exact pinned 1-based line ranges. Never apply a fuzzy patch.
    lines = source.splitlines(keepends=True)
    previous = 0
    out = []
    for start, end, body in replacements:
        require(previous < start <= end <= len(lines), "invalid source splice")
        out.extend(lines[previous:start-1])
        if body:
            out.append(body + "\n")
        previous = end
    return "".join(out + lines[previous:])


# Only the private WGC item and permission checks change. Keep the original
# device creation, frame callbacks, ROI readback, CFR, timing and encoder.
ITEM = """        let approved = crate::card::window(info.rcMonitor)?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(approved)? };
        let size = item.Size()?;
        if size.Width != info.rcMonitor.right - info.rcMonitor.left
            || size.Height != info.rcMonitor.bottom - info.rcMonitor.top
            || crate::card::window(info.rcMonitor)? != approved {
            return Err(Error::from_hresult(windows::Win32::Foundation::E_ACCESSDENIED));
        }"""
NO_CURSOR = """        session.SetIsCursorCaptureEnabled(false)?;
        if session.IsCursorCaptureEnabled()? {
            return Err(Error::from_hresult(windows::Win32::Foundation::E_ACCESSDENIED));
        }"""

# The old seal log is after finalization, rename and buffer retirement. Snapshot
# those same counters here, before copying the sealed bytes or retiring the job.
METRICS = """        let stop = self.diagnostics.stopping.map(|t| t.elapsed());
        let finalized = finalize_started.elapsed();
        if audio_mode != lexift_core::domain::recording_audio::Mode::Silent
            || audio_samples != 0 || self.diagnostics.encoded_statistics_unavailable {
            return Err(Error::new("invalid silent recording"));
        }
        crate::adapters::sealed(self.request.identity, file.path.clone(), lexift_recorder::Metrics {
            first_submitted: self.diagnostics.first_submitted,
            first_encoded: self.diagnostics.first_encoded,
            stop_to_sealed: stop,
            source_frames: self.diagnostics.source_frames,
            content_updates: self.diagnostics.content_updates,
            finalize: finalized,
            read_p95_ms: self.diagnostics.read.p95_ms(),
            delivery_p95_ms: self.diagnostics.delivery.p95_ms(),
            conversion_p95_ms: self.diagnostics.conversion.p95_ms(),
            submit_p95_ms: self.diagnostics.submit.p95_ms(),
            ..Default::default()
        })?;
        tracing::info!("""

# No WASAPI endpoint or device code exists in this program. The real old
# audio::Sources retains its original Silent fast paths and timing.
DENY_AUDIO = """mod audio_source {
    use lexift_core::{Error, Result};
    pub(super) struct Source { pub token: u64 }
    pub(super) struct Packet {
        pub position: u64, pub qpc: u64, pub frames: Vec<[f32;2]>,
        pub silence_gap: bool, pub discontinuity: bool,
    }
    impl Source {
        pub fn prepare(_: bool) -> Result<Self> { Err(Error::new("no endpoints")) }
        pub fn drain(&self) -> Result<Vec<Packet>> { Err(Error::new("no endpoints")) }
        pub fn status(&self) -> Result<(bool, bool)> { Err(Error::new("no endpoints")) }
        pub fn start(&self) { unreachable!() }
        pub fn stop(&self) { unreachable!() }
    }
}"""


def adapt(path, source):
    if path == "screen_capture/capture.rs":
        # Only the original COM apartment guard. No window enumeration.
        return "use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};\n" + \
               "".join(source.splitlines(keepends=True)[353:383])
    if path == "recording_capture.rs":
        return edit(source, [
            (133, 134, ITEM), (138, 138, NO_CURSOR),
            (163, 163, "        crate::card::window(info.rcMonitor)?;\n        session.StartCapture()?;"),
            (207, 207, "        self._notice.take();\n        crate::card::window(self.monitor_rect)?;"),
            (302, 302, "        crate::card::window(self.monitor_rect)?;\n        result.and_then(|v| close.map(|_| v))"),
        ])
    if path == "screen_recording/mod.rs":
        return edit(source, [
            (3, 9, DENY_AUDIO), (12, 17, ""), (45, 48, ""), (52, 53, ""), (55, 56, ""),
            (60, 60, ""), (75, 75, ""),
            (108, 108, '        let _ = (command, listener);\n        Err(Error::new("no preview"))'),
            (176, 195, '        let _ = (request, cancel, completed);\n        Err(Error::new("no save"))'),
            (205, 205, '        let root = crate::scratch()?;'),
            (243, 243, ""), (280, 280, ""),
            (565, 565, METRICS),
            (1053, 1053, '    let saving: Option<(Arc<AtomicBool>, thread::JoinHandle<()>)> = None;'),
            # The capture wake at line 1155 is part of the original recording loop.
            (1091, 1154, ""), (1156, 1218, ""), (1280, 1288, ""),
        ])
    return source


def modules():
    tag()
    result, changes = {}, []
    for name, revision in BLOBS.items():
        data = original(PLATFORM + name, revision)
        before = data.decode()
        after = adapt(name, before)
        if before != after:
            changes.extend(difflib.unified_diff(before.splitlines(True), after.splitlines(True),
                                               "rc.18/" + name, "test/" + name))
        result[name] = after
    for forbidden in ("CreateForMonitor", "SetIsCursorCaptureEnabled(true)", "fn click_control(",
                      "SetCursorPos(", "GetCursorInfo(", "audio_capture", "temp_dir()", "preview::Worker",
                      "audio_visual_fixture", "GetDefaultAudioEndpoint", "MMDeviceEnumerator"):
        require(all(forbidden not in code for code in result.values()), "unauthorized module")
    require(not any(re.search(r"\bsave::", code) for code in result.values()), "save entry")
    require(result["recording_capture.rs"].count("CreateForWindow(") == 1 and
            result["recording_capture.rs"].count("crate::card::window(") == 5, "capture permission")
    require(result["screen_recording/mod.rs"].count("Ok(Message::Wake) => {}") == 1 and
            "fn observe_encoded(" in result["screen_recording/mod.rs"] and
            result["screen_recording/mod.rs"].count("self.diagnostics.started = Some(Instant::now());") == 1,
            "recording instrumentation")
    return result, "".join(changes)


GPU = {"baseline":"adapter-profile", "low-power":"adapter-low-power", "output":"adapter-output"}
ADAPTERS = (*GPU, "warp")


def warp_reader(reader):
    """Change only the private probe's reader. No switch in the app or shipped recorder."""
    driver = "D3D_DRIVER_TYPE_HARDWARE"
    point = "            let dxgi: IDXGIDevice = device.cast()?;"
    policy = "fn minimum_power() -> Option<windows::Win32::Graphics::Dxgi::IDXGIAdapter1> {"
    require(reader.count(driver) == 2 and reader.count(point) == 1 and
            reader.count(policy) == 1 and reader.count("let preferred = minimum_power();") == 1 and
            reader.count("prefer_then_default(preferred.as_deref(), open)?") == 1 and
            reader.count("on_selected()?;") == 1 and
            reader.index("let preferred = minimum_power();") < reader.index("on_selected()?;")
            < reader.index("prefer_then_default(preferred.as_deref(), open)?") and
            "interop.CreateForWindow(super::guarded::window(info.rcMonitor)?)" in reader,
            "unrecognized capture reader")
    guarded = """#[cfg(any(not(feature = "native-tests"), feature = "adapter-profile", debug_assertions))]
compile_error!("WARP is only for this isolated Release card probe");
"""
    verify = """
        let actual: windows::Win32::Graphics::Dxgi::IDXGIAdapter1 =
            unsafe { dxgi.GetAdapter()? }.cast()?;
        let flags = unsafe { actual.GetDesc1()? }.Flags;
        if flags & windows::Win32::Graphics::Dxgi::DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0
            || flags & windows::Win32::Graphics::Dxgi::DXGI_ADAPTER_FLAG_REMOTE.0 as u32 != 0
        {
            return Err(Error::from_hresult(windows::Win32::Foundation::E_FAIL));
        }"""
    require(reader.count("use super::{") >= 1, "module header changed")
    # With no candidate, the production fallback calls the implicit
    # device path exactly once. Disable only the selector in the private copy.
    start = reader.index(policy) + len(policy)
    end = reader.index("\n}", start)
    selector = reader[start:end]
    require("EnumAdapterByGpuPreference" in selector and "DXGI_ADAPTER_FLAG_SOFTWARE" in selector
            and "DXGI_ADAPTER_FLAG_REMOTE" in selector and
            not any(k in selector for k in ("CreateFor", "StartCapture", "guarded", "CreateDevice")),
            "unexpected selector contents")
    private = reader[:start] + "\n    None" + reader[end:]
    require("EnumAdapterByGpuPreference" not in private, "hardware override")
    return (private.replace("use super::{", guarded+"use super::{", 1)
            .replace(driver, "D3D_DRIVER_TYPE_WARP").replace(point, point+verify))


def warp_manifest(project):
    folder = project / "recorder"
    rel = Path(os.path.relpath(ROOT, folder)).as_posix()
    text = checked(ROOT / "crates/recorder/Cargo.toml").read_text("utf-8")
    workspace = tomllib.loads(checked(ROOT / "Cargo.toml").read_text("utf-8"))["workspace"]
    for key in ("version", "license", "publish", "rust-version", "edition"):
        text = text.replace(f"\n{key}.workspace = true", f"\n{key} = {json.dumps(workspace['package'][key])}")
    for name in ("capture", "media", "platform", "worker"):
        text = text.replace(f"lexift-{name}.workspace = true",
                            f'lexift-{name} = {{path="{rel}/crates/{name}"}}')
    text = text.replace("[lints]\nworkspace = true", '[lints.rust]\nunsafe_op_in_unsafe_fn = "deny"')
    doc = tomllib.loads(text)
    require("workspace" not in text and doc["package"]["name"] == "lexift-recorder" and
            doc["package"]["version"] == workspace["package"]["version"] and
            doc["package"]["publish"] is False and doc["package"]["rust-version"] == workspace["package"]["rust-version"]
            and doc["lints"]["rust"] == workspace["lints"]["rust"], "recorder manifest changed")
    return text


def stage_warp(project, inputs):
    folder = directory(project / "recorder")
    write(folder / "Cargo.toml", warp_manifest(project).encode())
    change = None
    for name in sorted(inputs):
        if not name.startswith("crates/recorder/src/"):
            continue
        require(re.fullmatch(r"crates/recorder/src/[\w/]+[.]rs", name), "unexpected recorder source")
        relative = Path(name).relative_to("crates/recorder")
        parent = folder
        for part in relative.parent.parts:
            parent /= part
            if not parent.exists():
                directory(parent)
            checked(parent, folder=True)
        data = checked(ROOT / name).read_bytes()
        require(hashlib.sha256(data).hexdigest() == inputs[name], "recorder source changed")
        if name.endswith("/windows/capture.rs"):
            source = data.decode("utf-8").replace("\r\n","\n")
            patched = warp_reader(source)
            change = "".join(difflib.unified_diff(source.splitlines(True), patched.splitlines(True),
                                                  "production/"+name, "isolated/"+name))
            data = patched.encode()
        write(folder / relative, data)
    require(change, "no isolated reader")
    write(project.parent / "warp.diff", change.encode())
    return {"driver_patch":digest(project.parent / "warp.diff"), "private_manifest":digest(folder / "Cargo.toml")}


def manifest(folder, adapter=None, accounting=True, *, cycles=True):
    require(adapter is None or (isinstance(adapter,str) and adapter in ADAPTERS), "unsupported adapter experiment")
    feature = "" if adapter not in GPU else ', "' + GPU[adapter] + '"'
    jobs = ',"Win32_Security","Win32_System_Threading","Win32_System_JobObjects"' if accounting else ""
    if accounting and cycles:
        jobs += ',"Win32_System_WindowsProgramming"'
    rel = Path(os.path.relpath(ROOT, folder)).as_posix()
    recorder = "recorder" if adapter == "warp" else rel + "/crates/recorder"
    return f"""[workspace]
resolver = "3"
members = ["core"]

[workspace.package]
version = "0.0.1-rc.18"
license = "GPL-3.0-only"
edition = "2024"

[package]
name = "lexift-r10-isolated"
version = "0.0.0"
edition = "2024"
publish = false

[dependencies]
lexift-core = {{path="core"}}
lexift-capture = {{path="{rel}/crates/capture"}}
lexift-recorder = {{path="{recorder}", features=["native-tests"{feature}]}}
lexift-media = {{path="{rel}/crates/media", features=["native-tests"]}}
windows = {{version="=0.62.2", features=["Win32_UI_HiDpi","Win32_UI_WindowsAndMessaging","Win32_Graphics_Gdi","Win32_System_WinRT","Win32_System_LibraryLoader"{jobs}]}}
tracing = "=0.1.44"
serde_json = "1"

[patch.crates-io]
accesskit_windows = {{path="{rel}/third_party/accesskit_windows"}}

[profile.release]
strip = "debuginfo"
"""


def write_core(folder):
    directory(folder)
    entries = git("ls-tree", "-r", "--full-tree", COMMIT, CORE).decode().splitlines()
    require(len(entries) == 105, "core manifest")
    for row in entries:
        mode, kind, oid, name = row.split()
        require(mode == "100644" and kind == "blob" and
                re.fullmatch(CORE + r"/(?:src/[\w/]+\.rs|Cargo\.toml)", name), "core allowlist")
        part = Path(name).relative_to(CORE)
        mkdir = folder
        for segment in part.parts[:-1]:
            mkdir /= segment
            if not mkdir.exists():
                directory(mkdir)
            checked(mkdir, folder=True)
        write(folder / part, original(name, oid))


def gui_header(data):
    """Only the same x64 Windows GUI subsystem as the Release application."""
    at = int.from_bytes(data[60:64], "little")
    return (data[:2] == b"MZ" and 64 <= at <= len(data)-94 and
            data[at:at+6] == b"PE\0\0\x64\x86" and
            int.from_bytes(data[at+20:at+22], "little") >= 70 and
            data[at+24:at+26] == b"\x0b\x02" and data[at+92:at+94] == b"\x02\0")


def check_image(path):
    with checked(path).open("rb") as program:
        require(gui_header(program.read(4096)), "not the x64 GUI subsystem")


def snapshot():
    inputs = [ROOT / "Cargo.lock", ROOT / "Cargo.toml"]
    for parent in ACTUAL:
        directory_path = checked(ROOT / parent, folder=True)
        inputs.append(directory_path / "Cargo.toml")
        if (directory_path / "build.rs").exists():
            inputs.append(directory_path / "build.rs")
        inputs.extend((directory_path / "src").rglob("*.rs"))
    inputs.extend(HERE / item for item in ("prepare.py", "sample.rs.in", "adapters.rs.in", "accounting.rs.in",
                                           "measure.py", "review.py", "check.py"))
    inputs.extend(HERE.parent / item for item in ("Surface.cs", "source.ps1", "verify.py", "compare.py"))
    result = {item.relative_to(ROOT).as_posix(): digest(item) for item in inputs}
    # No production reader, audio endpoint or real pointer may enter the worker.
    reader = checked(ROOT / "crates/recorder/src/windows/capture.rs").read_text("utf-8")
    require('#[cfg(not(feature = "native-tests"))]\n        let item: GraphicsCaptureItem = unsafe { interop.CreateForMonitor' in reader
            and 'include_cursor: !clean && !cfg!(feature = "native-tests")' in reader
            and 'interop.CreateForWindow(super::guarded::window(info.rcMonitor)?)' in reader, "Next WGC guard")
    service = checked(ROOT / "crates/recorder/src/windows/mod.rs").read_text("utf-8")
    require('#[cfg(feature = "native-tests")]\n#[path = "synthetic.rs"]\nmod audio_source;' in service, "Next audio guard")
    return result


def lock_compatible(folder):
    # An isolated workspace prunes unused packages. Do not accept even one
    # changed registry version or archive checksum from the offline resolver.
    current, staged = [tomllib.loads(checked(p / "Cargo.lock").read_text("utf-8"))["package"]
                       for p in (ROOT, folder)]
    def registry(packages):
        return {(p["name"], p["version"], p["source"], p["checksum"]) for p in packages if "source" in p}
    require(registry(staged) <= registry(current), "changed external dependency")
    local = {p["name"] for p in staged if "source" not in p}
    require(local == {"lexift-r10-isolated", "lexift-core", "lexift-capture", "lexift-media",
                      "lexift-platform", "lexift-recorder", "lexift-worker", "accesskit_windows"}, "unexpected crate")
    return digest(folder / "Cargo.lock")


def build(adapter=None):
    require(sys.platform == "win32", "Windows only")
    platform, changes = modules()
    initial = snapshot()
    for part in ("target", "target/m14", "target/m14/legacy"):
        parent = ROOT / part
        if not parent.exists():
            directory(parent)
        checked(parent, folder=True)
    root = directory(BASE / uuid.uuid4().hex)
    print("legacy-build", root.name, flush=True)
    project = directory(root / "project")
    src = directory(project / "src")
    directory(src / "screen_recording")
    directory(src / "screen_capture")
    write_core(project / "core")
    write(project / "LICENSE", original("LICENSE", "f288702d2fa16d3cdf0035b15a9fcbc552cd88e7"))
    write(root / "legacy.diff", changes.encode())
    for name, body in platform.items():
        write(src / name, body.encode())
    write(src / "main.rs", checked(HERE / "sample.rs.in").read_bytes())
    write(src / "adapters.rs", checked(HERE / "adapters.rs.in").read_bytes())
    write(src / "accounting.rs", checked(HERE / "accounting.rs.in").read_bytes())
    driver = stage_warp(project, initial) if adapter == "warp" else {}
    requested = manifest(project, adapter)
    write(project / "Cargo.toml", requested.encode())
    write(project / "Cargo.lock", checked(ROOT / "Cargo.lock").read_bytes())
    sources = {p.relative_to(project).as_posix(): digest(p) for p in project.rglob("*.rs")}
    selection = {} if adapter is None else {"adapter": adapter, **driver}
    entry(root / "source.json", dict(archive=COMMIT, platform=BLOBS, inputs=initial, generated=sources, **selection))
    temp = directory(root / "tmp")
    env = dict(os.environ, TEMP=str(temp), TMP=str(temp), CARGO_NET_OFFLINE="true",
               CARGO_TARGET_DIR=str(root / "output"))
    for name in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER"):
        env.pop(name, None)
    # Resolve once against the supplied lock, then compile strictly offline.
    subprocess.run(["cargo", "tree", "--offline", "-p", "lexift-r10-isolated"], cwd=project,
                   env=env, check=True, stdout=subprocess.DEVNULL)
    lock = lock_compatible(project)
    subprocess.run(["cargo", "build", "--release", "--offline", "--locked", "-j", "1",
                    "-p", "lexift-r10-isolated", "--bin", "lexift-r10-isolated"], cwd=project,
                   env=env, check=True)
    require(snapshot() == initial and lock_compatible(project) == lock and
            (not driver or (digest(root / "warp.diff") == driver["driver_patch"] and
                            digest(project / "recorder/Cargo.toml") == driver["private_manifest"])) and
            checked(project / "Cargo.toml").read_text("utf-8") == requested and
            all(digest(project / p) == expected for p, expected in sources.items()), "source changed")
    # Cargo may hard-link its bin to deps. Copy once to a fresh single-link executable.
    linked = root / "output/release" / EXE
    checked(linked.parent, folder=True)
    require(not linked.is_symlink() and linked.is_file() and
            not getattr(linked.lstat(), "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT,
            "invalid build image")
    with linked.open("rb") as source, checked(root / EXE, fresh=True).open("xb") as destination:
        shutil.copyfileobj(source, destination)
    check_image(root / EXE)
    entry(root / "build.json", dict(old=COMMIT, inputs=digest(root / "source.json"), executable=digest(root / EXE),
                                   patch=digest(root / "legacy.diff"), lock=lock, **selection,
                                   compiler=subprocess.check_output(["rustc", "-V"], cwd=project).decode().strip()))
    print("ready", root.name)


if __name__ == "__main__":
    variant = None
    if len(sys.argv)==4 and sys.argv[1:3]==["--build","--adapter"] and sys.argv[3] in ADAPTERS:
        variant=sys.argv[3]
    elif sys.argv[1:] != ["--build"]:
        raise SystemExit("use --build [--adapter baseline|low-power|output|warp]")
    try:
        build(variant)
    except Exception as error:
        raise SystemExit("build failed " + (str(error) if isinstance(error, ValueError) else type(error).__name__))
