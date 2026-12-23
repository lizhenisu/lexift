"""Synthetic only. Mutate each required feature independently of the renderer."""
from copy import deepcopy
from fractions import Fraction
from pathlib import Path
import sys
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import effects


def image(stage, mark, pen=False, width=12):
    pixels = np.empty((360, 640, 3), dtype=np.uint8)
    pixels[:] = [51, 85, 170]
    for bit in range(18):
        value = 255 if mark & (1 << bit) else 0
        pixels[6:42, 2+32*bit:30+32*bit] = value
        pixels[200:228, 96+24*bit:116+24*bit] = value
    for i in range(3):
        pixels[66:154, 152+128*i:256+128*i] = [255 if n == i else 0 for n in range(3)]
    phase = 2 if stage == 5 else (mark//32) % 2
    mean, a, b = ((64, 32, 144), (192, 224, 112), (128, 128, 24))[phase]
    pixels[66:94, 584:628] = mean
    pixels[108:144, 584:628] = 20+42*stage
    y, x = np.mgrid[228:356, 8:240]
    pixels[228:356, 8:240] = np.where((x//4+y//4) % 2 == 0, mean+56, mean-56)[..., None]
    if stage >= 2:
        pixels[245:331, 42:198] = mean
    for i in range(4):
        if stage < 4:
            pixels[256:304, 296+i*24:320+i*24] = [a, b, a, b][i]
        else:
            pixels[244:316, 272+i*36:308+i*36] = [a, b, a, b][i]
    if pen:
        # Stamp independently rasterised discs along the path, including
        # the rounded end caps of the physical 12-DIP pencil.
        extent = (width+1)//2
        dy, dx = np.mgrid[-extent:extent+1, -extent:extent+1]
        disc = dx**2+dy**2 <= (width/2)**2
        for x in range(462, 609):
            y = 246+round((x-462)*84/146)
            pixels[y+dy[disc], x+dx[disc]] = [217, 71, 43]
    return pixels


def sequence(fps, paused):
    count = 4*fps
    stages = [0]*(fps//3) + [1]*(fps//2) + [2]*(fps//2) + [3]*(fps//3)
    stages += [4]*(count-len(stages)-1) + [5]
    samples, rows = [], []
    for i, stage in enumerate(stages):
        mark = (260000 + i*200//fps + (260 if i >= fps*3 else 0) +
                (270 if paused and i == count-1 else 0)) % (1 << 18)
        samples.append(dict(marker=mark, stage=stage, phase=2 if stage == 5 else (mark//32)%2,
                            pen=690 if i >= 3*fps else 0, mosaic=3, lens=5))
        rows.append(dict(pts=i*60000//fps, **effects.COLOR))
    pause = dict(lower_ms=1260, upper_ms=1410)
    tail = dict(active_lower_ms=3800, active_upper_ms=4200, paused_lower_ms=1310, paused_upper_ms=1490) if paused else None
    clock = dict(frequency=10_000_000, pid=31, trigger=120000, preview=200000)
    slot = dict(pid=31, request=9, fps=fps, frames=count, pts=(count-1)*10_000_000//fps,
                fresh=121000, source=122000, sealed=190000, marker=samples[-1]["marker"])
    return samples, rows, Fraction(1, 60000), fps, pause, tail, clock, slot


class EffectTests(unittest.TestCase):
    def test_valid_controlled_sources(self):
        for phase in range(6):
            for mark in (512, 544, 64960, 64992):
                observed = effects.observe(image(phase, mark, pen=phase >= 4))
                self.assertEqual((observed["marker"], observed["stage"]), (mark, phase))
                self.assertEqual(observed["pen"] > 0, phase >= 4)

    def test_physical_pencil_has_full_width_and_round_ends_at_both_dpis(self):
        for dpi, width in ((96, 12), (120, 15)):
            with self.subTest(dpi=dpi):
                data = image(4, 544, True, width)
                self.assertGreater(effects.observe(data, dpi)["pen"], 1600)
                with self.assertRaises(AssertionError):
                    effects.observe(image(4, 544, True, width=3), dpi)
                data[278, 518] = [51, 85, 170]
                with self.assertRaises(AssertionError):
                    effects.observe(data, dpi)

    def test_each_pixel_witness_fails_independently(self):
        for y, x, bad in (
            (214, 106, 255), (23, 16, 120), (105, 201, 0), (1, 411, 0), (179, 218, 0),
            (123, 606, 0), (79, 601, 255), (270, 210, 255), (283, 109, 120),
            (280, 284, 224), (280, 314, 32), (280, 374, 144), (280, 404, 32),
            (276, 460, [219, 73, 40]),
        ):
            with self.subTest(position=(x, y)):
                changed = image(4, 512, True)
                changed[y, x] = bad
                with self.assertRaises(AssertionError):
                    effects.observe(changed)
        missing = image(4, 512, True)
        missing[252:350, 500:536] = [51, 85, 170]
        with self.assertRaises(AssertionError):
            effects.observe(missing)

    def test_previous_frame_lens_mosaic_and_unscaled_source(self):
        target = image(4, 544)
        for y, x, source in ((slice(244, 316), slice(272, 416), image(4, 512)),
                             (slice(244, 316), slice(272, 416), image(2, 544)),
                             (slice(260, 320), slice(60, 168), image(2, 512)),
                             (slice(260, 320), slice(60, 168), image(0, 544))):
            changed = target.copy()
            changed[y, x] = source[y, x]
            with self.assertRaises(AssertionError):
                effects.observe(changed)

    def test_live_and_paused_finish_all_clocks_and_last_slot(self):
        for fps in (30, 60):
            for paused in (False, True):
                args = sequence(fps, paused)
                actual = effects.evaluate(*args)
                self.assertEqual((actual["fps"], actual["visible_hz"]), (fps, fps))
                self.assertEqual(actual["ending_paused"], paused)
                for container, key, val in (
                    (7, "marker", 0), (7, "frames", 5), (7, "pts", 3000),
                    (7, "source", 110000), (7, "fresh", 100000), (7, "pid", 64),
                    (6, "preview", 122010), (4, "lower_ms", 990),
                ):
                    bad = deepcopy(args)
                    bad[container][key] = val
                    with self.assertRaises(AssertionError):
                        effects.evaluate(*bad)
                for index, key, value in (
                    (fps*3-1, "pen", 420), (fps*3, "pen", 0), (-1, "phase", 0),
                    (-1, "stage", 4), (0, "stage", 3),
                ):
                    bad = deepcopy(args)
                    bad[0][index][key] = value
                    with self.assertRaises(AssertionError):
                        effects.evaluate(*bad)
                held = deepcopy(args)
                for item in held[0][:fps]:
                    item["marker"] = 260000
                with self.assertRaises(AssertionError):
                    effects.evaluate(*held)
                if paused:
                    changed = deepcopy(args)
                    changed[5]["active_upper_ms"] = 3100
                    with self.assertRaises(AssertionError):
                        effects.evaluate(*changed)

    def test_preserves_h264_and_timestamp_checks(self):
        rows = sequence(60, False)[1]
        track = dict(codec_type="video", codec_name="h264", profile="High", pix_fmt="yuv420p",
                     width=640, height=360, avg_frame_rate="60/1", time_base="1/60000",
                     nb_frames=str(len(rows)), duration="4.000000", **effects.COLOR)
        self.assertEqual(effects.check_stream([track], rows, 60), Fraction(1, 60000))
        for key, value in (("duration", "4.1"), ("codec_name", "hevc"), ("profile", "Main"),
                           ("width", 638), ("color_space", "smpte170m"), ("avg_frame_rate", "59/1")):
            with self.assertRaises(AssertionError):
                effects.check_stream([dict(track, **{key: value})], rows, 60)
        with self.assertRaises(AssertionError):
            effects.check_stream([track, dict(codec_type="audio")], rows, 60)
        for key, value in (("pts", 11004), ("color_range", "pc")):
            changed = deepcopy(rows)
            changed[11][key] = value
            with self.assertRaises(AssertionError):
                effects.check_stream([track], changed, 60)

    def test_affinity_profile_and_role_validation(self):
        setup = dict(profile="2"*32, sha256="A"*64, fps=30, language="en", dpi=120,
                     source="guarded synthetic rear HWND", fixture_version=3, dynamic_ink=True,
                     ink_affinity=17, motion="Moving", speed="1x", ink_probe="None",
                     finish_paused=False, audio=False, gif=False, standard=False,
                     edited=False, scene_proof=False, drawing=False)
        actions = [dict(step="ready", dpi=120, controls=effects.CONTROLS)] + [
            dict(step="video-selection", selected=["record-30", "record-high"]) for _ in range(2)
        ] + [dict(step="recording-options", phase=state, mutable=[]) for state in ("running", "paused")]
        layers = [dict(phase=phase, drawing=drawing, owned=True, ink=17, plane=17, tools=17, bar=17)
                  for phase, drawing in effects.LAYER_STEPS]
        def check():
            effects.check_setup(setup, layers, actions, "2"*32, "A"*64)
        check()
        for row, key, bad in [(setup, "fixture_version", 2), (setup, "audio", True),
                              (setup, "profile", "3"*32), (actions[-1], "mutable", ["record-audio"])] + [
                                  (row, role, 0) for row in layers for role in ("plane", "tools", "ink", "bar")]:
            old, row[key] = row[key], bad
            with self.assertRaises(AssertionError):
                check()
            row[key] = old

    def test_exact_drawing_sequence_avoids_tools_and_wrong_focus(self):
        for dpi, height, bottom in ((96, 94, 100), (120, 118, 127), (120, 163, 172)):
            rows = [dict(when=phase, tool=tool, dpi=dpi, plane_focus=phase=="activated",
                         tools_height=height, tools_bottom=bottom)
                    for tool in ("anno-mosaic-area", "anno-lens", "anno-pencil")
                    for phase in ("before", "activated")]
            effects.check_paths(rows, dpi)
            for key, value in (("tool", "anno-lens"), ("dpi", 144), ("plane_focus", False),
                               ("target", "outside"), ("tools_height", 0), ("tools_bottom", 245)):
                changed = deepcopy(rows)
                changed[1][key] = value
                with self.assertRaises(AssertionError):
                    effects.check_paths(changed, dpi)
            with self.assertRaises(AssertionError):
                effects.check_paths(rows[:-1], dpi)

    def test_rejects_paths_before_access(self):
        args = ["20261223T000000.0000000Z", "a"*32, "1"*64, "lexift-next-abcdefgh.part.mp4", "2"*64]
        for idx, value in [(0, ".."), (1, "../profile"), (2, "x"*64), (3, "user.mp4"), (4, "")]:
            invalid = list(args)
            invalid[idx] = value
            with self.assertRaises(AssertionError):
                effects.inspect(*invalid, state={})


if __name__ == "__main__":
    unittest.main()
