"""Offline negative controls for watermark output and timestamps."""
import importlib.util
from pathlib import Path
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("marks", Path(__file__).with_name("watermarks.py"))
marks = importlib.util.module_from_spec(spec)
spec.loader.exec_module(marks)
Invalid = marks.mask.Invalid


def digits(number):
    return [b"\0"*80+b"".join(bytes([int(i)+1])*32 for i in f"{number:03d}")+b"\0"*16]


class Watermarks(unittest.TestCase):
    def test_clock_is_decoded_from_digits_and_all_other_pixels_must_match(self):
        examples = [digits(n*111) for n in range(10)]
        for value in (0, 7, 108, 539, 990):
            self.assertEqual(marks.milliseconds(digits(value), examples), value)
        with self.assertRaises(Invalid):
            marks.milliseconds(digits(127), examples[:-1])
        with self.assertRaises(Invalid):
            marks.milliseconds(digits(221), examples[:3]+[examples[2]]+examples[4:])
        with self.assertRaises(Invalid):
            marks.milliseconds([b"\1"+digits(428)[0][1:]], examples)

    def test_crossing_a_second_cannot_change_a_stamped_value(self):
        actual = [digits(i) for i in range(11)]
        expected = actual[:8]+[digits(0)]+actual[9:]+[digits(i*111) for i in range(1, 10)]
        timing = dict(dpi=120, low=2, high=130, elapsed_ms=1260, restyled=True, literal_reference=False)

        def review(sample, info):
            with patch.object(marks, "raster_rows", side_effect=[sample, expected]):
                marks.compare_clock(None, None, info, 120)

        review(actual, timing)
        for wrong in (dict(low=9), dict(high=4), dict(dpi=96), dict(elapsed_ms=1249),
                      dict(restyled=False), dict(low=True)):
            with self.assertRaises(Invalid):
                review(actual, timing | wrong)
        for i in range(11):
            with self.assertRaises(Invalid):
                review(actual[:i]+[digits(456)]+actual[i+1:], timing)

    def test_position_uses_the_visible_bounds_and_the_two_pixel_crop(self):
        width, height = 224, 160
        flat = b"\x22\x35\x44\xff"*width*height

        def paint(x, y):
            raw = bytearray(flat)
            for row in range(y, y+38):
                start = (row*width+x)*4
                raw[start:start+200] = marks.BLUE*50
            return bytes(raw)

        for dpi, margin in ((96, 14), (120, 18)):
            for anchor in marks.POSITIONS:
                x = [margin, 87, width-margin-50][anchor[0]]
                y = [margin, 61, height-margin-38][anchor[1]]
                self.assertEqual(marks.position(flat, paint(x, y), (width, height), dpi, anchor)[:2], (50, 38))
                with self.assertRaises(Invalid):
                    marks.position(flat, paint(x+2, y), (width, height), dpi, anchor)
                with self.assertRaises(Invalid):
                    marks.position(flat, paint(x, y-2), (width, height), dpi, anchor)

    def test_no_out_of_scope_paths_or_oversized_decodes(self):
        stamp = "20261224T050202.7531462Z"
        for name in ("../setup.json", "96-watermark-9-raw.png", "other.png", "96-watermark-clock.png"):
            with self.assertRaises(Invalid):
                marks.mask.read_watermark(stamp, name)
        with self.assertRaises(Invalid):
            marks.mask.read_watermark("../", "result.json")
        with self.assertRaises(Invalid):
            marks.document(stamp, {}, "", (8192, 8192))

    def test_no_partial_clock(self):
        w, h = marks.CLOCK
        blank = bytes.fromhex("24465Bff")*w*h
        with self.assertRaises(Invalid):
            marks.raster_rows(blank, 96, 11)
        with self.assertRaises(Invalid):
            marks.raster_rows(blank[:-4]+marks.BLUE, 96, 11)


if __name__ == "__main__":
    unittest.main()
