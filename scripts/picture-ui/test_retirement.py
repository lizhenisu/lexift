"""Offline controls for live-pin cleanup evidence, independent of the desktop."""
import copy
import importlib.util
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location("retirement", Path(__file__).with_name("retirement.py"))
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)


def exited(owner=False, second=False):
    names = ["first"] if owner else ["first", "app"] + ["second"] * int(second)
    return [dict(point="released", app_running=owner, elapsed_ms=160*i, child=False, tray_ok=True,
                 stable=i+1, icon_status=0 if owner else -1, processes={name:dict.fromkeys(check.ZERO, 0) | dict.fromkeys(check.GPU)
                                                                      for name in names})
            for i in range(2)]


def receipt(phase):
    return dict(point="job-proof", evidence=dict(closed=phase in ("closed", "both"),
                                                exit=phase in ("exit", "both"), unverified=False))


def fixture(case, lang):
    app = dict.fromkeys(["handles", "windows", "visible", "threads", "gdi", "user", "working", "private",
                        "memory_instances", "engines", "committed", "dedicated", "shared"], 64)

    def live(point, empty=False):
        return dict(point=point, source=app.copy(), observer=app.copy(),
                    app=app | {"visible": 0 if empty else 6}, worker=None if empty else app.copy())

    drain, copying = case == "mixedDrain", case != "mixedTrayPreview"
    total = 26 if copying else 27
    stop = dict(point="worker-stop", exited=True, code=0, elapsed_ms=125)
    rows = [receipt("start"), live("live"), live("group"),
            dict(point="pending", editing=True, through=True, hidden=True, text=True, live=True,
                 copy=copying, preview=not copying, tracked=total, alive=total-4)]
    if drain:
        rows.extend([stop.copy(), *exited(True), live("empty", True), live("empty-5s", True),
                     live("empty-62s", True), dict(point="drained", visible_group_retired=21,
                     hidden_group_retired=5, manager_retired=True, cancelled=True, late_outputs=0,
                     owner_alive=True, settled=True), live("replacement"), receipt("closed"),
                     dict(point="fresh", new_process=True, new_owner=True, width=412, height=330,
                          updated=True, prior_publications=0)])
    else:
        rows.extend([dict(point="tray", rows=17, manage=True, toggle=True, recover=True,
                          restore=False, keyboard=lang == "en", annotate_hint=False, custom_hint=True),
                     dict(point="selection", checks=dict(command=4, keyboard=lang == "en"))])
    rows.append(stop)
    if not drain:
        rows.append(dict(point="bindings", annotate_free=False, custom_free=True))
    rows.extend([*exited(False, drain), receipt("both" if drain else "exit"),
                 dict(point="complete", app_exit=0, workers=2 if drain else 1, upper_ms=511,
                      tracked_windows=total+1+5*int(drain), shell_retired=True, app_keys_free=2,
                      selection_key_free=True, source_retained=True, cancelled=copying, artifacts=0,
                      owner_gpu_observed=True, worker_gpu_observed=True)])
    return rows


class Tests(unittest.TestCase):
    def test_all_paths_and_missing_receipts(self):
        for case in check.CASES:
            for lang in ("zh", "en"):
                original = fixture(case, lang)
                self.assertEqual(check.scenario(original, case, lang)["exit_ms"], 511)
                for i in range(len(original)):
                    with self.assertRaises((ValueError, IndexError, KeyError)):
                        check.scenario(original[:i]+original[i+1:], case, lang)

    def test_forced_job_close_even_if_exit_code_was_zero(self):
        for case in check.CASES:
            for bad in ("closed", "unverified", "exit"):
                evidence = fixture(case, "en")
                evidence[-2]["evidence"][bad] ^= True
                with self.assertRaises(ValueError):
                    check.scenario(evidence, case, "en")

    def test_both_release_samples_and_all_processes_are_checked(self):
        rows = exited(False, True)
        for i in range(2):
            for actor in ("first", "second", "app"):
                for key in check.ZERO + check.GPU:
                    changed = copy.deepcopy(rows)
                    changed[i]["processes"][actor][key] = 1
                    with self.assertRaises(ValueError):
                        check.clean_releases(changed, False, True)
        with self.assertRaises(ValueError):
            check.clean_releases(rows[::-1], False, True)

    def test_gpu_counters_are_nullable_only_without_an_instance(self):
        empty = dict.fromkeys(check.GPU) | dict(memory_instances=0)
        busy = dict.fromkeys(check.GPU, 64.0) | dict(memory_instances=1)
        for good in (empty, busy):
            check.memory(good)
        for bad in (empty | dict(committed=2048), empty | dict(memory_instances=1),
                    busy | dict(dedicated=-1), busy | dict(shared=float("nan")),
                    busy | dict(committed=True), busy | dict(committed=3.125)):
            with self.assertRaises(ValueError):
                check.memory(bad)

    def test_synthetic_handle_is_not_a_counter_sample(self):
        rows = fixture("mixedTrayEdit", "zh")
        for row in rows[1:3]:
            row["worker"]["memory_instances"] = 0
        with self.assertRaises(ValueError):
            check.scenario(rows, "mixedTrayEdit", "zh")

    def test_shortcuts_must_recover_to_their_own_state(self):
        for key in ("annotate_free", "custom_free"):
            rows = fixture("mixedTrayPreview", "en")
            status = next(row for row in rows if row["point"] == "bindings")
            status[key] = not status[key]
            with self.assertRaises(ValueError):
                check.scenario(rows, "mixedTrayPreview", "en")

    def test_no_other_evidence_or_path(self):
        with self.assertRaises(ValueError):
            check.read("../", "session.json")
        with self.assertRaises(ValueError):
            check.read("20261224T040202.1234567Z", "../session.json")


if __name__ == "__main__":
    unittest.main()
