"""Malformed receipts must never count as successful selections."""
from copy import deepcopy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from result_review import Events


def example():
    tag = "zh-120-ocrLines"

    def copy(name="keyboard"):
        return dict(test="copy", case=tag, action=name, fresh=True, localized=True,
                    sha256_match=True, actual_clipboard=False)

    def capture(label):
        return dict(test=tag+"/view", capture=tag+"-"+label, width=715, height=335, blue=0, green=0)

    return [dict(stage=tag+"/start", source_before_launch=True, empty_before_launch=False),
            dict(test=tag+"/view", attempts=1, copied=False, copies=0, expected=0,
                 width=448, height=256, rgba_equal=True, text_equal=True, elapsed_ms=25, independent="GDI+"),
            capture("independent"), copy(), copy(), copy(), capture("reverse"),
            copy("ocr-copy-selection"), capture("mouse"),
            dict(test="mixed-lines", case=tag, dpi=120, source_closed=True, whole=True, forward=True,
                 reverse=True, mouse_up=True, actual_clipboard=False),
            dict(test=tag+"/shutdown", closed=True)]


def exercise(data):
    run = Events(data, lambda key, *args: key)
    run.tag, run.dpi, run.light = "zh-120-ocrLines", 120, True
    run.pin("ocrLines")
    return run


class Tests(unittest.TestCase):
    def test_complete(self):
        proof = exercise(example())
        self.assertEqual(proof.copied, 4)
        self.assertEqual(len(proof.frames), 3)
        self.assertEqual(list(proof.checks), [])

    def test_different_labels_with_a_reused_image(self):
        run = Events(example(), lambda *args: "duplicate")
        run.tag, run.dpi, run.light = "zh-120-ocrLines", 120, True
        with self.assertRaisesRegex(ValueError, "replayed image"):
            run.pin("ocrLines")

    def test_wrong_or_missing_step(self):
        events = example()
        for index in range(len(events)):
            with self.subTest(step=index), self.assertRaises((ValueError, KeyError)):
                exercise(events[:index]+events[index+1:])

    def test_unverified_selection(self):
        events = example()
        for index, name, value in [(0, "source_before_launch", False), (1, "copied", True),
                                   (1, "rgba_equal", False), (2, "width", 572),
                                   (3, "localized", False), (4, "fresh", 1), (5, "sha256_match", False),
                                   (6, "height", 336.0), (7, "action", "keyboard"),
                                   (8, "capture", events[6]["capture"]), (9, "mouse_up", False),
                                   (9, "actual_clipboard", True), (10, "closed", False)]:
            changed = deepcopy(events)
            changed[index][name] = value
            with self.subTest(step=index, key=name), self.assertRaises(ValueError):
                exercise(changed)


if __name__ == "__main__":
    unittest.main()
