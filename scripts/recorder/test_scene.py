"""Negative controls for the event validator, independent of a live desktop."""
from copy import deepcopy
import unittest

from scene import CELLS, CONTROLS, check_case, required_phases, review


class SceneTest(unittest.TestCase):
    def setUp(self):
        self.sha = "2" * 64
        self.setup = dict(sha256=self.sha, language="en", dpi=120, profile="a" * 32, audio=False)
        self.result = dict(
            language="en", dpi=120, termination="PreviewRetry", scope="read-only recording scene",
            native_window_policy=True, monitor_composition="not covered", pins=4, video_published=False,
            status="passed", source="guarded synthetic rear HWND", desktop_ink_pixels="not measured",
        )
        self.scene = [
            dict(phase=phase, state=state, inactive=True, user_hidden=True, original_band=True, owners=4)
            for phase, state in required_phases("PreviewRetry")
        ]
        self.events = [
            dict(step="ready", dpi=120, controls=list(CONTROLS)),
            dict(step="draw", plane=17, tools=17, bar=17, tools_hidden=True, undo=True),
            dict(step="pointer", click=1, drag=2, wheel=4),
            dict(step="discard", separate_ink=True, source_unchanged=True, via="Button"),
            dict(step="cancelled countdown", passive=True, writer=False, keys=False),
        ]
        self.decisions = [dict(id="video-discard", focused=True)]

    def check(self):
        return check_case(self.setup, self.result, self.scene, self.events, self.decisions, self.sha)

    def test_missing_retry_or_early_restore(self):
        self.assertEqual(self.check()[2], 15)
        self.scene.pop(-2)
        with self.assertRaises(AssertionError):
            self.check()
        self.result["termination"] = "SourceClosed"
        self.assertEqual(self.check()[2], 14)
        self.scene[-2:] = self.scene[-2:][::-1]
        with self.assertRaises(AssertionError):
            self.check()

    def test_unrelated_proof_or_unexpected_side_effect(self):
        for row, key, new in (
            (self.setup, "sha256", "0" * 64), (self.setup, "audio", True),
            (self.result, "monitor_composition", "passed"), (self.result, "video_published", True),
            (self.scene[3], "inactive", False), (self.scene[6], "original_band", False),
            (self.scene[-1], "owners", 3), (self.scene[11], "user_hidden", False),
            (self.events[1], "undo", False), (self.events[2], "wheel", 3),
            (self.events[2], "click", True), (self.events[3], "source_unchanged", False),
            (self.events[4], "writer", True), (self.decisions[0], "focused", False),
        ):
            with self.subTest(key=key):
                old, row[key] = row[key], new
                with self.assertRaises(AssertionError):
                    self.check()
                row[key] = old

    def test_one_profile_per_cell(self):
        rows = [[cell, f"{i:032x}", len(required_phases(cell[2]))] for i, cell in enumerate(CELLS)]
        self.assertEqual(review(rows)["observations"], 172)
        for index in (0, 1):
            bad = deepcopy(rows)
            bad[1][index] = rows[0][index]
            with self.assertRaises(AssertionError):
                review(bad)
        with self.assertRaises(AssertionError):
            review(rows[1:])

    def test_new_ink_is_excluded_in_every_borrowed_phase_and_never_mixed_with_legacy(self):
        self.setup["ink_affinity"] = self.events[1]["ink"] = 17
        for row in self.scene:
            if row["state"] == "Borrowed":
                row["ink_affinity"] = 17
        self.assertTrue(self.check()[3])
        for row, key in ((self.setup, "ink_affinity"), (self.events[1], "ink"),
                         *[(r, "ink_affinity") for r in self.scene if r["state"] == "Borrowed"]):
            row[key] = 0
            with self.assertRaises(AssertionError):
                self.check()
            del row[key]
            with self.assertRaises(AssertionError):
                self.check()
            row[key] = 17
        rows = [[cell, f"{i:032x}", len(required_phases(cell[2])), True]
                for i, cell in enumerate(CELLS)]
        self.assertEqual(review(rows)["ink_affinity"], 17)
        rows[0][3] = False
        with self.assertRaises(AssertionError):
            review(rows)


if __name__ == "__main__":
    unittest.main()
