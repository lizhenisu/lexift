"""No devices, media, or files are required."""
import unittest

from sealing import intervals, summarize


class SealingTests(unittest.TestCase):
    SAMPLE = "seal 1 1 4 8 20 25 30"
    ROW = dict(clip=1, sealed_us=30, finalize_us=12, audio="System")

    def test_components_sum_to_the_original_native_total(self):
        rows = intervals([self.SAMPLE], [self.ROW])
        for name, value in zip(("authorize", "tail", "submit", "finalize", "join", "cleanup"),
                               (1, 3, 4, 12, 5, 5), strict=True):
            self.assertEqual(rows[0][name], value)
        self.assertEqual(summarize(rows)["metrics"]["sealed_us"]["at_total_p95"], 30)

    def test_unpaired_and_out_of_order_observations_cannot_be_reused(self):
        for record in ("", "seal 2 1 4 8 20 25 30", "seal 1 1 4 8 20 19 30", "seal 1 1 4 8 20 25 29",
                       "seal 1 1 4 8 17 25 30", "seal 1 1 4 8 20 25", "seal 1 -1 4 8 20 25 30"):
            with self.subTest(record=record), self.assertRaises(AssertionError):
                intervals([record], [self.ROW])
        with self.assertRaises(AssertionError):
            intervals([], [self.ROW])
        with self.assertRaises(AssertionError):
            intervals([self.SAMPLE] * 2, [self.ROW])

    def test_only_the_same_observed_tail_may_be_decomposed(self):
        rows = intervals([self.SAMPLE], [self.ROW])
        rows += intervals(["seal 2 2 3 4 10 40 41"],
                          [dict(clip=2, sealed_us=41, finalize_us=6, audio="Silent")])
        result = summarize(rows)
        self.assertEqual(result["at_source"], "Silent")
        self.assertEqual(result["metrics"]["finalize"]["at_total_p95"], 6)
        self.assertEqual(result["metrics"]["finalize"]["p95"], 12)


if __name__ == "__main__":
    unittest.main()
