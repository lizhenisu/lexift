"""In-memory controls for the distribution-only archive inspection."""
from pathlib import Path
import runpy
import struct
import unittest

audit = runpy.run_path(str(Path(__file__).with_name("payload.py")))
listing = audit["listing"]
machine = audit["machine"]
entries = sorted(audit["REQUIRED"])


def encode(files, size="4096"):
    return "\r\n\r\n".join(f"Path = {p}\r\nSize = {size}\r\nMethod = Deflate" for p in files).encode()


class Payload(unittest.TestCase):
    def test_only_expected_entries_once(self):
        self.assertEqual(set(listing(encode(entries))), set(entries))
        for names in [entries[1:], entries + entries[:1], entries + ["payload\\other.bin"],
                      entries[:-1] + ["..\\escape"], entries[:-1] + ["C:\\temp\\payload.exe"]]:
            with self.subTest(data=names), self.assertRaises(ValueError):
                listing(encode(names))

    def test_invalid_and_unbounded_lengths(self):
        for n in ["0", "-1", "", str(128 * 1024 * 1024 + 1), "1.0"]:
            with self.subTest(length=n), self.assertRaises(ValueError):
                listing(encode(entries, n))

    def test_nsis_only_omits_uninstaller_length(self):
        valid = encode(entries).replace((audit["REMOVER"] + "\r\nSize = 4096").encode(),
                                        (audit["REMOVER"] + "\r\nSize = ").encode())
        self.assertIsNone(listing(valid)[audit["REMOVER"]])
        with self.assertRaises(ValueError):
            listing(valid.replace(b"Size = 4096", b"Size = "))

    def test_duplicate_attributes_are_not_overwritten(self):
        with self.assertRaises(ValueError):
            listing(encode(entries).replace(b"Size = 4096", b"Size = 1\r\nSize = 4096", 1))

    def test_unsupported_headers(self):
        original = bytearray(256)
        original[:2] = b"MZ"
        struct.pack_into("<I", original, 60, 120)
        original[120:124] = b"PE\0\0"
        struct.pack_into("<H", original, 124, 0x8664)
        self.assertEqual(machine(original), 0x8664)
        for offset in (0, 60, 120):
            wrong = original.copy()
            wrong[offset] ^= 1
            with self.subTest(offset=offset), self.assertRaises(ValueError):
                machine(wrong)
        with self.assertRaises(ValueError):
            machine(original[:122])


if __name__ == "__main__":
    unittest.main()
