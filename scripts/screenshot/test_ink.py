"""Fault injection for the independent screenshot ink observer."""

import copy
import importlib.util
import json
import struct
import tempfile
import unittest
import zlib
from pathlib import Path

SPEC = importlib.util.spec_from_file_location("verify_ink", Path(__file__).with_name("verify_ink.py"))
ink = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(ink)


def make_trace():
    samples = [2 + 2 * (i // 2) for i in range(78)]
    return {
        "input": [i * 8.5 for i in range(78)],
        "seen": [n * 8.5 - 5 for n in samples],
        "visible_at": samples,
        "samples": 78, "distinct": 39, "missing": 0, "backwards": 0,
    }


def png(pixels):
    def chunk(name, data):
        return (struct.pack(">I", len(data)) + name + data
                + struct.pack(">I", zlib.crc32(name + data)))

    scanlines = b"".join(b"\0" + pixels[i:i + 2420] for i in range(0, len(pixels), 2420))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 605, 335, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(scanlines)) + chunk(b"IEND", b""))


def draw(strokes):
    pixels = bytearray(b"\x44\x55\x66\xff" * 605 * 335)
    for x, y, width, height in strokes:
        for line in range(y, y + height):
            i = (line * 605 + x) * 4
            pixels[i:i + width * 4] = b"\x25\x6f\xe3\xff" * width
    return pixels


class Tests(unittest.TestCase):
    def test_sampling_and_rank(self):
        report, values, gaps = ink.check_trace(make_trace())
        self.assertEqual(report["updates"], 39)
        self.assertEqual(report["coalesced"], 39)
        self.assertEqual(values, [12.0, 3.5] * 39)
        self.assertEqual(gaps, [17.0] * 38)
        self.assertEqual(ink.summary(list(range(1, 101)))["p95"], 95)

    def test_poll_clock_matches_every_input_and_observed_edge(self):
        row = make_trace()
        row["edges"] = [2 * ((i + 1) // 2) for i in range(78)]
        row["timeline_ms"] = [
            t + d for t in row["input"] for d in (0, 0, 0, 0.125, 0.25, 3.25, 3.5)
        ]
        report, *_ = ink.check_trace(row, require_timing=True)
        phases = report["timing"]["phases_ms"]
        self.assertEqual(phases["move"]["max"], 0.125)
        self.assertEqual(phases["readback"]["p95"], 3.)
        self.assertEqual(report["timing"]["slowest"]["readback_ms"], 6.)
        # The final edge can arrive on a poll after the last movement.
        drained = copy.deepcopy(row)
        drained["samples"] += 1
        drained["visible_at"][-2:] = [79, 79]
        drained["seen"][-2:] = [667.0, 667.0]
        drained["edges"][-1:] = [76, 78]
        drained["timeline_ms"].extend([659., 663., 663., 663., 663.5, 666., 667.])
        tail, *_ = ink.check_trace(drained)
        self.assertEqual(tail["timing"]["samples"], 79)
        self.assertEqual(tail["timing"]["slowest"]["wait_ms"], 4.)
        for field in ("edges", "timeline_ms"):
            broken = copy.deepcopy(row)
            del broken[field]
            with self.assertRaises(ValueError):
                ink.check_trace(broken)
            with self.assertRaises(ValueError):
                ink.check_trace(row | {field: row[field][:-1]})
        with self.assertRaises(ValueError):
            ink.check_trace(make_trace(), require_timing=True)
        for field, index, value in (
            ("timeline_ms", 1, -1), ("timeline_ms", 9, 8.6), ("timeline_ms", 13, 12.5),
            ("timeline_ms", 3, float("nan")), ("timeline_ms", 12, True),
            ("edges", 0, 1), ("edges", 0, 2), ("edges", 2, 1), ("edges", 77, 77),
            ("edges", 10, 10.0),
        ):
            bad = copy.deepcopy(row)
            bad[field][index] = value
            with self.subTest(field=field, index=index), self.assertRaises(ValueError):
                ink.check_trace(bad)

    def test_incomplete_or_contradictory_trace(self):
        for field, value in (("missing", 1), ("backwards", 1), ("distinct", 40),
                             ("samples", 90), ("seen", [0] * 77)):
            with self.subTest(field=field), self.assertRaises(ValueError):
                ink.check_trace(make_trace() | {field: value})
        for field, index, value in (
            ("input", 4, 0), ("input", 1, float("nan")), ("seen", 1, float("inf")),
            ("seen", 5, 25), ("seen", 1, 13), ("visible_at", 0, 0),
            ("visible_at", 3, 3), ("visible_at", 0, True),
        ):
            bad = make_trace()
            bad[field][index] = value
            with self.subTest(field=field, index=index), self.assertRaises(ValueError):
                ink.check_trace(bad)

    def test_real_decoder_and_negative_pixels(self):
        lines = [(42, y - 3, 508, 6) for y in (62, 132, 202, 272)]
        box = [(140, 70, 300, 190)]
        for cadence, shapes, count in ((True, lines, 12192), (False, box, 57000)):
            pixels = draw(shapes)
            extracted = ink.decode(png(pixels))
            self.assertEqual(extracted, pixels)
            self.assertEqual(ink.check_geometry(extracted, cadence), count)
            for left, top in ((40, 30), (590, 300)):
                with self.assertRaises(ValueError):
                    ink.check_geometry(draw(shapes + [(left, top, 1, 1)]), cadence)
            pixels[(605 * (62 if cadence else 110) + 225) * 4] = 0
            with self.assertRaises(ValueError):
                ink.check_geometry(pixels, cadence)
            pixels[3] = 0
            with self.assertRaises(ValueError):
                ink.check_geometry(pixels, cadence)
        with self.assertRaises(ValueError):
            ink.decode(b"invalid")

    def test_cursor_identity(self):
        records = []
        for i, (x, y, name) in enumerate(ink.SEQUENCE):
            stage = ("create" if i == 0 else "handles" if i < 11
                     else "held-move" if i < 14 else "held-down")
            records.append({"stage": f"120-cursor-{stage}", "x": x, "y": y,
                            "expected": name, "observed": name, "held": i in (11, 14), "stable": 3})
        ink.check_cursors(records, 120)
        for idx, key, value in ((0, "observed", "arrow"), (1, "x", 141), (4, "stable", 2),
                                (11, "held", False), (14, "stage", "120-cursor-handles")):
            bad = copy.deepcopy(records)
            bad[idx][key] = value
            with self.assertRaises(ValueError):
                ink.check_cursors(bad, 120)

    def test_metadata_and_boundaries(self):
        stamp = "20261219T230000.0000000Z"
        sha = "a" * 64
        with self.assertRaises(ValueError):
            ink.inspect("../" + stamp, sha)
        with self.assertRaises(ValueError):
            ink.inspect(stamp, "wrong")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            case = root / stamp
            case.mkdir()
            setup = {"sha": sha, "suite": "InkPointer", "locale": "en",
                     "clipboard": "isolated", "source": "generated HWND"}
            (case / "setup.json").write_text(json.dumps(setup), encoding="utf-8")
            (case / "result.json").write_text('{"status":"failed"}', encoding="utf-8")
            before, ink.ROOT = ink.ROOT, root
            try:
                with self.assertRaises(ValueError):
                    ink.inspect(stamp, sha)
                with self.assertRaises(ValueError):
                    ink.inspect(stamp, "b" * 64)
                with self.assertRaises(ValueError):
                    ink.read_file(case, "setup.json", 10)
            finally:
                ink.ROOT = before


if __name__ == "__main__":
    unittest.main()
