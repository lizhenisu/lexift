"""Negative controls for the editor comparison. No input method is invoked."""
from hashlib import sha256
from pathlib import Path
import sys
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import verify_ime as ime


class ComparisonTests(unittest.TestCase):
    def test_fixed_edit_and_control_enter(self):
        rows = [dict(action=k, dpi=96, candidate=True, dismissed=True, chinese=k == "space",
                     pinyin=k == "enter", empty=k == "escape") for k in ("escape", "enter", "space")]
        rows.append(dict(action="ctrl-enter", candidate=True, dismissed=True, retained=True,
                         dpi=96, value_sha256=sha256(b"Seed-").hexdigest().upper()))
        expected = ime.reference(rows, 96)
        self.assertEqual(expected["space"], "Review\n设置")
        self.assertEqual(expected["ctrl-enter"], "Seed-")
        for i, change in ((0, dict(candidate=False)), (1, dict(dpi=120)), (2, dict(chinese=False)),
                          (3, dict(retained=1)), (3, dict(value_sha256="0"*64))):
            bad = rows.copy()
            bad[i] = bad[i] | change
            with self.assertRaises(ValueError):
                ime.reference(bad, 96)

    def test_relative_geometry_and_field_focus(self):
        event = dict(stage="96-ime-enter", dpi=96, action="enter", focused=True,
                     dismissed=True, match=True, relative=[86, 22], origin=[110, 160],
                     size=[296, 76], length=6, line_break=-1)
        candidate = dict(stage=event["stage"], dpi=96, expected=96, native_clamp=False,
                         anchor=[196, 182], size=[1920, 1080], inside=False,
                         span=[250, 48], room=[1474, 810])
        self.assertEqual(ime.placement(event, candidate, 96, "enter", "shezhi"), 22)
        for altered in (dict(relative=[86, 21]), dict(origin=[111, 160]), dict(focused=False),
                        dict(dismissed=1), dict(size=[50, 80]), dict(length=5)):
            with self.assertRaises(ValueError):
                ime.placement(event | altered, candidate, 96, "enter", "shezhi")
        for altered in (dict(span=[0, 42]), dict(room=[-1, 20]), dict(expected=120), dict(anchor=[197, 182])):
            with self.assertRaises(ValueError):
                ime.placement(event, candidate | altered, 96, "enter", "shezhi")

    def test_two_line_image_excludes_drafts_elsewhere(self):
        image = np.empty((335, 605, 4), dtype=np.uint8)
        base = list(bytes.fromhex(ime.mask.COLORS[120][1:]+"ff"))
        image[:] = base
        image[90:105, 135:238, :3] = [217, 71, 43]
        with self.assertRaises(ValueError):
            ime.wording(image.tobytes(), 120)
        image[122:145, 135:190, :3] = [217, 71, 43]
        self.assertEqual(ime.wording(image.tobytes(), 120)["lines"], 2)
        for y, x in ((54, 198), (122, 467), (300, 155)):
            bad = image.copy()
            bad[y, x, :3] = [217, 71, 43]
            with self.assertRaises(ValueError):
                ime.wording(bad.tobytes(), 120)

    def test_length_and_action_state_are_not_interchangeable(self):
        valid = dict(stage="96-cancel", bytes=65536, elapsed_ms=56,
                     focused=True, done=True, cancel=True, exact=True)
        over = dict(valid, bytes=65537, done=False, gaps=[10, 6], preserved=True)
        repair = dict(over, stage="96-repair")
        self.assertEqual(ime.boundary([valid, over, repair], 96), [56]*3)
        for diff in (dict(focused=False), dict(done=True), dict(preserved=1),
                     dict(gaps=[10, -1]), dict(bytes=65536), dict(elapsed_ms=True)):
            with self.assertRaises(ValueError):
                ime.boundary([valid, over, repair | diff], 96)
        for bad in ([valid, over], [valid, repair, over], [valid, over, over]):
            with self.assertRaises(ValueError):
                ime.boundary(bad, 96)

    def test_reject_wrong_scope(self):
        for filename in ("96-cadence-output.png", "../candidate.jsonl", "96-unicode-editor.png"):
            with self.assertRaises(ValueError):
                ime.mask.read_editing("20261225T165612.0000000Z", filename)


if __name__ == "__main__":
    unittest.main()
