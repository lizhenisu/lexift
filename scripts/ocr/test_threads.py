"""Synthetic controls for the per-operator OCR scheduling experiment."""
from copy import deepcopy
from pathlib import Path
import runpy
from types import SimpleNamespace
import unittest

T = SimpleNamespace(**runpy.run_path(str(Path(__file__).with_name("threads.py"))))


class Timing(unittest.TestCase):
    def setUp(self):
        self.reference = {name: i+7 for i, name in enumerate(T.NAMES)}
        rows = []
        for i, sequence in enumerate(T.ORDERS):
            for n in sequence:
                ticks = 10000000 * (len(rows)+1)
                groups = [dict(id=name, first_us=97000, chars=chars, exact=True,
                               wall_us=[3000, 5000, 6000, 8000], cpu_100ns=400000)
                          for name, chars in self.reference.items()]
                loaded = dict(cpu_100ns=ticks, handles=168, private=2**20, working=3*2**20,
                              peak_commit=3*2**20, peak_working=4*2**20)
                retired = dict(loaded, cpu_100ns=ticks+2000, handles=153)
                rows.append(dict(block=i, threads=n, groups=groups, loaded=loaded,
                                 retired=retired, idle_us=500000, idle_cpu_100ns=0))
        self.data = dict(rows=rows, available=8)

    def test_equal_groups_and_nearest_rank(self):
        report = T.summarize(self.data, self.reference)
        for n in (2, 3, 4):
            self.assertEqual(report[n]["idle_wall_ms"], 3000)
            self.assertEqual(report[n]["retired_handles"], [153]*6)
            for name in T.NAMES:
                case = report[n]["cases"][name]
                self.assertEqual(case["warm_ms"], dict(n=24, median=5.5, p95=8., maximum=8.))
                self.assertEqual(case["cpu_ms_per_call"], 10.)

    def test_order_coverage_and_counter_consistency(self):
        for change in (
                lambda rows: rows.reverse(), lambda rows: rows.pop(),
                lambda rows: rows[3].update(block=True), lambda rows: rows[2].update(threads=2),
                lambda rows: rows[2].update(idle_us=6000), lambda rows: rows[2].update(idle_cpu_100ns=5000),
                lambda rows: rows[3]["groups"].pop(), lambda rows: rows[5]["loaded"].update(handles=None),
                lambda rows: rows[2]["retired"].update(peak_commit=60),
                lambda rows: rows[4]["loaded"].update(cpu_100ns=400),
                lambda rows: rows[4]["groups"][1].update(exact=1),
                lambda rows: rows[9]["groups"][2].update(id="tall"),
                lambda rows: rows[6]["groups"][1].update(chars=1),
                lambda rows: rows[6]["groups"][1].update(cpu_100ns=0),
                lambda rows: rows[-1]["groups"][0].update(wall_us=[1, 2, True, 3]),
                lambda rows: rows[11]["groups"][6].update(wall_us=[1, 2, 3])):
            source = deepcopy(self.data)
            change(source["rows"])
            with self.assertRaises(ValueError):
                T.summarize(source, self.reference)
        with self.assertRaises(ValueError):
            T.summarize({**self.data, "available": 2}, self.reference)


if __name__ == "__main__":
    unittest.main()
