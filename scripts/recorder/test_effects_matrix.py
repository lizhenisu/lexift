"""Metadata-only counterexamples. Never access a desktop or system clip."""
import io
import unittest

from effects_matrix import CELLS, check_receipt, summarize
from verify import decoder_input


class Receipts(unittest.TestCase):
    def test_no_repeated_source_or_shared_configuration(self):
        rows = [(cell, f"{i:032x}", dict(frames=180, visible_hz=cell[2], sha256=f"{i:064X}",
                                       mosaic_peak=1, lens_peak=3)) for i, cell in enumerate(CELLS)]
        self.assertEqual(summarize(rows)["decoded_frames"], 2880)
        for n in range(3):
            first = list(rows[0])
            first[n] = rows[1][n]
            with self.subTest(column=n), self.assertRaises(AssertionError):
                summarize([tuple(first), *rows[1:]])
        with self.assertRaises(AssertionError):
            summarize(rows[1:])

    def test_link_decoder_to_media_clock_and_final_grant(self):
        cell = ("zh", 120, 30, True)
        result = dict(language="zh", dpi=120, fps=30, ending_paused=True)
        receipt = dict(result, status="passed", frames=180, sha256="A"*64,
                       counts=[20, 30, 20, 30, 79, 1], resumed_index=140,
                       stroke_min=800, mosaic_peak=10, lens_peak=2, visible_hz=29.1,
                       fresh_to_source_ms=10., final_marker=719, pts_100ns=59_666_666)
        slot = dict(fps=30, frames=180, pid=201, request=2, fresh=1000, source=101000,
                    sealed=109000, marker=719, pts=59_666_666)
        clock = dict(frequency=10_000_000, pid=201, trigger=500, preview=111000)
        check_receipt(cell, result, receipt, slot, clock)
        for obj, key, value in (
            (receipt, "final_marker", 718), (receipt, "mosaic_peak", 25),
            (receipt, "lens_peak", 25), (receipt, "visible_hz", 26.999),
            (receipt, "resumed_index", 103), (receipt, "frames", 181),
            (receipt, "counts", [20, 30, 20, 30, 78, 2]),
            (result, "ending_paused", False), (result, "language", "en"),
            (slot, "source", 999), (slot, "pts", 58_000_000),
            (clock, "pid", 204), (clock, "trigger", 1001), (clock, "preview", 108999),
        ):
            with self.subTest(key=key):
                saved, obj[key] = obj[key], value
                with self.assertRaises(AssertionError):
                    check_receipt(cell, result, receipt, slot, clock)
                obj[key] = saved

    def test_decoder_borrows_only_readable_handles_and_rewinds_before_each_pass(self):
        with io.FileIO(__file__, "r") as f:
            for _ in range(3):
                self.assertTrue(f.read(3))
                name, source = decoder_input(f)
                self.assertEqual(name, "fd:")
                self.assertIs(source, f)
                self.assertEqual(f.tell(), 0)


if __name__ == "__main__":
    unittest.main()
