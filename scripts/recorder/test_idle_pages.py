"""Offline controls for the controlled recording host's headless interval."""
from pathlib import Path
import runpy
import unittest

reviewer = runpy.run_path(str(Path(__file__).with_name("host-lifetime.py")))
changes = reviewer["page_changes"]
decisions = reviewer["decisions_by_key"]


class IdleInterval(unittest.TestCase):
    def setUp(self):
        self.markers = [dict(step="headless", elapsed_ms=59000),
                        dict(step="pages", elapsed_ms=64100)]
        self.before = dict(elapsed_ms=60610, handles=237, threads=9, visible=0,
                           private_bytes=61931520, working_set_bytes=51732352)
        self.after = dict(handles=229, threads=5, visible=0,
                          private_bytes=61947904, working_set_bytes=3072000)

    def test_private_growth_remains_visible_after_working_set_drops(self):
        report = changes(self.markers, self.before, self.after)
        self.assertEqual(report["delta"]["private_bytes"], 16384)
        self.assertEqual(report["delta"]["threads"], -4)
        self.assertLess(report["delta"]["working_set_bytes"], 0)
        self.assertEqual(report["before"], self.before)

    def test_reject_incomplete_or_stale_grace_period(self):
        for rows in ([], self.markers[:1], self.markers[::-1], self.markers*2,
                     [self.markers[0], dict(step="pages", elapsed_ms=60900)]):
            with self.assertRaises(AssertionError):
                changes(rows, self.before, self.after)
        for stamp in (None, 60499, 63000, 65000, 60611.4):
            with self.assertRaises(AssertionError):
                changes(self.markers, {**self.before, "elapsed_ms": stamp}, self.after)

    def test_idle_ratio_and_typed_report(self):
        idle = dict(wall_ms=15000.0, cpu_ms=15, processors=4, percent_machine=0.025)
        reviewer["check_idle"](idle)
        for key, bad in (("wall_ms", 14900), ("cpu_ms", True), ("cpu_ms", -1), ("cpu_ms", 100000),
                         ("processors", 0), ("percent_machine", 0), ("percent_machine", float("nan"))):
            with self.assertRaises(AssertionError):
                reviewer["check_idle"]({**idle, key: bad})
        sample = dict(before=self.before, delta=-1, status=True)
        reviewer["compare_summary"](sample, dict(sample))
        for key, changed in (("before", self.after), ("delta", "-1"), ("status", 1)):
            with self.assertRaises(AssertionError):
                reviewer["compare_summary"](sample, {**sample, key: changed})

    def test_decision_requires_focus_and_preservation(self):
        schedule = [("initial-enter", 13), ("escape", 27), ("keep", 13), ("discard", 13)]
        rows = [dict(action=a, key=k, initial="dialog", active="video-"+a if i > 1 else "dialog",
                     preserved=i < 3, reverse=i == 3) for i,(a,k) in enumerate(schedule)]
        self.assertEqual(decisions(rows), 4)
        for bad in (rows[:-1], rows[::-1], rows + rows[:1]):
            with self.assertRaises(AssertionError):
                decisions(bad)
        for i, key, value in ((0,"initial","video-discard"), (1,"key",13), (0,"active","video-discard"),
                              (3,"active","video-keep"), (2,"preserved",False), (3,"reverse",False),
                              (2,"preserved",1), (2,"key",13.0)):
            trial = [r.copy() for r in rows]
            trial[i][key]=value
            with self.assertRaises(AssertionError):
                decisions(trial)

    def test_reject_bad_counters(self):
        for key, wrong in (("private_bytes", 0), ("working_set_bytes", False), ("visible", True),
                           ("visible", 1), ("threads", -1), ("handles", 2**63)):
            with self.assertRaises(AssertionError):
                changes(self.markers, {**self.before, key: wrong}, self.after)
            with self.assertRaises(AssertionError):
                changes(self.markers, self.before, {**self.after, key: wrong})


if __name__ == "__main__":
    unittest.main()
