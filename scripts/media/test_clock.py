"""In-memory reference and deliberately damaged presentation receipts."""
from pathlib import Path
import runpy
import unittest

import numpy as np

observe = runpy.run_path(str(Path(__file__).with_name("preview-clock.py")))["observe"]


class ClockReview(unittest.TestCase):
    def setUp(self):
        index = np.arange(36_000, dtype=np.int64)
        start = index * 1_000_000 // 60 + 125_000
        pulse = ((index % 120) >= 60) & ((index % 120) < 72)
        self.rows = np.column_stack((index, index % 1024, index * 10_000_000 // 60,
                                     start, start+2, pulse.astype(np.int64)))
        self.onset = np.arange(300)*2000. + 1000.125
        self.error = np.full(300, 1/48)

    def run_review(self, rows):
        return observe(rows, len(rows), 600_125_002, self.onset, self.error)

    def test_counts_partial_drops_without_losing_source_pulses(self):
        result = self.run_review(np.delete(self.rows, [13, 9004, 26000], axis=0))
        self.assertEqual((result["pairs"], result["dropped"]), (300, 3))
        self.assertLess(result["peak_upper_ms"], .16)
        self.assertEqual(result["largest_index_step"], 2)
        self.assertFalse(result["physical_endpoints"])

    def test_each_receipt_is_bound_to_a_time_position_and_source_pixel(self):
        for column, change, message in ((0, -1, "presentation order"), (1, 5, "decoded frame"),
                                        (2, 100, "PTS"), (3, 2400, "receipt clock"),
                                        (5, 1, "visual pulse identity")):
            wrong = self.rows.copy()
            wrong[8000, column] += change
            with self.assertRaisesRegex(AssertionError, message):
                self.run_review(wrong)
        with self.assertRaisesRegex(AssertionError, "pulse pairing"):
            self.run_review(np.delete(self.rows, np.arange(60, 72), axis=0))

    def test_a_skipped_pulse_onset_and_timing_drift_remain_visible(self):
        late = np.delete(self.rows, np.arange(60, 64), axis=0)
        self.assertGreater(self.run_review(late)["peak_upper_ms"], 65.)
        drifted = self.rows.copy()
        drifted[:, 3:5] += np.linspace(0, 30_000, len(drifted), dtype=np.int64)[:, None]
        self.assertGreater(self.run_review(drifted)["drift_upper_ms"], 29.)


if __name__ == "__main__":
    unittest.main()
