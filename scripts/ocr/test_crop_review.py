"""Metadata-only controls, without model or desktop access."""
from copy import deepcopy
from pathlib import Path
import runpy
from types import SimpleNamespace
import unittest

C = SimpleNamespace(**runpy.run_path(str(Path(__file__).with_name("crop_review.py"))))


class Controls(unittest.TestCase):
    def setUp(self):
        self.label = dict(file="controlled.png", text="Save 한字.")
        self.digest = "4" * 64
        self.size = (180, 52)
        self.item = dict(fixture=self.label["file"], sha256=self.digest, size=list(self.size),
                         chars=8, detected=2, boxes=[[8, 4, 115, 48]], same_as_product=True)
        for key in ("expected", *C.PATHS):
            self.item[key] = dict(edits=0, compact_edits=0, categories=[1, 4, 1, 1, 1])

    def verify(self, row):
        C.validate(row, self.label, self.digest, self.size)

    def test_splits_and_scripts(self):
        specs = C.cases()
        self.assertEqual(list(specs), ["dev", "check"])
        self.assertEqual(len(specs["dev"]), 60)
        self.assertEqual(C.categories("Save 한字."), [1, 4, 1, 1, 1])
        self.verify(self.item)

    def test_changed_crop_evidence_is_rejected(self):
        for key, value in (
            ("fixture", "else.png"), ("sha256", "0"*64), ("size", [180, 53]), ("chars", 9),
            ("detected", False), ("detected", 0), ("boxes", []), ("boxes", [[0, 4, 0, 43]]),
            ("boxes", [[-1, 4, 5, 10]]), ("boxes", [[0, 0, 181, 52]]), ("boxes", [[0, 0, 1, 53]]),
            ("same_as_product", 1), ("unexpected", 2), ("product", {}), ("expected", {}),
        ):
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                self.verify({**self.item, key: value})

    def test_impossible_counts_and_space_claims(self):
        for key, value in (
            ("edits", -1), ("edits", 9), ("compact_edits", 1), ("edits", False),
            ("categories", [0]*5), ("categories", [1, 4, 1, 1]), ("categories", [1, 4, 0, 2, 1]),
            ("categories", [1, 4, 1, 1, True]), ("edits", 3),
        ):
            item = deepcopy(self.item)
            item["whole"][key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                self.verify(item)
        item = deepcopy(self.item)
        item["product"]["edits"] = 1
        item["product"]["categories"][0] = 0
        with self.assertRaises(ValueError):
            self.verify(item)
        item["same_as_product"] = False
        self.verify(item)
        stats = C.summary([item])
        self.assertEqual(stats["routes"]["product"], dict(edits=1, compact=0, exact=0))
        self.assertEqual(stats["matched"], 0)

    def test_raster_signature_covers_both_labels_and_images(self):
        hashes = {"lines/cases.json": "5"*64, "corpus/other.png": "0"*64}
        hashes.update({f"lines/{i}.png": f"{i:064x}" for i in range(60)})
        prior = C.RASTERS["dev"]
        try:
            C.RASTERS["dev"] = C.Q.digest({k: v for k, v in hashes.items() if k.startswith("lines/")})
            C.check_supplement(hashes, "dev")
            with self.assertRaises(ValueError):
                C.check_supplement(hashes, "check")
            for path in ("lines/cases.json", "lines/53.png", "lines/extra.png"):
                with self.subTest(path=path), self.assertRaises(ValueError):
                    C.check_supplement({**hashes, path: "f"*64}, "dev")
        finally:
            C.RASTERS["dev"] = prior

    def test_comparison_retains_individual_regressions(self):
        base = dict(split="dev", inputs=self.digest, cases=[self.item])
        trial = deepcopy(base)
        trial["cases"][0]["product"]["edits"] = 1
        self.assertEqual(C.compare(base, trial)["regressed"], 1)
        self.assertEqual(C.compare(trial, base)["improved"], 1)
        self.assertEqual(C.compare(base, trial)["non_space_regressed"], 0)
        other = deepcopy(trial)
        other["cases"][0]["product"]["compact_edits"] = 1
        self.assertEqual(C.compare(trial, other)["regressed"], 0)
        self.assertEqual(C.compare(trial, other)["non_space_regressed"], 1)
        for change in ({"inputs": "different"}, {"split": "check"}, {"cases": []},
                       {"cases": [{**self.item, "sha256": "wrong"}]}):
            with self.assertRaises(ValueError):
                C.compare(base, {**trial, **change})


if __name__ == "__main__":
    unittest.main()
