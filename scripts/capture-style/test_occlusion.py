"""In-memory negative controls. No native process, file or display source."""
import json
from pathlib import Path
import struct
import sys
import unittest
from unittest.mock import patch
import zlib

sys.path.insert(0, str(Path(__file__).resolve().parent))
import occlusion as check


TOKEN = "a" * 32
DIGEST = "B" * 64
LABELS = ("back", "both", "restored", "drag")


def png(pixels, width=460, height=240):
    def chunk(kind, content):
        return (struct.pack(">I", len(content)) + kind + content
                + struct.pack(">I", zlib.crc32(kind + content)))

    stride = width * 4
    rows = b"".join(b"\x00" + pixels[i:i+stride] for i in range(0, len(pixels), stride))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows, 1)) + chunk(b"IEND", b""))


class Scene(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.reference = check.reference()
        cls.images = {name: png(data, 360 if name == "back" else 460)
                      for name, data in cls.reference.items()}
        cls.images["restored"] = cls.images["back"]
        cls.images["seam"] = png(check.seam([(0, 0, 52, 84), (52, 0, 104, 42)], 2184), 104, 84)

    def setUp(self):
        self.files = {"seam.png": self.images["seam"]}
        self.setup = dict(token=TOKEN, sha=DIGEST, manifest="C"*64, synthetic=True, desktop_dc=False,
                          layer_scene=True, print_flags=3, system_clipboard=False)
        self.events = ["guard blocked 18"]
        selected = []
        for dpi in (96, 120):
            for lane in ("wgc", "print"):
                self.files[f"{dpi}-pair-{lane}.png"] = self.images["drag"]
                self.events.append(f"pair {dpi} {lane} sample 0 0")
                for label in LABELS:
                    self.files[f"{dpi}-{lane}-{label}.png"] = self.images[label]
                selected.append(f"selected {dpi}-{lane} false true true true")
        self.events.extend(["pair retired", "scene stable 14", *selected,
                            "clip 0 0 52 84", "clip 52 0 104 42", "seam 2 2184",
                            "order disjoint true", "order overlap false", "moved far true",
                            "moved near false", "moved front false", "inconsistent 1 recovered",
                            "scene retired"])

    def read(self, token, leaf):
        self.assertEqual(token, TOKEN)
        if leaf == "setup.json":
            return json.dumps(self.setup).encode()
        if leaf == "events.txt":
            return "\n".join(self.events).encode()
        if leaf not in self.files:
            raise FileNotFoundError(leaf)
        return self.files[leaf]

    def verify(self):
        with patch.object(check, "load", self.read), patch.object(check, "reference", return_value=self.reference):
            return check.verify_scene(TOKEN, DIGEST)

    def omit(self, dpi, lane, claim):
        self.events[self.events.index(f"pair {dpi} {lane} sample 0 0")] = f"pair {dpi} {lane} {claim}"
        self.events.remove(f"selected {dpi}-{lane} false true true true")
        del self.files[f"{dpi}-pair-{lane}.png"]
        for label in LABELS:
            del self.files[f"{dpi}-{lane}-{label}.png"]

    def test_two_native_methods_require_all_selections(self):
        proof = self.verify()
        self.assertTrue(proof["wgc_matched"] and proof["print_matched"])
        self.assertEqual(proof["gap_pixels"], 2184)
        self.assertLessEqual(len(json.dumps(proof).encode()), 4096)
        for display in proof["screens"]:
            for method in ("wgc", "print"):
                self.assertEqual([display[method][k] for k in LABELS], [40648, 81088, 40648, 110400])

    def test_layer_omission_stays_a_failure_with_a_matching_other_source(self):
        changed = self.reference["drag"].copy()
        for y in range(92, 184):
            for x in range(58, 232):
                p = 4 * (y*460+x)
                changed[p:p+4] = check.FRONT if x >= 148 and y < 178 else check.BACK
        self.omit(96, "print", "sample 16008 16008")
        self.files["96-pair-print.png"] = png(changed)
        proof = self.verify()
        self.assertTrue(proof["wgc_matched"])
        self.assertFalse(proof["print_matched"])
        self.assertEqual(proof["screens"][0]["print"]["missing_glass"], 16008)
        self.files["96-print-drag.png"] = self.images["drag"]
        with self.assertRaises(ValueError):
            self.verify()

    def test_unavailable_failed_or_unsafe_frames_cannot_pass(self):
        self.omit(96, "wgc", "unavailable wgc-unsupported")
        self.omit(120, "print", "withheld 1 0")
        self.omit(96, "print", "failed print-render")
        proof = self.verify()
        self.assertFalse(proof["wgc_matched"] or proof["print_matched"])
        self.files["120-pair-print.png"] = self.images["drag"]
        with self.assertRaises(ValueError):
            self.verify()

    def test_drag_must_use_this_lane_even_within_glass_rounding_tolerance(self):
        changed = self.reference["drag"].copy()
        p = (123*460 + 90)*4
        changed[p] += 1
        self.files["96-pair-wgc.png"] = png(changed)
        with self.assertRaises(ValueError):
            self.verify()
        self.files["96-wgc-drag.png"] = png(changed)
        self.assertTrue(self.verify()["wgc_matched"])
        for index in (p, p+3):
            broken = changed.copy()
            broken[index] += 1 if index == p else -1
            self.files["96-pair-wgc.png"] = self.files["96-wgc-drag.png"] = png(broken)
            with self.assertRaises(ValueError):
                self.verify()

    def test_hidden_rgb_zero_alpha_hole_and_competing_owner(self):
        for label, x, y, channel in (("back", 180, 84, 1), ("both", 90, 123, 3),
                                     ("both", 298, 172, 0), ("restored", 24, 24, 2)):
            with self.subTest(label=label, point=(x, y)):
                width = 460 if label == "both" else 360
                altered = self.reference["both" if label == "both" else "back"].copy()
                altered[(y*width+x)*4+channel] ^= 1
                key = f"96-wgc-{label}.png"
                self.files[key] = png(altered, width)
                with self.assertRaises(ValueError):
                    self.verify()
                self.files[key] = self.images[label]

    def test_guard_revalidation_order_and_seam(self):
        for event in ("guard blocked 18", "pair retired", "scene stable 14", "order overlap false",
                      "selected 96-wgc false true true true", "seam 2 2184", "inconsistent 1 recovered"):
            with self.subTest(event=event):
                i = self.events.index(event)
                self.events[i] = "failed"
                with self.assertRaises(ValueError):
                    self.verify()
                self.events[i] = event
        for key, value in (("desktop_dc", True), ("synthetic", False), ("layer_scene", 1),
                           ("system_clipboard", True), ("print_flags", 1)):
            old, self.setup[key] = self.setup[key], value
            with self.assertRaises(ValueError):
                self.verify()
            self.setup[key] = old


if __name__ == "__main__":
    unittest.main()
