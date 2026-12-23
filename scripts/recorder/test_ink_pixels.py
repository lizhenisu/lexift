"""Independently construct incomplete, stale and prematurely visible ink."""
from pathlib import Path
import sys
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from ink_pixels import InkPixels
from ink_matrix import CELLS, summarize


def sample(length=0, text=False):
    image = np.zeros((360, 640, 3), np.uint8)
    image[:] = [51, 85, 170]
    for x in range(120, 120+length):
        y = 184 - (x-120)//65
        image[y-5:y+6, x] = [218, 69, 42]
    if text:
        image[272:276, 161:222] = [218, 69, 42]
    return image


def proof():
    return [dict(step="ink-resume", stroke_bins=[720, 710, 711, 730]),
            dict(step="ink-tail", text_span=60, text_pixels=268)]


def gesture():
    check = InkPixels()
    for length in (0, 30, 80, 147, 210, *([261]*16)):
        check.read(sample(length))
    return check


class EncodedInkTests(unittest.TestCase):
    paused = dict(fps=30, ink_probe="Commit", finish_paused=True)

    def test_commit_cancel_and_rejected_grant(self):
        check = gesture()
        for mode in [dict(self.paused, ink_probe="Cancel"), dict(self.paused, reject_switch=True)]:
            self.assertEqual(check.finish(mode, proof())["text_frames"], 0)
        with self.assertRaisesRegex(AssertionError, "encoded text disagrees"):
            check.finish(self.paused, proof())
        check.read(sample(261, True))
        self.assertEqual(check.finish(self.paused, proof())["text_frames"], 1)
        for mode in [dict(self.paused, ink_probe="Cancel"), dict(self.paused, reject_switch=True)]:
            with self.assertRaisesRegex(AssertionError, "uncommitted text"):
                check.finish(mode, proof())

    def test_paused_commit_cannot_leak_backward_or_disappear(self):
        check = gesture()
        check.read(sample(261, True))
        check.read(sample(261, True))
        with self.assertRaisesRegex(AssertionError, "paused edit leaked"):
            check.finish(self.paused, proof())
        self.assertEqual(check.finish(dict(self.paused, finish_paused=False), proof())["text_frames"], 2)
        with self.assertRaisesRegex(AssertionError, "text disappeared"):
            check.read(sample(261))

    def test_guard_rejects_gaps_leaks_and_one_frame_replacement(self):
        check = gesture()
        hole = sample(261)
        hole[169:195, 202] = 0
        with self.assertRaisesRegex(AssertionError, "has a gap"):
            check.read(hole)
        outside = sample(261)
        outside[179, 78] = [218, 69, 42]
        with self.assertRaisesRegex(AssertionError, "stray"):
            check.read(outside)
        with self.assertRaisesRegex(AssertionError, "regressed"):
            check.read(sample(30))
        late = InkPixels()
        late.read(sample())
        late.read(sample(261, True))
        with self.assertRaisesRegex(AssertionError, "no progressive drawing"):
            late.finish(self.paused, proof())

    def test_initial_contamination_wrong_shape_and_text_without_stroke(self):
        for image in (sample(20), sample()[:200], sample().astype(np.int32)):
            with self.assertRaises(AssertionError):
                InkPixels().read(image)
        check = InkPixels()
        check.read(sample())
        with self.assertRaisesRegex(AssertionError, "before stroke"):
            check.read(sample(0, True))


class InkMatrixTests(unittest.TestCase):
    def test_missing_or_reused_proofs_cannot_form_a_complete_set(self):
        def row(index, cell):
            mode, _, _, rejected = cell[2]
            report = dict(frames=115, dynamic_hz=58.0,
                          ink=dict(mode="Rejected" if rejected else mode),
                          encoded_ink=dict(stroke_pixels=3160, stroke_steps=11,
                                           text_frames=int(not rejected and mode == "Commit")))
            return cell, str(index), str(index+100), report

        records = [row(i, cell) for i, cell in enumerate(sorted(CELLS))]
        result = summarize(records)
        self.assertEqual((result["runs"], result["text_commits"], result["rejected"]), (24, 8, 4))
        for key in range(3):
            with self.subTest(key=key):
                broken = list(records)
                last = list(broken[-1])
                last[key] = broken[0][key]
                broken[-1] = tuple(last)
                with self.assertRaisesRegex(AssertionError, "missing or reused"):
                    summarize(broken)
        with self.assertRaisesRegex(AssertionError, "missing or reused"):
            summarize(records[1:])
