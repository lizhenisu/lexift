"""Reject out-of-order, cross-profile or weakly typed command-history receipts."""
from copy import deepcopy
from itertools import product
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import results

TAG = "en-120-commands"


def sample(retired=True, lock=True, rapid=True, version=3):
    config = dict(suite_version=version, commands_only=True, cases=["commands"], rapid_commands=rapid,
                  writer_lock=lock, retired_preview=retired, geometry_only=False, controlled_editor=False,
                  feedback_only=False, reopen_only=False, corruption_only=False, image_capacity_only=False,
                  long_text_only=False, image_cycles=0, measure_suspend=False, storage_guards=False)
    rows = []

    def add(label, **fields):
        rows.append(dict(test=TAG+"/"+label, **fields))

    def stored(phase, count, diagnostics=1):
        point = dict(files=3, scanned=True, sqlite=True)
        if version >= 3:
            point["diagnostics"] = diagnostics
        point["commits" if phase == "crash" else "records"] = count
        add("data-"+phase, **point)

    stored("guide", 1, 0)
    stored("guide", 1)
    add("failed-command", settings_preserved=True, history_preserved=True)
    if retired:
        stored("guide", 1)
        add("retired", computed=True, after_reopen=True, recorded=False, replay=False)
    if lock:
        add("locked-theme", publications=1)
        add("busy", record_ms=0, clear_ms=2999, held_ms=5500)
        stored("guide", 1)
    if rapid:
        add("double-activation", interval_ms=36, system_limit_ms=500)
    add("data-live", records=2, sqlite=True)
    add("committed-theme", publications=1)
    for phase, count in (("crash", 1), ("restart", 2), ("settings", 3), ("settings", 3), ("empty", 0), ("quit", 1)):
        stored(phase, count)
    add("completed", isolated=True, wal_recovery=True, ordered=True, cancelled=True, cleared=True)
    return config, rows


