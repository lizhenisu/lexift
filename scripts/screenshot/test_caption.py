"""Synthetic geometry and ordered typing controls, with no window interaction."""
from pathlib import Path
import sys
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from verify_caption import caption, ink, line_events, mask


def sample(dpi):
    image = np.full((ink.HEIGHT, ink.WIDTH, 4), list(bytes.fromhex(mask.COLORS[dpi][1:]+"ff")), dtype=np.uint8)
    image[104:149, 213:251, :3] = ink.BLUE
    image[173:175, 260:358, :3] = ink.BLUE
    for offset in (101, 142):
        image[offset:offset+14, 280:340, :3] = 255
        image[offset:offset+14, 285:331, :3] = (217, 71, 43)
    return image


class Tests(unittest.TestCase):
    def test_errors_after_correct_input(self):
        for dpi in (96, 120):
            image = sample(dpi)
            summary = caption(image.tobytes(), dpi)
            self.assertEqual(summary["span"], 54)
            self.assertEqual(summary["fill"], 2*14*46)
            for region in (np.s_[98:126, 270:352], np.s_[140:160, 270:352],
                           np.s_[169:180, :], np.s_[:, 192:258], np.s_[:, 280:285], np.s_[:, 286:340]):
                damaged = image.copy()
                damaged[region] = image[0, 0]
                if region == np.s_[:, 280:285]:
                    damaged[:, 331:340] = image[0, 0]
                with self.subTest(region=region), self.assertRaises(ValueError):
                    caption(damaged.tobytes(), dpi)
            for x, y, channel in ((0, 0, 3), (100, 165, 2), (200, 192, 0)):
                copied = image.copy()
                copied[y, x, channel] ^= 1
                with self.assertRaises(ValueError):
                    caption(copied.tobytes(), dpi)

    def test_typing_sequence_changes_with_display_order(self):
        a, b = line_events("InkCaption", [96, 120], True)
        self.assertEqual(a, dict(stage="96-caption-new", length=10, exact=True, lineBreak=6, burst=True))
        self.assertEqual(b["stage"], "120-caption-new")
        batch = list(line_events("InkOrder", [120, 96], False))
        self.assertEqual(len(batch), 24)
        self.assertEqual([r["length"] for r in batch[:12]], [10,8,3,10,8,3,10,8,3,10,9,3])
        self.assertEqual([r["lineBreak"] for r in batch[12:]], [6,-1,-1]*4)
        self.assertEqual(batch[-1]["stage"], "96-typed-11")


if __name__ == "__main__":
    unittest.main()
