"""Reject incomplete or reassigned cold resource timing results."""
from pathlib import Path
import sys
import unittest
sys.path.insert(0, str(Path(__file__).resolve().parent))
from cold import CASES, budgets, series, summarize

LABELS = {k:"example" for k in CASES[:-1]}


def fixtures():
    def sample(tick):
        return dict(cpu_100ns=tick, working=300, peak_working=400, private=500,
                    peak_commit=600, handles=164)
    return [dict(serial=i, extension=ext, case=name, workers=n, actual=n if ext else min(2,n), block=b, exact=True,
                 characters=7, verify_us=100+i, reload_us=320+i, warm_us=65, cache_us=12,
                 before=sample(3*i), ready=sample(3*i+1), retired=sample(3*i+2))
            for i,(ext,name,b,n) in enumerate(series(),1)]


class ColdChecks(unittest.TestCase):
    def test_balanced_replay(self):
        report=summarize(fixtures(),LABELS)
        self.assertEqual(report["cycles"],162)
        self.assertEqual(report["peak_handles"],164)
        self.assertEqual(set(report["groups"]["base"]),set(CASES[:-1]))
        self.assertEqual(set(report["groups"]["both"]),set(CASES))
        for variants in report["groups"]["both"].values():
            for n in range(1,4):
                self.assertEqual(variants[n]["post_verify_us"]["median"],220)
                self.assertEqual(variants[n]["reload_us"]["n"],6)

        group = report["paired"]["both"][3]
        self.assertEqual(group["n"], 30)
        self.assertEqual(group["trial_ticks"], 30)
        self.assertEqual(group["verify_us"]["faster"], 15)
        self.assertEqual(report["paired"]["base"][2]["n"], 24)

    def test_default_worker_budget_and_cache_hit(self):
        good = ["verified default extension=true processors=32 workers=3 cached=0",
                "verified default extension=false processors=32 workers=2 cached=0"]
        self.assertEqual(budgets(good)[1]["workers"], 2)
        for invalid in [good[:1], good[::-1], good + good, [good[0].replace("32", "0"), good[1]],
                        [good[0], good[1].replace("workers=2", "workers=3")],
                        [good[0].replace("cached=0", "cached=2"), good[1]]]:
            with self.assertRaises(ValueError):
                budgets(invalid)

    def test_identity_and_count(self):
        for field,value in (("serial",True),("extension",1),("case","ten"),("workers",True),("actual",2),
                            ("block",True),("exact",1),("characters",8),("reload_us",90),
                            ("cache_us",0),("warm_us",1.5),("added",9)):
            items=fixtures()
            items[0][field]=value
            with self.subTest(field=field),self.assertRaises(ValueError):
                summarize(items,LABELS)
        items=fixtures()
        for changed in (items[::-1],items[:-1],items+items[:1]):
            with self.assertRaises(ValueError):
                summarize(changed,LABELS)

    def test_resource_bounds_and_zero_tick(self):
        for field,value in (("handles",166),("working",401),("private",620),
                            ("peak_commit",590),("cpu_100ns",1)):
            items=fixtures()
            items[-1]["retired"][field]=value
            with self.subTest(field=field),self.assertRaises(ValueError):
                summarize(items,LABELS)
        items=fixtures()
        items[0]["ready"]["cpu_100ns"]=items[0]["before"]["cpu_100ns"]
        report=summarize(items,LABELS)
        self.assertIsNone(report["groups"]["both"]["one"][1]["cpu_100ns"])


if __name__=="__main__":
    unittest.main()
