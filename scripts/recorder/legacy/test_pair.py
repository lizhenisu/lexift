"""In-memory checks. No recording, files from the desktop or clipboard."""
from copy import deepcopy
import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check
from measure import order
from pair import compile_matrix, pair, stamp, verify_clip
from review import assess, resource_cost, validate


def fixture(mode):
    batches = []
    for index, backend in enumerate(order(mode)):
        source = check.rows(mode, index, backend)
        for item in source:
            for n, point in enumerate(item["cost"]["samples"]):
                point.update(host_cycles=point["at_us"] * 2,
                             worker_cycles=n * 1000 if backend == "next" and n in (1, 2) else 0)
        validate(source, mode, backend, cycles=True)
        batches.append([dict(raw, index=index, backend=backend, movie_sha256="1" * 64,
                             prepare_plus_encoded_us=raw["prepare_us"] + raw["encoded_us"],
                             rate=raw["fps"] if raw["moving"] else 0, actual_bps=100000,
                             patch_mae=1.0, patch_mae_p95=2, probe_s=.02, decode_s=.1,
                             **resource_cost(raw)) for raw in source])
    report = dict(assess(mode, batches), mode=mode, status="passed", failures=[], unmeasured_cpu=[],
                  session="1" * 32, decoded="1" * 64)
    return json.loads(json.dumps(report)), batches


class Tests(unittest.TestCase):
    def test_distinct_review_and_session(self):
        self.assertEqual(stamp("20261225T120000.123456Z"), "20261225T120000.123456Z")
        for name in ("..", "X20261225T000000.000000Z", "20261225T000000_000000Z"):
            with self.assertRaises(ValueError):
                stamp(name)
        with self.assertRaises(ValueError):
            pair("bad", "x", "", "x", "")

    def test_clip_identity_and_cost(self):
        report, batches = fixture("HdMatrix")
        raw = check.rows(report["mode"], 1, "next")[0]
        for old, actual in zip(raw["cost"]["samples"], batches[1][0]["cost"]["samples"], strict=True):
            old.update(host_cycles=actual["host_cycles"], worker_cycles=actual["worker_cycles"])
        entry = batches[1][0]
        verify_clip(raw, entry, 1, "next", "1"*64)
        for name, value in (("backend", "rc18"), ("index", 0), ("clip", 2), ("sealed_us", 100),
                            ("prepare_plus_encoded_us", 1), ("movie_sha256", "2"*64),
                            ("rate", 26.99), ("rate", 31), ("patch_mae", float("inf")),
                            ("decode_s", -1), ("record_cpu_pct", 0), ("worker_cycles", 9)):
            with self.subTest(name=name), self.assertRaises(ValueError):
                verify_clip(raw, dict(entry, **{name: value}), 1, "next", "1"*64)
        with self.assertRaises(ValueError):
            verify_clip(raw, dict(entry, extra=True), 1, "next", "1"*64)

    def test_both_full_matrices(self):
        for mode in ("HdMatrix", "CostMatrix"):
            report, batches = fixture(mode)
            summary = compile_matrix(mode, report, batches)
            self.assertEqual(summary["clips"], 328)
            self.assertEqual(summary["frames"], 32472)
            self.assertEqual(len(summary["groups"]), 9)
            for key, invalid in (("mode", "HdSmoke"), ("status", "failed"), ("failures", [{}]),
                                 ("next_adapter_experiment", "warp"), ("unmeasured_cpu", [{}])):
                with self.subTest(field=key), self.assertRaises(ValueError):
                    compile_matrix(mode, dict(report, **{key: invalid}), batches)
            wrong = deepcopy(report)
            wrong["gates"]["overall"]["metrics"]["sealed_us"]["p95"] += 1
            with self.assertRaises(ValueError):
                compile_matrix(mode, wrong, batches)
            with self.assertRaises(ValueError):
                compile_matrix(mode, report, batches[:-1])


if __name__ == "__main__":
    unittest.main()
