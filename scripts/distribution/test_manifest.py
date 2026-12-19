"""Opt-in offline checks against a pair of immutable Release artifacts."""
from __future__ import annotations

import argparse
from pathlib import Path
import struct
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from windows_manifest import AuditError, image_key, manifest_key, verify


class ManifestTests(unittest.TestCase):
    original: bytes
    packaged: bytes

    @classmethod
    def setUpClass(cls):
        if not hasattr(cls, "original") or not hasattr(cls, "packaged"):
            raise unittest.SkipTest("provide the original and staged executables on the command line")
        cls.resources, cls.xml = image_key(cls.packaged)

    def test_only_the_long_path_setting_is_added(self):
        result = verify(self.original, self.packaged)
        self.assertEqual(result["dpi"], "PerMonitorV2")
        self.assertTrue(result["long_paths"])
        self.assertGreaterEqual(result["unchanged_resources"], 11)
        self.assertGreaterEqual(result["unchanged_sections"], 4)

    def test_app_settings_are_mandatory(self):
        for source, substitute in [(b"longPathAware", b"otherSetting"),
                                   (b"PerMonitorV2", b"System"),
                                   (b"asInvoker", b"requireAdministrator"),
                                   (b'uiAccess="false"', b'uiAccess="true"'),
                                   (b"SegmentHeap", b"OtherHeap"),
                                   (b"Common-Controls", b"Missing")]:
            with self.subTest(source=source):
                self.assertIn(source, self.xml)
                with self.assertRaises(AuditError):
                    manifest_key(self.xml.replace(source, substitute), required=True)

    def test_appended_bytes_are_not_permitted(self):
        with self.assertRaises(AuditError):
            image_key(self.packaged + b"unexpected")

    def test_code_and_icon_changes_are_rejected(self):
        pe = struct.unpack_from("<I", self.packaged, 60)[0]
        first = struct.unpack_from("<I", self.packaged, pe+24+60)[0]
        icon = next(value for key, value in self.resources[2].items() if key[0] == 3)
        pos = self.packaged.index(icon) + len(icon) // 2
        self.assertGreater(pos, first)
        for offset in [first+16, pos]:
            with self.subTest(offset=offset):
                copy = bytearray(self.packaged)
                copy[offset] ^= 1
                with self.assertRaises(AuditError):
                    verify(self.original, copy)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("original", type=Path)
    parser.add_argument("staged", type=Path)
    args = parser.parse_args()
    ManifestTests.original = args.original.read_bytes()
    ManifestTests.packaged = args.staged.read_bytes()
    unittest.main(argv=[sys.argv[0]])
