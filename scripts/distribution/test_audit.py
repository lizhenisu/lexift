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
from graph import AuditError, OUT, ROOT, load, require_production, sha
from notices import verify_spdx
from pe import OCR_FILES, analyze
from assets import reviewed_inputs
from audit import load_ocr_dependencies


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
                              ("lexift-next", "heap-stats"), ("accesskit_windows", "retirement-stats"),
                              ("gpui-kit", "test-support")]:
            with self.assertRaises(AuditError):
                require_production(name, [feature], name.startswith("lexift"))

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
