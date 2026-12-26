"""Negative controls for the OCR palette decoder. Synthetic pixels, never a desktop."""
from copy import deepcopy
from pathlib import Path
import sys
import unittest

from PIL import Image, ImageDraw

sys.path.insert(0, str(Path(__file__).resolve().parent))
from palette_review import ACCENTS, DPI, LOCALES, THEMES, Grid, PaletteFrames, colors, measure


def fixture(theme, accent, *, ring=False, small=False, copied=False):
    base, ink, primary, selected = colors(theme, accent)
    w, h = (362, 208) if small else (572, 216)
    frame = Image.new("RGBA", (w, h), tuple(base))
    pen = ImageDraw.Draw(frame)
    pen.rectangle((50, 15, 115, 20), fill=tuple(ink))
    pen.rectangle((27, 58, 112, 78), fill=tuple(selected))
    pen.rectangle((29, 66, 110, 69), fill=tuple(ink))
    pen.rectangle((17, h-46, 85, h-15), fill=tuple(primary))
    if ring:
        pen.rectangle((14, h-49, 88, h-12), outline=tuple(primary))
    if copied:
        pen.rectangle((18, h-70, 70, h-68), fill=tuple(primary))
    return frame


def records():
    scopes, levels = [], []
    for locale in LOCALES:
        for dpi in DPI:
            for theme in THEMES:
                for accent in ACCENTS:
                    name = f"r{locale}{dpi}"
                    tag = f"{locale}-{dpi}-ready-{theme}-{accent}"
                    scopes.append(dict(name=name, id=f"{name}-{len(scopes):032x}"))

                    def point(test, **details):
                        levels.append(dict(test=test, case=tag, **details))

                    def image(label, width=572, height=216):
                        point(label, dpi=dpi, width=round(width*dpi/96), height=round(height*dpi/96))

                    point("passive", role="tool", source_preserved=True, automatic_copy=False, automatic_translation=False)
                    image("shift-selection")
                    point("tab", labels=7, focused="ocr-copy-all")
                    image("tab")
                    image("tight", 362, 208)
                    point("copy", action="ocr-copy-selection", sha256_match=True,
                          fresh=True, localized=True, actual_clipboard=False)
                    image("tight-status", 362, 208)
                    point("minimum", body_stable=True, actions_stable=True, labels=True, selection_preserved=True)
                    point("retired", hotkey_free=True)
    return scopes, levels


class Tests(unittest.TestCase):
    def test_selection_and_feedback_are_required_for_all_accents(self):
        for theme in ("dark", "light"):
            for accent in ACCENTS:
                with self.subTest(theme=theme, accent=accent):
                    sample = fixture(theme, accent, small=True, copied=True)
                    measure(sample, 96, theme, accent, "tight-status")
                    with self.assertRaisesRegex(ValueError, "feedback"):
                        measure(sample, 96, theme, accent, "tight")
                    other = ACCENTS[(ACCENTS.index(accent)+1) % len(ACCENTS)]
                    with self.assertRaisesRegex(ValueError, "selection|primary"):
                        measure(sample, 96, theme, other, "tight-status")
                    # The action is still correctly colored. Remove only the selection fill.
                    draw = ImageDraw.Draw(sample)
                    base, ink, _, _ = colors(theme, accent)
                    draw.rectangle((27, 58, 112, 78), fill=tuple(base))
                    draw.rectangle((29, 66, 110, 69), fill=tuple(ink))
                    with self.assertRaisesRegex(ValueError, "fill"):
                        measure(sample, 96, theme, accent, "tight-status")

    def test_fill_must_stop_at_range(self):
        frame = fixture("dark", "graphite")
        selected = colors("dark", "graphite")[3]
        ImageDraw.Draw(frame).rectangle((113, 58, 260, 78), fill=tuple(selected))
        with self.assertRaisesRegex(ValueError, "trailing"):
            measure(frame, 96, "dark", "graphite", "tab")

    def test_reported_focus_needs_a_visible_control_change(self):
        frames = PaletteFrames("dark")
        tag = "en-96-ready-light-rose-"
        original = fixture("light", "rose")
        frames(tag+"shift-selection", original)
        with self.assertRaisesRegex(ValueError, "focus"):
            frames(tag+"tab", original)
        frames(tag+"tab", fixture("light", "rose", ring=True))

    def test_exact_order_scope_and_counts(self):
        def run(profiles, events):
            return Grid(events, lambda key, *_: key).run_grid("light", profiles)

        scopes, events = records()
        self.assertEqual(run(scopes, events), dict(profiles=72, frames=288, copies=72))
        for field, value in (("source_preserved", 1), ("labels", 6), ("width", 571.0), ("fresh", False),
                             ("actual_clipboard", True), ("selection_preserved", False), ("hotkey_free", False)):
            broken = deepcopy(events)
            next(item for item in broken if field in item)[field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                run(scopes, broken)
        for malformed in (scopes[:-1], scopes+[scopes[-1]], [scopes[0], *scopes[:-1]]):
            with self.assertRaises(ValueError):
                run(malformed, events)
        for invalid in (events[:-1], events[1:], events+[events[0]]):
            with self.assertRaises(ValueError):
                run(scopes, invalid)


if __name__ == "__main__":
    unittest.main()
