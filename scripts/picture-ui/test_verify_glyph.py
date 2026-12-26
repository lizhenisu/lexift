import copy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import verify_glyph as proof


class GlyphProofTests(unittest.TestCase):
    def test_known_ink_and_unrelated_damage(self):
        w, _, src = proof.reference(False)
        sample = bytearray(src)
        marks = [(29+i % 70, 38+i//70) for i in range(273)] + [(98, 53)]
        for x, y in marks:
            p = 4 * (y*w+x)
            sample[p:p+4] = bytes((217, 71, 43, 255))
        measure = proof.measure(sample, src, w, False)
        self.assertEqual((measure["width"], measure["height"], measure["coverage"]), (70, 16, 274))
        self.assertRaises(ValueError, proof.measure, sample, src, w, True)
        self.assertRaises(ValueError, proof.measure, src, src, w, False)
        for i in (0, 4*(38*w+29)+1, 4*(38*w+29)+3):
            bad = sample.copy()
            bad[i] ^= 127
            self.assertRaises(ValueError, proof.measure, bad, src, w, False)

    def test_exact_limit_and_invalid_correction(self):
        tag = "zh-120-glyphPinLimit"
        valid = dict(test=tag+"/boundary-cancel", limit=65536, apply=True, focus=True, pin=True, ack_ms=2)
        invalid = dict(valid, limit=65537, apply=False, gaps=[10, 12], preserved=True)
        rows = [valid, invalid, dict(invalid, test=tag+"/boundary-repair")]
        self.assertEqual(proof.boundary(rows, tag, True, True), [2]*3)
        for key, value in (("preserved", False), ("gaps", [3, -1]), ("limit", 65536),
                           ("focus", False), ("pin", False), ("apply", True), ("ack_ms", True)):
            bad = copy.deepcopy(rows)
            bad[1][key] = value
            self.assertRaises(ValueError, proof.boundary, bad, tag, True, True)
        self.assertRaises(ValueError, proof.boundary, rows[:2], tag, True, True)
        self.assertRaises(ValueError, proof.boundary, rows, tag, True, False)

    def test_compare_with_direct_entry_and_redo(self):
        sample = dict(language="en", font="Segoe UI", dpi=96, turned=False, ime=False, rgba="gold")
        self.assertEqual(len(proof.compare([sample, dict(sample, pin=True, repair=True)])), 2)
        for patch in ({"pin": True}, {"repair": True}, {"pin": True, "repair": True}):
            pair = [sample, dict(sample, rgba="changed", **patch)]
            self.assertRaises(ValueError, proof.compare, pair)

    def test_bound_profile_and_case_names(self):
        for values in ([], ["glyph", "glyph"], ["glyph/.."], ["editor"]):
            self.assertRaises(ValueError, proof.axes, values, proof.CASES)
        self.assertRaises(ValueError, proof.run, "../escape", "A"*64, set())
        self.assertRaises(ValueError, proof.run, "20261226T040000.0000000Z", "a"*64, set())


if __name__ == "__main__":
    unittest.main()
