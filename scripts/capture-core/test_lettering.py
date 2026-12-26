"""Small negative controls for the paired annotation text evidence."""
from pathlib import Path
import struct
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import lettering as check
import text_blend as blend


def bits(rect):
    return list(struct.unpack("<IIII", struct.pack("<ffff", *rect)))


def trial():
    outer = bits((-571.5, 20.25, -342., 140.))
    ink = bits((2., 8., 200., 87.))
    offsets = list(range(10))*3
    return [f"{dpi} {variant} {outer} {ink} {offsets}" for dpi, variant in check.CASES]


class Tests(unittest.TestCase):
    def test_identity_bounds_and_caret(self):
        valid = trial()
        check.geometry("\n".join(valid))
        for bad in (valid[:-1], valid[1:]+valid[:1], valid+valid[-1:],
                    [valid[0].replace("96 0", "96 1")]+valid[1:],
                    [valid[0].replace("7, 8", "7, 12")]+valid[1:]):
            with self.assertRaises(ValueError):
                check.geometry("\n".join(bad))
        for outer in (bits((0., 0., 0., 1.)), bits((float("nan"), 0., 1., 1.)), [1, 2], [0, 1, 2, 1 << 32]):
            with self.assertRaises(ValueError):
                check.box(outer)

    def test_comparison_rejects_changed_layout_or_pixels(self):
        a = dict(id="01", geometry="samples", images={"96-1": "original"})
        b = dict(a, id="02")
        self.assertEqual(check.compare([a, b]), [a, b])
        for wrong in ([], [a, a], [a, dict(b, geometry="changed")],
                      [a, dict(b, images={"96-1": "edited"})]):
            with self.assertRaises(ValueError):
                check.compare(wrong)

    def test_blend_accepts_only_sparse_single_channel_steps(self):
        original = bytes((49, 37, 105, 255)) * (check.W*check.H)
        changed = bytes((48, 38, 105, 255)) + original[4:]
        self.assertEqual(blend.changes(original, changed), 1)
        for bad in (original, changed[:-4], bytes((47, 37, 105, 255))+original[4:],
                    bytes((49, 37, 105, 254))+original[4:], changed[:4]*(check.W*check.H)):
            self.assertRaises(ValueError, blend.changes, original, bad)

    def test_blend_keeps_strict_proof_within_each_build(self):
        rows = [dict(id=i, binary=key, geometry="same", images={"tile":key}) for i, key in enumerate("abba")]
        self.assertEqual([len(side) for side in blend.groups(rows)], [2, 2])
        for patch in (dict(id=0), dict(binary="a"), dict(geometry="moved"), dict(images={"tile":"a"})):
            self.assertRaises(ValueError, blend.groups, rows[:2]+[dict(rows[2], **patch)]+rows[3:])
        for invalid in ([], rows[:3], rows+rows):
            self.assertRaises(ValueError, blend.groups, invalid)

    def test_scope_is_local_and_identifiers_are_exact(self):
        with self.assertRaises(ValueError):
            check.inspect("../" + "a"*32, "B"*64)
        with self.assertRaises(ValueError):
            check.inspect("a"*32, "a"*64)


if __name__ == "__main__":
    unittest.main()
