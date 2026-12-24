"""Offline negative controls. No native probe, media or process access."""
import json
from pathlib import Path
import runpy
from types import SimpleNamespace
import unittest

S = SimpleNamespace(**runpy.run_path(str(Path(__file__).with_name("soak.py"))))


def evidence():
    lines = ["mode Soak"]
    rows = []
    for i, phase in enumerate(S.TAGS):
        stamp = i * 500
        elapsed = stamp
        if phase == "idle":
            elapsed = S.IDLE[i-521] * 1000
            stamp = 520 * 500 + elapsed
        if phase == "shutdown":
            elapsed = S.SHUTDOWN[i-521-len(S.IDLE)] * 1000
            stamp = 520 * 500 + S.IDLE[-1] * 1000 + elapsed
        lines.append(f"soak-bytes {i} {elapsed} 5000 4097 1 6012 8192 16384 32768 0 65536")
        lines.append(f"retired {i} {phase}")
        rows.append(dict(round=i, phase=phase, wall_ms=stamp+121, cpu_ticks=stamp * 5, threads=3,
                         windows=0, visible=0, handles=40, gdi=0, user=2, private_bytes=200000 + 4*i,
                         working_set_bytes=9000, gpu_instances=0, gpu_shared_bytes=None,
                         gpu_dedicated_bytes=None, gpu_committed_bytes=None))
    return [*lines, "passed release"], rows


class RetirementTests(unittest.TestCase):
    def test_distinct_phases_and_counter_coverage(self):
        lines, rows = evidence()
        result = S.summarize(S.read_samples(lines, rows))
        self.assertTrue(result["review_required"])
        self.assertEqual(result["samples"], 529)
        self.assertAlmostEqual(result["last_idle_cpu_pct"], .05)
        metric = result["metrics"]["private_bytes"]
        self.assertEqual(metric["batches"], [200282, 200682, 201082, 201482, 201882])
        self.assertEqual(metric["late_slope_per_cycle"], 4)
        self.assertEqual(metric["quiet"], [200000 + 4*i for i in range(521,529)])
        self.assertEqual(result["metrics"]["gpu_committed_bytes"]["observed"], 0)
        self.assertNotIn("batches", result["metrics"]["gpu_committed_bytes"])

    def test_missing_heap_or_region_data_does_not_turn_into_zero(self):
        lines, rows = evidence()
        lines[43] = "soak-bytes 21 10500 5000 4097 1 -1 -1 -1 16000 0 8"
        lines[45] = "soak-bytes 22 11000 5000 4097 1 1 2 3 -1 -1 -1"
        report = S.summarize(S.read_samples(lines, rows))
        for metric in ("heap_commit", "region_mapped"):
            self.assertEqual(report["metrics"][metric]["observed"], 499)
            self.assertNotIn("late_slope_per_cycle", report["metrics"][metric])

    def test_reject_wrong_source_and_inconsistent_byte_totals(self):
        for value in ("0 0 0", "4096 4097 1", "5000 4097 0", "5000 4096 1", "6000 4097 2",
                      "-1 0 0", "000 0 0", "6000 4097 -2", "6000 4097", "6000 4097 0 extra"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                S.native_row(f"soak-bytes 0 0 {value} 1 2 3 1 2 3", 0)
        for value in ("1 -1 4 1 2 3", "8 7 9 1 2 3", "1 4 3 1 2 3", "1 2 3 0 1 2",
                      "1 2 3 1 -1 3", "1 2 3 1 2 0", "1 2 3 1 2 9999999999999999999"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                S.native_row(f"soak-bytes 0 0 1 0 0 {value}", 0)

    def test_reject_incomplete_or_replayed_native_evidence(self):
        for idx, value in ((0, "mode Lifecycle"), (-1, "failed driver"), (1, "soak-bytes 1 0 99 0 0 1 2 3 1 2 3"),
                           (2, "retired 0 idle"), (40, "retired 19 seal"), (44, "retired 21 cancel"),
                           (1044, "retired 521 shutdown"), (1056, "retired 527 idle"),
                           (1043, "soak-bytes 521 1000 1 0 0 1 2 3 1 2 3"),
                           (1057, "soak-bytes 528 15100 1 0 0 1 2 3 1 2 3 extra")):
            lines, rows = evidence()
            lines[idx] = value
            with self.subTest(idx=idx), self.assertRaises(ValueError):
                S.read_samples(lines, rows)

    def test_audit_keeps_missing_values_distinct_from_zero_and_booleans(self):
        original = {"value": 0, "observed": None, "review_required": True}
        S.compare_report(dict(reversed(list(original.items()))), original)
        for key, changed in (("value", False), ("observed", 0), ("review_required", 1),
                             ("new", 0), ("value", float("nan"))):
            with self.subTest(key=key), self.assertRaises(ValueError):
                S.compare_report({**original, key: changed}, original)

    def test_default_heap_experiment_cannot_replace_the_natural_idle_control(self):
        lines, rows = evidence()
        slot = lines.index("retired 523 idle") + 1
        experiment = ["mode SoakTrim", *lines[1:slot], "soak-optimize 65000 238", *lines[slot:]]
        clean, meta = S.extract_optimization(experiment, True)
        self.assertEqual(meta, {"at_ms": 65000, "duration_us": 238})
        self.assertEqual(S.read_samples(clean, rows), S.read_samples(lines, rows))
        self.assertEqual(S.extract_optimization(lines, False), (lines, None))
        with self.assertRaises(ValueError):
            S.extract_optimization(lines, True)
        with self.assertRaises(ValueError):
            S.extract_optimization(experiment, False)
        for marker in ("soak-optimize 64000 238", "soak-optimize 69000 100", "soak-optimize 65000 -1",
                       "soak-optimize 65000 3010000", "soak-optimize 65000 238 1", "retired 523 idle"):
            with self.subTest(marker=marker), self.assertRaises(ValueError):
                S.extract_optimization([*experiment[:slot], marker, *experiment[slot+1:]], True)
        with self.assertRaises(ValueError):
            S.extract_optimization([*experiment[:slot], *experiment[slot:slot+1], *experiment[slot:]], True)
        with self.assertRaises(ValueError):
            S.extract_optimization([*experiment[:slot-1], experiment[slot], experiment[slot-1],
                                    *experiment[slot+1:]], True)

    def test_reject_os_sample_drift_and_bad_clocks(self):
        for i, key, value in ((1, "round", True), (7, "cpu_ticks", 0), (8, "phase", "idle"), (9, "visible", 1),
                              (2, "user", -1), (3, "handles", 0), (4, "threads", 3.0), (5, "wall_ms", 0),
                              (20, "private_bytes", None), (21, "unknown", 2), (26, "gpu_instances", -1),
                              (50, "gpu_shared_bytes", "missing"), (521, "wall_ms", 260850),
                              (528, "wall_ms", 450000)):
            lines, rows = evidence()
            rows[i][key] = value
            with self.subTest(i=i), self.assertRaises(ValueError):
                S.read_samples(lines, rows)
        lines, rows = evidence()
        with self.assertRaises(ValueError):
            S.read_samples(lines, rows[:-1])
        with self.assertRaises(ValueError):
            S.read_samples(lines[:-1], rows)
        with self.assertRaises(ValueError):
            json.loads('{"round":1,"round":2}', object_pairs_hook=S.unique)


if __name__ == "__main__":
    unittest.main()
