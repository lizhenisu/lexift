"""Synthetic controls for the host clock, receipts and counter interpretation."""
from copy import deepcopy
import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import retirement as check

APP, CARD = "A"*64, "C"*64


def controls():
    # Return only synthetic observations. No profile or native commands.
    tables = {
        "setup.json": [dict(language="zh", cycles=0, owner="controlled", physical_source="fixture HWND",
                            hash=APP, source_sha256=CARD, retirement=True)],
        "requests.jsonl": [dict(check.REQUEST) for _ in range(3)],
        "release.json": [dict(absent_ms=140100, seen_ms=140300, same_process=True)],
        "result.json": [dict(status="passed", requests=3, user_desktop=False, idle=False)],
        "passes.jsonl": [], "timing.jsonl": [], "checks.jsonl": [], "usage.jsonl": []
    }
    for n, ((phase, dpi), start) in enumerate(zip(check.PHASES, [100, 20000, 144000], strict=True), 1):
        tables["passes.jsonl"].append(dict(start_ms=start, drag_ms=start+100, result_ms=start+500,
                                           closed_ms=start+800, phase=phase, dpi=dpi, requests=n, exact=True))
        tables["timing.jsonl"].append(dict(stage="retirement-"+phase, dpi=dpi, visible_ms=51.0))
        tables["checks.jsonl"].append(dict(stage="retirement-"+phase, count=n, code=200, input_match=True,
                                           source="AUTO", target="ZH-HANS"))
    times = [0, 960, 20900, *(25800+i*15000 for i in range(8)), 140500, 143500, 144900]
    for label, t in zip(check.ORDER, times, strict=True):
        row = dict(label=label, at_ms=t, cpu_ticks=t*20, private=5200000, working=4100000,
                   handles=401, threads=23, gpu_count=0, retry=None, gpu_dedicated=None,
                   gpu_shared=None, gpu_commit=None)
        if label == "loaded":
            row.update(gpu_count=1, gpu_commit=256, gpu_dedicated=0, gpu_shared=256)
        tables["usage.jsonl"].append(row)
    return tables


def replay(tables, final=False):
    def fetch(leaf):
        return "".join(json.dumps(row)+"\r\n" for row in tables[leaf]).encode("ascii")
    return check.review(fetch, APP, CARD, final)


class HostTests(unittest.TestCase):
    def setUp(self):
        self.data = controls()
        self.data["retirement.json"] = [replay(self.data)]

    def test_real_interval_required_even_for_an_inactive_engine(self):
        summary = replay(self.data, True)
        self.assertEqual((summary["idle_ms"], summary["memory_instances"]), (105000, 1))
        self.assertEqual(summary["absent_after_drag_ms"], 120000)
        self.assertEqual(summary["observed_after_drag_ms"], 120200)
        self.assertEqual(summary["idle_cpu_ticks"], 2100000)

    def test_heap_probe_preserves_the_release_and_rejects_changed_counts(self):
        for arm in ("observe", "offer"):
            data = deepcopy(self.data)
            data["setup.json"][0]["heap"] = arm
            cost = 0 if arm == "observe" else 1124000
            item = dict(action=arm, duration_ns=cost,
                        before=[[120, 240, 480], [390, 20, 230]],
                        after=[[120, 240, 480], [320, 20, 230]])
            data["heap.json"] = [item]
            result = replay(data)
            self.assertEqual(result["heap"], item)
            self.assertEqual(result["exact"], 3)
            with self.assertRaises(ValueError):
                replay(data, True)
            data["retirement.json"] = [result]
            self.assertEqual(replay(data, True), result)
            for name, value in (("action", "different"), ("before", [None, None]),
                                ("after", [[2, 1, 3], [1, 2, 4]]), ("duration_ns", not cost),
                                ("duration_ns", int(not cost)), ("before", [[1, 2, 3], [0, 2, 3]])):
                copy = deepcopy(data)
                copy["heap.json"][0][name] = value
                with self.subTest(arm=arm, name=name), self.assertRaises(ValueError):
                    replay(copy)
            data["heap.json"].append(item)
            with self.assertRaises(ValueError):
                replay(data)

    def test_corrupt(self):
        for name, index, changes in [
            ("release.json", 0, dict(same_process=1)),
            ("release.json", 0, dict(absent_ms=139999)),
            ("release.json", 0, dict(seen_ms=139000)),
            ("release.json", 0, dict(seen_ms=142500)),
            ("setup.json", 0, dict(hash=CARD)),
            ("setup.json", 0, dict(source_sha256=APP)),
            ("passes.jsonl", 2, dict(start_ms=140450)),
            ("passes.jsonl", 1, dict(start_ms=1000)),
            ("passes.jsonl", 0, dict(exact=1)),
            ("requests.jsonl", 1, dict(input="x")),
            ("checks.jsonl", 2, dict(input_match=False)),
            ("usage.jsonl", 4, dict(cpu_ticks=0)),
            ("usage.jsonl", 4, dict(threads=0)),
            ("usage.jsonl", 4, dict(at_ms=45000)),
            ("usage.jsonl", 1, dict(gpu_commit=None)),
            ("usage.jsonl", 6, dict(gpu_commit=0)),
            ("timing.jsonl", 2, dict(visible_ms=9000)),
        ]:
            copy = deepcopy(self.data)
            copy[name][index].update(changes)
            with self.subTest(name=name, index=index, keys=list(changes)), self.assertRaises(ValueError):
                replay(copy)

    def test_dropped_and_duplicate_steps(self):
        for name in self.data:
            for excess in (True, False):
                copy = deepcopy(self.data)
                if excess:
                    copy[name].append(copy[name][-1].copy())
                else:
                    copy[name].pop()
                with self.subTest(name=name, excess=excess), self.assertRaises(ValueError):
                    replay(copy, True)

    def test_final_and_intermediate_results_are_distinct(self):
        self.data["retirement.json"][0]["exact"] = 2
        replay(self.data)
        with self.assertRaises(ValueError):
            replay(self.data, True)
        with self.assertRaises(ValueError):
            check.rows(b'{"same_process":true,"same_process":true}')


if __name__ == "__main__":
    unittest.main()
