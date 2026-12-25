"""A separate static series must never satisfy the regular ABBA matrix."""
from copy import deepcopy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check
from measure import INTERVALS, order
from review import assess, cases, interval_summary, resource_cost, validate


def static_batch(mode, index, backend):
    reference = "CostSmoke" if mode == "CostIntervals" else "HdSmoke"
    result = check.rows(reference, index, backend)[-2:]
    for i, record in enumerate(result, 1):
        record.update(clip=i, duration_us=13200000, frames=record["fps"]*132//10)
        cost = record["cost"]
        points = []
        for n, offset in enumerate([0, *(50000 + j*2200000 for j in range(7)), 13350000]):
            t = i*14000000 + offset
            child = backend == "next"
            active = child and 1 <= n <= 7
            points.append(dict(at_us=t, user_ticks=7*t, kernel_ticks=3*t, terminated=0, job_peak=4000000,
                               processes=i+int(n > 0) if child else 1, active=1+int(active),
                               host_cycles=t*2, worker_cycles=n*2000 if active else 0))
        cost.update(samples=[*points[:2], *points[-2:]], interior=points[2:-2])
    return result


def analyze(mode, batches):
    measured, missing = [], []
    for backend, batch in zip(order(mode), batches, strict=True):
        rows = validate(batch, mode, backend, cycles=True, gaps=missing)
        measured.append([dict(raw, **resource_cost(raw)) for raw in rows])
    return interval_summary(mode, measured), missing


class Tests(unittest.TestCase):
    def test_two_static_clips_per_batch(self):
        for mode in INTERVALS:
            self.assertEqual(order(mode), ["rc18", "next", "next", "rc18"])
            self.assertEqual(cases(mode), [(96, 30, "High", False), (120, 60, "High", False)])
            batches = [static_batch(mode, i, b) for i, b in enumerate(order(mode))]
            report, gaps = analyze(mode, batches)
            self.assertFalse(gaps)
            self.assertEqual(report["missing_intervals"], 0)
            self.assertEqual(len(report["clips"]), 8)
            for clip in report["clips"]:
                self.assertEqual(clip["cpu_pct"], 100)
                for interval in clip["intervals"]:
                    self.assertEqual(interval["host_cycles"], 4400000)
                    self.assertEqual(interval["cpu_pct"], 100)
            with self.assertRaises(ValueError):
                assess(mode, batches)
            with self.assertRaises(ValueError):
                validate(batches[0], "CostMatrix", "rc18", cycles=True)

    def test_unobserved_time_is_never_free(self):
        mode = "CostIntervals"
        batches = [static_batch(mode, i, b) for i, b in enumerate(order(mode))]
        cost = batches[2][1]["cost"]
        seq = [cost["samples"][1], *cost["interior"], cost["samples"][2]]
        for count in (1, 6):
            for item in seq[1:count+1]:
                for kind in ("user_ticks", "kernel_ticks"):
                    item[kind] = seq[0][kind]
            report, gaps = analyze(mode, batches)
            self.assertEqual(report["missing_intervals"], count)
            self.assertIsNone(report["clips"][5]["intervals"][0]["cpu_pct"])
            self.assertEqual(gaps, [] if count == 1 else [2])
            self.assertEqual(report["clips"][5]["cpu_pct"], 100 if count == 1 else None)

    def test_bad_intervals(self):
        mode = "HdIntervals"
        original = static_batch(mode, 1, "next")
        for key, bad in (("worker_cycles", 0), ("worker_cycles", 2000), ("host_cycles", 0),
                         ("job_peak", 0), ("active", 1), ("terminated", 1), ("user_ticks", 0),
                         ("kernel_ticks", 0), ("at_us", 14500000), ("processes", 3)):
            rows = deepcopy(original)
            rows[0]["cost"]["interior"][0][key] = bad
            with self.subTest(key=key, value=bad), self.assertRaises(ValueError):
                validate(rows, mode, "next", cycles=True)
        for broken in ([], original[0]["cost"]["interior"][:4], None):
            rows = deepcopy(original)
            rows[0]["cost"]["interior"] = broken
            with self.assertRaises(ValueError):
                validate(rows, mode, "next", cycles=True)
        for patch in (dict(moving=True), dict(frames=66, duration_us=2200000)):
            rows = deepcopy(original)
            rows[0].update(patch)
            with self.assertRaises(ValueError):
                validate(rows, mode, "next", cycles=True)


if __name__ == "__main__":
    unittest.main()