class CommandTests(unittest.TestCase):
    def test_full_and_partial_modes_have_separate_transcripts(self):
        for options in product((True, False), (True, False), (True, False), (2, 3, 4)):
            config, rows = sample(*options)
            results.check_commands(rows, TAG, config)
            for option in ("retired_preview", "writer_lock", "rapid_commands"):
                with self.subTest(options=options, option=option), self.assertRaises(ValueError):
                    results.check_commands(rows, TAG, dict(config, **{option: not config[option]}))

    def test_notices_and_retirement_match_both_the_row_and_keyboard_hints(self):
        matrix = [("en", 120, "commands")]
        row = {"width": 710, "height": 220, "focused": True,
               "panel-search": [72, 34, 575, 29], "app.toggle-theme": [21, 91, 668, 60]}
        notice = row | {"height": 280, "app-feedback": [56, 184, 593, 25],
                        "app-feedback-close": [659, 182, 30, 30]}
        checks = []
        for kind in ("refused", "busy-record"):
            name = TAG + "/" + kind
            checks.extend([dict(test=name, before=row, during=notice), dict(test=name, after=row)])
        results.check_alerts(checks, matrix, True)
        results.check_alerts(checks[:2], matrix, False)
        for bad in (checks[::-1], checks[2:], checks + checks, checks[:-1]):
            with self.assertRaises(ValueError):
                results.check_alerts(bad, matrix, True)
        for phase, key, value in (
            ("before", "focused", 1), ("during", "app-feedback", [56, 110, 593, 25]),
            ("during", "app-feedback-close", [659, 98, 30, 30]),
            ("during", "app-feedback-close", [659, 210, 30, 30]),
            ("during", "app-feedback-close", [600, 182, 30, 30]),
            ("during", "app.toggle-theme", [21, 92, 668, 60]),
            ("after", "height", 280), ("after", "focused", False),
            ("after", "panel-search", [72., 34, 575, 29]),
        ):
            bad = deepcopy(checks)
            item = bad[int(phase == "after")]
            item[phase] = item[phase] | {key: value}
            with self.subTest(phase=phase, key=key, value=value), self.assertRaises(ValueError):
                results.check_alerts(bad, matrix, True)

    def test_clock_order_cannot_substitute_for_normal_command_cases(self):
        options, ordinary = sample(False, False, False)
        skewed = dict(options, skewed_clock=True)
        rows = [dict(test=TAG+"/order-"+name, ordered=True, rows=n, sqlite=True, scanned=True)
                for n, name in enumerate(("initial", "live", "restart"), 2)]
        results.check_commands(rows, TAG, skewed)
        for settings, invalid in ((options, rows), (skewed, ordinary), (skewed, rows[1:]),
                                  (dict(skewed, writer_lock=True), rows),
                                  (skewed, [rows[0], dict(rows[1], ordered=False), rows[2]])):
            with self.assertRaises(ValueError):
                results.check_commands(invalid, TAG, settings)

    def test_injection_omission_and_reordering(self):
        config, rows = sample()
        for i in range(len(rows)):
            for invalid in (rows[:i]+rows[i+1:], rows[:i]+rows[i:i+1]+rows[i:],
                            rows[:i]+[dict(test=TAG+"/error")]+rows[i:]):
                with self.subTest(at=i), self.assertRaises(ValueError):
                    results.check_commands(invalid, TAG, config)
            if i and rows[i-1] != rows[i]:
                moved = list(rows)
                moved[i-1], moved[i] = moved[i], moved[i-1]
                with self.subTest(swap=i), self.assertRaises(ValueError):
                    results.check_commands(moved, TAG, config)
        delayed = list(rows)
        delayed.insert(-1, delayed.pop(4))
        with self.assertRaises(ValueError):
            results.check_commands(delayed, TAG, config)

    def test_exact_types_and_fault_boundaries(self):
        options, rows = sample()
        for i, change in [
            (0, dict(records=True)), (0, dict(diagnostics=1)), (1, dict(diagnostics=False)),
            (2, dict(history_preserved=1)), (3, dict(source_sample="synthetic")), (4, dict(recorded=True)),
            (5, dict(publications=1.0)), (6, dict(record_ms=False)), (6, dict(clear_ms=3000)),
            (6, dict(held_ms=5499)), (6, dict(held_ms=5500.0)), (8, dict(interval_ms=True)),
            (8, dict(interval_ms=500)), (9, dict(records=1)), (10, dict(publications=2)),
            (11, dict(commits=True)), (11, dict(commits=2)), (11, dict(files=2)), (13, dict(files=1.1)),
            (14, dict(records=0)), (15, dict(records=False)), (16, dict(records=0)),
        ]:
            altered = deepcopy(rows)
            altered[i].update(change)
            with self.subTest(i=i, change=change), self.assertRaises(ValueError):
                results.check_commands(altered, TAG, options)
        with self.assertRaises(ValueError):
            results.unique([("was_stored", True), ("was_stored", False)])

    def test_reused_profile_and_unplanned_case(self):
        options, rows = sample()
        matrix = [("en", 120, "commands"), ("zh", 96, "commands")]
        profiles = [dict(name=name, id=name+"-"+"5"*32) for name in ("hen120", "hzh96")]
        second = [dict(row, test=row["test"].replace(TAG, "zh-96-commands")) for row in rows]
        both = rows+second
        results.command_profiles(options, both, matrix, profiles)
        for scope, cases, identities in [
            (options, second+rows, profiles), (options, both, profiles[:1]), (options, both, profiles[::-1]),
            (options, both+rows, profiles), (options, both+[dict(test="unplanned")], profiles),
            (dict(options, geometry_only=True), both, profiles), (dict(options, rapid_commands=1), both, profiles),
            (options, both, profiles[:1]*2),
        ]:
            with self.assertRaises(ValueError):
                results.command_profiles(scope, cases, matrix, identities)


if __name__ == "__main__":
    unittest.main()
