"""Offline controls for the native ledger, without accessing actual profiles."""
from copy import deepcopy
import importlib.util
from pathlib import Path
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("browser_review", Path(__file__).with_name("browser_review.py"))
suite = importlib.util.module_from_spec(spec)
spec.loader.exec_module(suite)
SHA = "AD"*32
VERSION = "123.4.5.6"


def evidence(product, case, lang, dpi):
    denied = case in suite.REJECT
    rows = [dict(test="launch", isolated=True, free_before=True, language=lang, injection="none",
                 background=False), dict(test="layout", dpi=dpi),
            dict(test="browser", product=product, version=VERSION, forced_accessibility=False, isolated=True)]
    if product == "Microsoft Edge" and case == "Pdf":
        rows.append(dict(test="owned-pdf-line", renderer=True, source_dpi=216-dpi, clicks=3))
    for phase in range(2 if case == "Focus" else 1):
        tag = f"native-browser-{case}-{phase}"
        manual = case in ("Empty", "Frames")
        actions = (["context.acquire"] if manual else []) + ["app.settings"]
        if not denied:
            actions.insert(0, "selection-context.preview")
        for i,step in enumerate(["restricted-after-worker"] if denied else
                                ["selection-available", "selected-range", "hidden-again"]):
            state = dict(rows=actions[:], selected=["app.settings" if denied else actions[0]],
                         preview=step=="selected-range", feedback=False)
            rows.append(dict(test=f"{tag}/{step}", locale=lang, dpi=dpi, from_hotkey_ms=1720+i*30,
                             focused=True, verified=state))
        if denied:
            rows.append(dict(test=rows[-1]["test"], snapshots=11, observed_ms=1710,
                             acquisition_invoked=False, preview=False, manual_entry_only=manual))
            if case == "Frames":
                rows.append(dict(test="disjoint-browser-selections", views=2, copied=False))
        rows.append(dict(test=tag, restored=not phase, operator_focus_kept=bool(phase), exact_range=not denied,
                         panel_dpi=dpi, source_dpi=216-dpi, locale=lang, acquisition_invoked=False,
                         dom_copy_or_cut_events=None if case == "Pdf" else 0, anchor="renderer"))
    rows.append(dict(test="database/native-after-quit", dpi=dpi, locale=lang, private=True,
                     successful_ids=["app.quit"] if denied else ["context.preview", "app.quit"]))
    return rows


def matrix():
    docs = {}
    for product in suite.PRODUCTS:
        for case in suite.CASES:
            stamp = f"20261224T043000.{len(docs):07}Z"
            owners, events = [], []
            for i,(lang,dpi) in enumerate(suite.PAIRS):
                label = f"c{lang}{dpi}"
                owners.append(dict(name=label, id=f"{label}-{len(docs)*4+i:032x}"))
                events += evidence(product, case, lang, dpi)
            docs[stamp] = {
                "result.json":[dict(status="passed", profiles=4, released=True)],
                "session.json":[dict(release_sha256=SHA, native_windows=True, browser_case=case,
                    languages=["en", "zh"], dpis=[96, 120], suite="All", selection="Browser",
                    system_clipboard=False, real_ime=False, forced_accessibility=False,
                    synthetic=False, samples=0)],
                "profiles.jsonl":owners, "checks.jsonl":events,
            }
    return docs


class BrowserReview(unittest.TestCase):
    def test_complete_matrix_and_untrusted_evidence(self):
        docs = matrix()
        ids = list(docs)
        with patch.object(suite, "read", lambda s,k:docs[s][k]):
            result = suite.review(SHA, ids)
            self.assertEqual([result[k] for k in ("profiles", "selected", "restricted")], [72,56,24])
            for digest, items in ((SHA,ids[:-1]), (SHA,ids[:-1]+ids[:1]), ("A"*64,ids)):
                with self.assertRaises(ValueError):
                    suite.review(digest, items)
            for leaf, index, mutations in (
                ("profiles.jsonl", 0, [dict(id=docs[ids[-1]]["profiles.jsonl"][0]["id"])]),
                ("session.json", 0, [dict(forced_accessibility=True),dict(system_clipboard=True),
                                     dict(selection="Edit"),dict(native_windows=1),dict(dpis=[96,96])]),
                ("result.json", 0, [dict(status="failed"),dict(released=False)]),
                ("checks.jsonl", 2, [dict(product=suite.PRODUCTS[1]),dict(version="1.2.3.4")]),
            ):
                for mutation in mutations:
                    with patch.dict(docs[ids[0]][leaf][index],mutation), self.assertRaises(ValueError):
                        suite.review(SHA,ids)

    def test_reject_visible_password_action_partial_panels_and_mixed_owners(self):
        for case in suite.CASES:
            product = "Microsoft Edge"
            original = evidence(product,case,"zh",120)

            def reject(items):
                with self.assertRaises(ValueError):
                    suite.check_rows(items,"zh",120,case,product,VERSION)

            for index in range(len(original)):
                reject(original[:index]+original[index+1:])
            for index, value in [(-1, dict(private=False)),(-1, dict(successful_ids=["text.copy-plain"])),
                                 (-2, dict(source_dpi=120)),(-2, dict(restored=case=="Focus")),
                                 (-2, dict(dom_copy_or_cut_events=1)),(-2, dict(acquisition_invoked=True))]:
                altered = deepcopy(original)
                altered[index].update(value)
                reject(altered)
            for index,row in enumerate(original):
                if "verified" in row:
                    altered = deepcopy(original)
                    altered[index]["verified"]["rows"].append("clipboard-text.copy-plain")
                    reject(altered)
                    if case in suite.REJECT:
                        altered = deepcopy(original)
                        altered[index]["verified"]["rows"].append("selection-context.preview")
                        reject(altered)
                    elif row["test"].endswith("/selected-range"):
                        altered = deepcopy(original)
                        altered[index]["verified"]["preview"] = False
                        reject(altered)
                if "snapshots" in row:
                    altered = deepcopy(original)
                    altered[index]["observed_ms"] = 799
                    reject(altered)
            if case in ("Frames", "Pdf"):
                more = deepcopy(original)
                if case == "Frames":
                    more[-3]["views"] = 1
                else:
                    more[3]["clicks"] = 1
                reject(more)

    def test_file_guards_before_any_access(self):
        with self.assertRaises(ValueError):
            suite.read("../", "checks.jsonl")
        with self.assertRaises(ValueError):
            suite.read("20261224T043000.3456789Z","../config.toml")
        with self.assertRaises(ValueError):
            suite.unique([("status","failed"),("status","passed")])


if __name__ == "__main__":
    unittest.main()
