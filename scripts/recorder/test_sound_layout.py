"""Synthetic controls for the preview sound layout verifier. No screen or device access."""
from copy import deepcopy
from pathlib import Path
import sys
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from sound_layout import IDS, validate


def samples(mode="Half", dpi=96, dark=True):
    setup = dict(sound_layout=True, audio=mode != "Absent", language="en" if dark else "zh",
                 sound=mode if mode != "Absent" else "Original", source="guarded synthetic rear HWND",
                 synthetic_input="Mixed", gif=False, speed="1x", cycles=0, fixture_version=2,
                 timing_matrix=False, dpi=dpi)
    rows, frames = [], []
    for compact in [False, True]:
        resolution = 216-dpi if compact else dpi
        scale = resolution/96
        x = 16
        controls = []
        for name, width in zip(IDS, [36, 24, 180, 32, 52, 68, 80], strict=True):
            disabled = name == "audio" and mode == "Absent" or name == "mute" and mode in ["Absent", "Remove"]
            controls.append(dict(id=name, x=round(x*scale), y=round(116*scale),
                                 width=round(width*scale), height=round(32*scale), enabled=not disabled))
            x += width+4
        w = round((640 if compact else 960)*scale)
        h = round((360 if compact else 720)*scale)
        row = dict(compact=compact, dpi=resolution, mode=mode, width=w, height=h, items=controls,
                   listen_checked=True, output_checked=True, stable=True)
        image = np.full((h, w, 3), 28 if dark else 252, np.uint8)
        b = controls[5]
        mid = b["y"] + b["height"]//2
        foreground = 184 if dark else 62
        for i, height in enumerate((4, 10, 14, 6, 11, 4)):
            left = b["x"] + round((9+i*16/6)*scale)
            radius = round(height*scale/2)
            image[mid-radius:mid+radius, left:left+round(scale)] = foreground
        # A distinct band of narrow strokes stands in for the value.
        image[mid-5:mid+5, b["x"]+round(28*scale):b["x"]+round(60*scale):2] = foreground
        rows.append(row)
        frames.append(image)
    return setup, rows, frames


class SoundLayout(unittest.TestCase):
    def test_both_displays_all_four_original_and_export_states(self):
        for mode in ("Original", "Half", "Remove", "Absent"):
            for dpi in (96, 120):
                for dark in (False, True):
                    setup, rows, frames = samples(mode, dpi, dark)
                    result = validate(setup, rows, frames)
                    self.assertEqual(result["mode"], mode)
                    self.assertEqual([r["dpi"] for r in result["layouts"]], [dpi, 216-dpi])

    def test_denies_old_icon_only_button_missing_silhouette_and_unreadable_labels(self):
        for reason in ("icon", "blank", "missing", "solid", "level", "edge"):
            setup, rows, frames = samples()
            b = rows[-1]["items"][5]
            x, y, w, h = (b[n] for n in ("x", "y", "width", "height"))
            box = frames[-1][y:y+h, x:x+w]
            if reason == "icon":
                b["width"] = 30
            if reason == "blank":
                box[:, 31:] = 28
            if reason == "missing":
                box[:, :31] = 28
            if reason == "solid":
                box[3:-3] = 201
            if reason == "level":
                box[:, :31] = 28
                box[h//2-3:h//2+3, 9:29:2] = 241
            if reason == "edge":
                box[h//2, -1] = 244
            with self.subTest(reason=reason), self.assertRaises(AssertionError):
                validate(setup, rows, frames)

    def test_geometry_state_and_owner_evidence_are_required_in_both_views(self):
        setup, rows, frames = samples("Remove")
        for bad in [dict(dpi=96), dict(stable=False), dict(mode="Original"), dict(output_checked=1),
                    dict(listen_checked=False), dict(height=1), dict(compact=False)]:
            with self.subTest(bad=bad), self.assertRaises(AssertionError):
                validate(setup, [rows[0], {**rows[1], **bad}], frames)
        for index, change in [(1, dict(enabled=True)), (5, dict(enabled=False)), (4, dict(id="audio")),
                              (5, dict(x=2)), (1, dict(y=20)), (6, dict(width=2060))]:
            sample = deepcopy(rows)
            sample[0]["items"][index].update(change)
            with self.subTest(index=index, change=change), self.assertRaises(AssertionError):
                validate(setup, sample, frames)
        for bad in [dict(source="other"), dict(audio=False), dict(timing_matrix=True), dict(sound_layout=False)]:
            with self.subTest(bad=bad), self.assertRaises(AssertionError):
                validate({**setup, **bad}, rows, frames)


if __name__ == "__main__":
    unittest.main()
