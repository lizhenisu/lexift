"""Read-only negative controls for a previously audited release. No app execution."""
from __future__ import annotations

from pathlib import Path
import json
import os
import re
import subprocess
import sys
from types import SimpleNamespace
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from graph import AuditError, OUT, OVERRIDES, ROOT, load, require_production, sha, verify_override
from notices import verify_spdx
from pe import MEDIA_FILES, OCR_FILES, analyze
from assets import backend_changes, reviewed_inputs
from audit import load_ocr_dependencies


class BackendNotesTests(unittest.TestCase):
    def test_only_local_platform_changes_come_from_the_provided_book(self):
        graph = SimpleNamespace(external={
            "gpui-pre-windows-1": SimpleNamespace(meta={"name": "gpui-pre-windows"}, checksum=None),
            "gpui-pre-d3d11-1": SimpleNamespace(meta={"name": "gpui-pre-d3d11"}, checksum="verified"),
            "other-1": SimpleNamespace(meta={"name": "other"}, checksum=None),
        })
        book = SimpleNamespace(graph=graph, exceptions={})
        with self.assertRaises(AuditError):
            list(backend_changes(book))
        book.exceptions["gpui-pre-windows-1"] = {"change": " "}
        with self.assertRaises(AuditError):
            list(backend_changes(book))
        book.exceptions["gpui-pre-windows-1"] = {"change": "Cursor refresh"}
        self.assertEqual(list(backend_changes(book)), ["gpui-pre-windows-1   |   Cursor refresh"])


class DistributionTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.report = load(OUT/"audit.json")
        cls.deps = load(OUT/"dependencies.json")
        cls.binary = Path(os.environ.get("LEXIFT_AUDIT_BINARY", ROOT/"target/windows-static/x86_64-pc-windows-msvc/release/lexift-next.exe"))
        cls.image = cls.binary.read_bytes()
        cls.version = cls.report["pe"]["version"]
        cls.app_version = cls.version["ProductVersion"]

    def test_executable_and_documents_match(self):
        self.assertEqual(self.report["status"], "passed")
        self.assertEqual(sha(self.image).upper(), self.report["binary"]["sha256"])
        self.assertEqual(sha((OUT/"dependencies.json").read_bytes()), self.report["notices"]["dependencies_sha256"])
        self.assertEqual(sha((OUT/"THIRD-PARTY-NOTICES.txt").read_bytes()), self.report["notices"]["sha256"])
        self.assertEqual(len(self.deps), self.report["cargo"]["third_party"])

    def test_all_documents_are_indexed(self):
        body = (OUT/"THIRD-PARTY-NOTICES.txt").read_text("utf-8-sig")
        labels = re.findall(r"(?m)^\[(N[0-9A-F]{10})\]$", body)
        self.assertEqual(len(labels), self.report["notices"]["documents"])
        self.assertEqual(len(labels), len(set(labels)))
        helper = self.report.get("installer_helper") or {}
        for entry in self.deps + helper.get("dependencies", []):
            self.assertIn(entry["name"] + " " + entry["version"] + "   |   " + entry["spdx"], body)
            self.assertTrue(entry["documents"] and set(entry["documents"].values()) <= set(labels))
        self.assertIn("The Chromium Authors", body)
        self.assertIn("Cole Bemis", body)

    def test_no_personal_paths_in_output(self):
        for name in ("THIRD-PARTY-NOTICES.txt", "audit.json", "dependencies.json"):
            text = (OUT/name).read_text("utf-8-sig")
            self.assertIsNone(re.search(r"(?i)\b[A-Z]:[\\/]+users[\\/]+", text))

    def test_reject_wrong_digest_before_writing(self):
        before = sha((OUT/"audit.json").read_bytes())
        bad = ("1" if not sha(self.image).startswith("1") else "0")*64
        result = subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-File",
                                 str(ROOT/"scripts/distribution/audit.ps1"), "-Binary", str(self.binary),
                                 "-ExpectedSha256", bad], capture_output=True, timeout=20)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(b"does not match", result.stderr + result.stdout)
        self.assertEqual(sha((OUT/"audit.json").read_bytes()), before)

    def test_reject_diagnostic_features(self):
        for name, feature in [("lexift-next", "native-tests"), ("lexift-platform", "native-tests"),
                              ("lexift-next", "pointer-proof"), ("lexift-desktop-capture", "pointer-proof"),
                              ("lexift-next", "window-pointer-proof"),
                              ("lexift-desktop-capture", "window-pointer-proof"),
                              ("lexift-recorder", "prepare-profile"), ("lexift-recorder", "heap-stats"),
                              ("lexift-recorder", "adapter-profile"), ("lexift-recorder", "adapter-low-power"),
                              ("lexift-recorder", "adapter-output"),
                              ("lexift-next", "heap-stats"), ("accesskit_windows", "retirement-stats"),
                              ("gpui-kit", "test-support")]:
            with self.assertRaises(AuditError):
                require_production(name, [feature], name.startswith("lexift"))

    def test_locally_modified_components_have_the_reviewed_source_and_licenses(self):
        entries = {e["name"] + "-" + e["version"]: e for e in self.deps if e["source"].startswith("third_party/")}
        self.assertEqual(set(entries), set(OVERRIDES))
        book = (OUT / "THIRD-PARTY-NOTICES.txt").read_text("utf-8-sig")
        for key, entry in entries.items():
            with self.subTest(key=key):
                name, version = entry["name"], entry["version"]
                root = ROOT / entry["source"]
                review = verify_override(name, version, root)
                self.assertEqual(entry["review"]["tree_sha256"], review["tree_sha256"])
                self.assertEqual(entry["review"]["archive_sha256"], review["archive_sha256"])
                self.assertEqual(entry["git_revision"], review["revision"])
                self.assertIn(review["change"], book)
                with self.assertRaises(AuditError):
                    verify_override(name, version, root.parent)
                with self.assertRaises(AuditError):
                    verify_override(name, "0.0.0", root)

    def test_reject_unknown_licenses_and_missing_bodies(self):
        with self.assertRaises(AuditError):
            verify_spdx("fixture", "LicenseRef-Missing", ["MIT"])
        with self.assertRaises(AuditError):
            verify_spdx("fixture", "MIT", ["MIT"])

    def test_reject_in_memory_probe_and_unknown_dll(self):
        fake = (self.image + b"\x00LEXIFT_TEST_CLIPBOARD_NONCE\x00unknown-module.dll\x00"
                + "\x00unknown-wide.dll\x00".encode("utf-16le"))
        result = analyze(fake, self.version, self.app_version)
        self.assertIn("LEXIFT_TEST_CLIPBOARD_NONCE", result["diagnostic_markers"])
        self.assertIn("unknown-module.dll", result["unclassified"])
        self.assertIn("unknown-wide.dll", result["unclassified"])
        self.assertTrue(result["issues"])

    def test_reject_desktop_proof_markers_in_either_string_encoding(self):
        probes = (
            "record-ink", "stroke_bins", "reject-ink-confirmation", "ink-denied.json", "lexift-pin-reveal",
            "--recording-pointer-proof", "LEXIFT_POINTER_PROOF_ID", "lexift-next-pointer-proof.exe",
            "--recording-window-pointer-proof", "pointer-proof-arm-window-", "LexiftNextWindowCursorProof",
            "--recording-prepare-only", "LXPREP01", "prepared 24 released 24", "soak-bytes", "soak-optimize",
            "record-timing", "record-device-timeout",
            "LEXIFT_TEST_APPROVED_TRANSLATION", "LexiftNext.Verification.v1/", "LexiftNext.Input.v1/",
            "LEXIFT_VERIFIED_LM_GUEST", "local-check.jsonl", "studio_guest.rs", "lexift-verified-qwen",
            "LEXIFT_PLAYBACK_SELF_ONLY", "LEXIFT_PLAYBACK_PULSE_CONSENT", "preview-self-loopback",
            "r10-gpu-baseline", "r10-gpu-low-power", "r10-gpu-output",
            "pointer-proof-arm-", "pointer-proof-ready", "pointer-proof-clip.mp4", "pointer-proof-complete.json",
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
            "ink-interrupted.txt", "adapter-settings.json", "adapter-both.json", "adapter-panel.json",
            "allocations.jsonl", "committed_regions", "large_bytes",
            "panel-recovery.json", "panel-initial.json", "lexift-scroll-copy-timeout",
        )
        for codec in ("utf8", "utf-16le"):
            with self.subTest(codec=codec):
                test_image = self.image + "\0".join(probes).encode(codec)
                report = analyze(test_image, self.version, self.app_version)
                self.assertTrue(set(probes).issubset(report["diagnostic_markers"]))
                self.assertTrue(report["issues"])

    def test_optional_ocr_catalog_names_are_never_direct_imports(self):
        catalog = load_ocr_dependencies()
        self.assertEqual({entry["name"] for entry in catalog["runtime"]}, OCR_FILES)
        self.assertFalse(catalog["bundled"])
        modules = {row["dll"] for row in self.report["pe"]["imports"]}
        self.assertTrue(modules.isdisjoint(OCR_FILES))
        self.assertEqual(set(self.report["pe"]["optional_ocr_names"]), OCR_FILES)
        # Preserve import table offsets and use a non-mandatory DLL name.
        original = next(name for name in modules if name.startswith("api-ms-") and len(name) > 23)
        replacement = b"onnxruntime.dll".ljust(len(original), b"\x00")
        fake = self.image.replace(original.encode(), replacement)
        self.assertNotEqual(sha(self.image), sha(fake))
        result = analyze(fake, self.version, self.app_version)
        self.assertIn("onnxruntime.dll", result["unclassified"])

    def test_helper_refuses_unreviewed_package_resources(self):
        manifest = ROOT/"crates/ocr/src/assets.json"
        package = SimpleNamespace(files=[manifest], root=ROOT, meta={"name": "ort"})
        graph = SimpleNamespace(external={"ort": package})
        with self.assertRaises(AuditError):
            reviewed_inputs(graph, helper=True)
        package.files = [ROOT/"src/value/impl_tensor/other.ort"]
        with self.assertRaises(AuditError):
            reviewed_inputs(graph, helper=False)

    def test_media_is_optional_and_excluded_from_both_import_tables(self):
        pe = self.report["pe"]
        self.assertEqual(set(pe["optional_media_names"]), MEDIA_FILES)
        self.assertTrue({entry["dll"] for entry in pe["imports"]}.isdisjoint(MEDIA_FILES))
        source = next(row["dll"] for row in pe["imports"]
                      if row["dll"].startswith("api-ms-") and len(row["dll"]) >= 24)
        for name in sorted(MEDIA_FILES):
            with self.subTest(name=name):
                fake = self.image.replace(source.encode(), name.encode().ljust(len(source), b"\x00"))
                self.assertNotEqual(sha(self.image), sha(fake))
                bad = analyze(fake, self.version, self.app_version)
                self.assertIn(name, bad["unclassified"])
                self.assertNotIn(name, bad["optional_media_names"])

    def test_missing_media_probe_must_not_ship(self):
        marker = "LexiftFixtureAbsentMedia.dll"
        data = self.image + ("\x00"+marker+"\x00").encode("utf-16le")
        result = analyze(data, self.version, self.app_version)
        self.assertIn(marker, result["diagnostic_markers"])
        self.assertIn(marker.lower(), result["unclassified"])

    def test_removal_helper_can_name_only_ocr_payloads(self):
        helper = self.report.get("installer_helper")
        if helper:
            pe = helper["pe"]
            self.assertEqual(set(pe["optional_ocr_names"]), OCR_FILES)
            self.assertEqual(pe["optional_media_names"], [])
            names = {entry["dll"] for entry in pe["imports"]}
            self.assertTrue(names.isdisjoint(MEDIA_FILES | OCR_FILES))
            self.assertFalse(pe["unclassified"])
        # Use the main PE as a negative control for a helper referring to
        # optional media modules, without altering a file on disk.
        metadata = {**self.version, "FileDescription": "Lexift Next Deployment Helper",
                    "OriginalFilename": "lexift-deploy.exe", "InternalName": "LexiftDeploy"}
        classified = analyze(self.image, metadata, self.app_version, helper=True)
        self.assertTrue(MEDIA_FILES <= set(classified["unclassified"]))
        self.assertTrue(OCR_FILES.isdisjoint(classified["unclassified"]))

    def test_helper_has_distinct_identity_at_the_same_package_version(self):
        helper = self.report.get("installer_helper")
        if helper:
            self.assertTrue(helper["pe"]["has_version_resource"])
            self.assertEqual(helper["package_version"], self.app_version)
            self.assertEqual(helper["pe"]["version"]["FileVersion"], self.app_version)
            self.assertEqual(helper["pe"]["version"]["OriginalFilename"], "lexift-deploy.exe")
        metadata = {**self.version, "FileDescription": "Lexift Next Deployment Helper",
                    "OriginalFilename": "lexift-deploy.exe", "InternalName": "LexiftDeploy"}
        variants = ({}, self.version, {**metadata, "ProductVersion": "0.0.0"},
                    {**metadata, "FileMajorPart": -1}, {**metadata, "IsDebug": True})
        for version in variants:
            with self.subTest(version=version), self.assertRaises(AuditError):
                analyze(self.image, version, self.app_version, helper=True)

    def test_reject_invalid_version_and_subsystem(self):
        with self.assertRaises(AuditError):
            analyze(self.image, {**self.version, "ProductVersion": "0.0.0"}, self.app_version)
        pe = int.from_bytes(self.image[60:64],"little")
        index = pe + 24 + 68
        fake = self.image[:index] + b"\x03\x00" + self.image[index+2:]
        with self.assertRaises(AuditError):
            analyze(fake, self.version, self.app_version)


if __name__ == "__main__":
    unittest.main(verbosity=2)
