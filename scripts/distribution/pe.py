"""Read PE headers, normal and delay imports without loading executable code."""
from __future__ import annotations

import os
import re
import struct

from graph import ROOT, require


SYSTEM = set("""
advapi32 bcrypt bcryptprimitives combase comctl32 d3d11 dcomp dbghelp dwmapi
dwrite dxgi gdi32 gdiplus icuuc imm32 kernel32 ktmw32 ntdll ole32 oleaut32
propsys shell32 uiautomationcore user32 userenv winmm
avrt crypt32 secur32 ws2_32
""".split())

# These are names referenced at run time, not link-time dependencies.
# In particular, OCR must remain usable as an optional, verified download.
RUNTIME_NAMES = {"graphicscapture.dll", "mscoree.dll", "uxtheme.dll"}
OCR_FILES = {"onnxruntime.dll", "onnxruntime_providers_shared.dll"}
MEDIA_FILES = {"mfplat.dll", "mfreadwrite.dll"}

TEST_STRINGS = (
    "--test-profile", "--test-live-clipboard", "--test-fail-link", "--test-fail-startup",
    "--test-fail-tray", "--probe", "LEXIFT_TEST_CLIPBOARD_NONCE", "LexiftNext.Clipboard.Handoff.",
    "LexiftNext.Clipboard.Test.", "LexiftNext.Test.Live.", "LexiftNext.Test.Opaque.",
    "LexiftNext.Test.", "live-passive", "live-acquire", "retirement-stats",
    "SEL-7K3-ABCD", "CLIP-NEW-123456", "lexift-next-probe.exe",
    "text-copy-delay", "text-copy-released", "text-copy-retired", "text-wrapped",
    "lexift.invalid/part-", "recording-images", "--ocr-window-source",
    "LexiftFixtureAbsentMedia.dll", "record-missing-media", "picture-copy-ready",
    "picture-copy-delay", "picture-copy-cancelled", "picture-copy-timeout",
    "save-focus-delay", "save-focus-ready", "save-focus-cancelled", "save-focus-release",
    "save-focus-released", "save-focus-timeout",
    "preview-delay-discard", "preview-delay-resume", "preview-delay-arm",
    "preview-delay-held", "preview-delay-release", "preview-delay-released",
    "preview-delay-cancelled", "preview-delay-timeout",
    "live-retirement-arm", "live-retirement-closed", "live-retirement-exit", "live-retirement-unverified",
    "ocr-region-proof", "unexpected-pixels", "stale-return", "mask-ocr-proof",
    "current-return",
    "compoundhandoff-", "ime-handoff-",
    "exit-waiting-for-settings", "exitwrite-", "save-attempt-", "hold-save",
    "release-save", "scroll-loss-probe", "scroll-loss-selection",
    "scroll-loss-elsewhere", "scroll-loss-unverified", "scroll-loss-read",
    "scroll-loss-stitch",
    "picture-fault", "empty-clipboard", "lexift-pin-reveal", "record-ink", "stroke_bins",
    "--recording-pointer-proof", "LEXIFT_POINTER_PROOF_ID", "lexift-next-pointer-proof.exe",
    "--recording-window-pointer-proof", "pointer-proof-arm-window-", "LexiftNextWindowCursorProof",
    "--recording-prepare-only", "LXPREP01", "prepared 24 released 24", "soak-bytes", "soak-optimize",
    "record-timing", "record-device-timeout",
    "LEXIFT_TEST_APPROVED_TRANSLATION", "LexiftNext.Verification.v1/", "LexiftNext.Input.v1/",
    "LEXIFT_VERIFIED_LM_GUEST", "local-check.jsonl", "studio_guest.rs", "lexift-verified-qwen",
    "LEXIFT_PLAYBACK_SELF_ONLY", "LEXIFT_PLAYBACK_PULSE_CONSENT", "preview-self-loopback",
    "r10-gpu-baseline", "r10-gpu-low-power", "r10-gpu-output",
    "pointer-proof-arm-", "pointer-proof-ready", "pointer-proof-clip.mp4", "pointer-proof-complete.json",
    "reject-ink-confirmation", "ink-denied.json", "ink-interrupted.txt",
    "adapter-settings.json", "adapter-both.json", "adapter-panel.json",
    "allocations.jsonl", "committed_regions", "large_bytes",
    "panel-recovery.json", "panel-initial.json",
    "lexift-scroll-copy-delay", "lexift-scroll-copy-ready", "lexift-scroll-copy-cancelled",
    "lexift-scroll-copy-stale", "lexift-scroll-copy-timeout",
    "LEXIFT_DIAGNOSTIC_PROBE", "LEXIFT_DIAGNOSTIC_MODE", "DO-NOT-LOG",
)


def kind(name):
    base = name.lower().removesuffix(".dll")
    if base in SYSTEM:
        return "windows"
    if re.fullmatch(r"api-ms-win-crt-[a-z0-9-]+", base):
        return "windows-ucrt"
    if re.fullmatch(r"(?:api|ext)-ms-win-[a-z0-9-]+", base):
        return "windows-contract"
    if re.fullmatch(r"(?:vcruntime|msvcp|concrt|vcomp|mfc)[0-9]{3}[\w]*", base):
        return "vc-redist"
    return "unknown"


def analyze(data: bytes, version: dict, app_version: str, *, helper=False):
    def read(fmt, pos):
        return struct.unpack_from("<" + fmt, data, pos)
    def dword(pos):
        return read("I", pos)[0]

    require(data[:2] == b"MZ", "Not a Windows executable")
    pe = dword(60)
    require(data[pe:pe+4] == b"PE\x00\x00", "Invalid PE signature")
    machine, count, _, _, _, opt_size, flags = read("HHIIIHH", pe+4)
    opt = pe+24
    require(machine == 0x8664 and flags & 2 and not flags & 0x2000, "Expected x64 executable")
    require(read("H", opt)[0] == 0x20B and 1 <= count <= 96, "Invalid PE32+ header")
    require(opt_size >= 112 + 14*8 and dword(opt+108) >= 14, "Missing PE directories")
    require(read("H", opt+68)[0] == 2, "Expected Windows GUI subsystem")
    image_base = read("Q", opt+24)[0]
    sections = []
    for i in range(count):
        pos = opt + opt_size + i*40
        _, start, size, raw = read("IIII", pos+8)
        require(raw+size <= len(data), "Section out of bounds")
        sections.append((start, start+size, raw))

    def offset(rva):
        for first, end, raw in sections:
            if first <= rva < end:
                return raw + rva - first
        raise ValueError("Unmapped PE RVA")

    def text(rva):
        pos = offset(rva)
        stop = data.index(b"\x00", pos, pos+512)
        return data[pos:stop].decode("ascii")

    def directory(i):
        return read("II", opt+112 + 8*i)

    imports = []
    expected = {1: 20, 13: 32}
    for index, stride in expected.items():
        rva, length = directory(index)
        if not rva:
            continue
        base = offset(rva)
        require(0 < length <= 512*stride, "Invalid PE import directory length")
        for i in range(length // stride):
            pos = base + i*stride
            if not any(data[pos:pos+stride]):
                break
            if index == 1:
                name, entries = dword(pos+12), dword(pos) or dword(pos+16)
            else:
                adjustment = 0 if dword(pos) & 1 else image_base
                name, entries = dword(pos+4) - adjustment, dword(pos+16) - adjustment
            dll = text(name).lower()
            require(re.fullmatch(r"[a-z0-9_.-]+\.dll", dll), "Unexpected DLL name")
            ptr = offset(entries)
            functions = []
            for j in range(32768):
                value = read("Q", ptr+j*8)[0]
                if value == 0:
                    break
                functions.append(f"#{value & 0xffff}" if value >> 63 else text(value+2))
            else:
                raise ValueError("Unterminated import thunk table")
            imports.append({"dll": dll, "class": kind(dll), "delayed": index == 13,
                            "functions": sorted(functions)})
        else:
            raise ValueError("Unterminated PE import table")

    ids = set()
    if directory(2)[0]:
        resources = offset(directory(2)[0])
        entries = sum(read("HH", resources+12))
        require(0 < entries <= 128, "Invalid PE resource count")
        ids = {dword(resources+16+8*i) for i in range(entries)}
    require(16 in ids, "Missing Windows version resource")
    require(helper or {3, 14}.issubset(ids), "Missing application icon or icon group")
    desired = {
        "FileDescription": "Lexift Next Deployment Helper" if helper else "Lexift Next",
        "ProductName": "Lexift Next",
        "OriginalFilename": "lexift-deploy.exe" if helper else "lexift-next.exe",
        "InternalName": "LexiftDeploy" if helper else "LexiftNext",
        "FileVersion": app_version, "ProductVersion": app_version, "IsDebug": False,
    }
    require(all(version.get(k) == v for k, v in desired.items()), "Missing or incorrect Windows version metadata")
    numeric = [int(a) for a in app_version.split("-")[0].split("+")[0].split(".")]
    require([version.get("File"+key+"Part") for key in ("Major", "Minor", "Build")] == numeric,
            "Numerical file version does not match Cargo")
    all_imports = {i["dll"] for i in imports}
    required = {"kernel32.dll", "advapi32.dll"} if helper else {"kernel32.dll", "user32.dll", "d3d11.dll", "uiautomationcore.dll"}
    require(required <= all_imports, "Incomplete Windows import table")
    dll_strings = {m.group().decode().lower() for m in re.finditer(rb"[\w.-]{2,64}\.dll\b", data, re.I)}
    dll_strings.update(m.group().decode("utf-16le").lower() for m in re.finditer(
        rb"(?:[\w.-]\x00){2,64}\.\x00d\x00l\x00l\x00", data, re.I))
    literals = sorted(dll_strings - all_imports)
    # Removal verifies the exact file names and digests of installed OCR
    # packs. Only the main application may refer to Media Foundation.
    # None of these names belong in the normal or delay import tables.
    reviewed_names = RUNTIME_NAMES | OCR_FILES
    if not helper:
        reviewed_names = reviewed_names | MEDIA_FILES
    unknown = sorted(n for n in (all_imports | (set(literals) - reviewed_names)) if kind(n) == "unknown")
    crt = sorted(n for n in all_imports if kind(n) == "vc-redist")
    markers = [m for m in TEST_STRINGS if m.encode() in data or m.encode("utf-16le") in data]
    local_roots = {s.casefold().rstrip("\\/") for s in [os.environ.get("USERPROFILE",""), str(ROOT)] if s}
    paths = {p for home in local_roots for p in (home, home.replace("\\","/"))}
    lower = data.lower()
    hits = sum(lower.count(p.encode(enc)) for p in paths for enc in ["utf8","utf-16le"])
    issues = []
    if hits:
        issues.append("Build-machine paths are present in the executable")
    if crt:
        issues.append("Non-system Visual C++ runtime required: " + ", ".join(crt))
    if markers:
        issues.append("Diagnostic markers are present")
    if unknown:
        issues.append("Unreviewed DLL references: " + ", ".join(unknown))
    return {
        "architecture": "x86_64", "format": "PE32+", "subsystem": "Windows GUI",
        "has_icon": {3,14} <= ids, "has_version_resource": 16 in ids,
        "version": version, "direct_import_count": len(all_imports),
        "imports": sorted(imports, key=lambda x: (x["dll"], x["delayed"])),
        "additional_dll_strings": literals, "unclassified": unknown,
        "optional_ocr_names": sorted(set(literals) & OCR_FILES),
        "optional_media_names": sorted(set(literals) & MEDIA_FILES),
        "visual_cpp_redistributable": crt, "diagnostic_markers": markers,
        "build_machine_path_matches": hits, "issues": issues,
    }
