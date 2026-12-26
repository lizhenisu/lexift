"""Synthetic checks for the offline guest receipt reader. No privileged operations."""
from copy import deepcopy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from preflight import M7, TRIAL_RECEIPT, TRIAL_RECORD, sha
from recheck import (about_observation, cycle, history_case, inspector, installation_case, login_actions, login_cycles,
                     notepad_observations, records, scene_case, session, startup_observations, system_tests, wizard)
from retained import initial_defaults


def rows(states, *items):
    return list(zip(states.split(), items, strict=True))


def receipts():
    main = [("substep", dict(name=name, result=0)) for name in ("Initial", "Run", "Rollback", "Inspect")]
    main += [("cycle", dict(test=True, rollback=True)), ("done", {})]
    restore = rows("verified-snapshot restore-returned new-differencing-disk done",
                   dict(base=True, iso=False), {}, dict(fresh=True), {})
    audit = rows("restored done", dict(id="snapshot", powered_off=True, offline=True, fresh=True, empty_dvd=True), {})
    guest = rows("restored offline ready runtime launch", audit[0][1],
                 dict(iso="FIXED", case="E", adapters=0, disks=1, name_verified=True),
                 dict(ordinary=True, logged_in=True, network=False, build=26200),
                 dict(verified=True, optical=True), dict(case="E"))
    events = rows("bound sharing-prefs empty payloads controls passed",
                  dict(scenario="E", standard=True, session=1), dict(unset=2, off=0),
                  dict(no_profiles=True, no_apps=True, sharing=False, online=False),
                  dict(proof="PROOF", legacy="one", current="two", previous="three"),
                  dict(passed=True), dict(case="E", source="two"))
    guest += [("console", dict(ms=i, state=key, detail=data)) for i, (key, data) in enumerate(events)]
    guest += rows("return app-closed done", dict(code=0, codes=[]), dict(workers=0, apps=0), {})
    return main, restore, guest, deepcopy(restore), deepcopy(audit)


class ReplayControls(unittest.TestCase):
    def test_about_matches_installed_binary_registry_and_release(self):
        version = "0.1.0-rc.1"
        installed = dict(app=dict(version=version), setup=dict(version=version), binary_sha256="f"*64)
        checks = dict(version_digest=sha(version.encode()).upper(), binary="F"*64, workspace=True,
                      registered=True, file_version=True, links=3)
        pair = [dict(action="next-appearance"), dict(action="installed-about", checks=checks)]
        about_observation(pair, "A", installed, True)
        about_observation(pair[:1], "A", installed, False)
        for broken in (pair[:1], pair[::-1], pair*2):
            self.assertRaises(ValueError, about_observation, broken, "A", installed, True)
        for delta in [dict(version_digest="0"*64), dict(binary="1"*64), dict(registered=False),
                      dict(file_version=1), dict(workspace=False), dict(links=2)]:
            changed = deepcopy(pair)
            changed[1]["checks"].update(delta)
            self.assertRaises(ValueError, about_observation, changed, "A", installed, False)
        installed["setup"]["version"] = "0.1.0-alpha.1"
        self.assertRaises(ValueError, about_observation, pair, "A", installed, True)

    def test_installation_must_bind_the_first_installer_and_executable(self):
        key, = [k for k in M7 if k[0] == "current"]
        trial = dict(role="current", app=dict(version=key[1]), setup_sha256=key[2].lower(),
                     binary_sha256=key[3].lower(), deploy_sha256=M7[key].lower(), archived_m7=True,
                     record_digest_checked=True, deployment_files_match=True,
                     record_sha256=TRIAL_RECORD, receipt_sha256=TRIAL_RECEIPT)
        current = dict(role="current", app=dict(version="0.1.0-rc.1"), setup_sha256="1"*64,
                       binary_sha256="2"*64, archived_m7=False, manifest_digest_checked=True,
                       deployment_files_match=True, record_digest_checked=True, record_sha256="3"*64)
        normal = dict(clean=True, upgraded=True, verified_retention=True)
        packages = dict(upgrade_fixture=trial, next=current)
        receipt = dict(**normal, from_m7=True, previous=key[2].lower(), previous_app=key[3].lower())
        installation_case([], receipt, packages, True)
        self.assertRaises(ValueError, installation_case, [], receipt, packages, False)
        self.assertRaises(ValueError, installation_case, [], normal, packages, False)
        for delta in [dict(previous="1"*64), dict(previous_app="0"*64), dict(from_m7=1), dict(upgraded=False)]:
            self.assertRaises(ValueError, installation_case, [], {**receipt, **delta}, packages, True)
        packages["upgrade_fixture"] = dict(**trial)
        packages["upgrade_fixture"].update(role="previous", app=dict(version="0.1.0-alpha.0"),
                                            setup_sha256="d"*64, binary_sha256="b"*64)
        installation_case([], normal, packages, False)
        self.assertRaises(ValueError, installation_case, [], receipt, packages, True)
        self.assertRaises(ValueError, installation_case, [], receipt, packages, False)

    def test_scene_requires_a_changed_source_and_exact_images(self):
        packages = {"next": dict(binary_sha256="f"*64, setup_sha256="a"*64,
                                 archived_m7=False, manifest_digest_checked=True)}
        receipt = dict(case="Q", source="a"*64, binary="F"*64, launches=1, formats=2,
                       pixels=86016, portable=True)
        events = [
            ("paired", dict(action="composite", dpi=96, windows=4, covered=1, alpha=128, pixels=86016, empty=True)),
            ("paired", dict(action="freeze", width=384, height=224, hidden_after=3, empty=True)),
            ("paired", dict(action="formats", png=True, dibv5=True, equal=86016, opaque=True,
                            changed_desktop=True, returned=True, released=True)),
            ("paired", dict(action="image-preview", lazy=True, dimensions=True, focus=True, unchanged=True)),
            ("paired", dict(action="retired", keys=2, unchanged=True, exited=True))
        ]
        scene_case(events, receipt, packages)
        for n in range(len(events)):
            self.assertRaises(ValueError, scene_case, events[:n]+events[n+1:], receipt, packages)
        for n, key, bad in [(0, "empty", 1), (1, "hidden_after", 2), (2, "equal", 86015),
                            (2, "dibv5", False), (2, "changed_desktop", False), (2, "raw", "unexpected"),
                            (3, "lazy", False), (4, "unchanged", False)]:
            changed = events.copy()
            changed[n] = ("paired", {**events[n][1], key: bad})
            self.assertRaises(ValueError, scene_case, changed, receipt, packages)
        for delta in [dict(binary="0"*64), dict(source="0"*64), dict(formats=1), dict(raw=False)]:
            self.assertRaises(ValueError, scene_case, events, {**receipt, **delta}, packages)

    def test_history_requires_consent_exclusions_retirement_and_real_input(self):
        packages = {"next": dict(binary_sha256="f"*64, setup_sha256="a"*64, archived_m7=False,
                                 manifest_digest_checked=True)}
        receipt = dict(case="K", source="a"*64, binary="F"*64, launches=2, exclusions=3,
                       protected=True, portable=True)
        events = []

        def emit(name, **values):
            events.append(("paired", dict(action=name, **values)))

        emit("before-consent", passive=True, listeners=0, rows=0, published=2, persisted=False)
        emit("enabled", listeners=1, rows=1, protected=True, exact=True, single_row=True)
        for index in [2, 3, 4]:
            emit("excluded", rows=1, flag=index, unchanged=True)
        emit("changed", rows=2, ordered=True, exact=True)
        emit("paused", listeners=0, rows=2, unchanged=True, exited=True)
        emit("reopened", listeners=0, rows=2, unchanged=True, protected=True)
        for target in (0, 1):
            emit("refusal", role=target, feedback=True, sequence=True, keys=0, empty=True)
        emit("pasted", multiline=True, exact=True, focus=True, keys=1, closed=True)
        emit("retired", exited=True, unchanged=True, rows=2)
        history_case(events, receipt, packages)
        self.assertRaises(ValueError, history_case, events, {**receipt, "binary": "a"*64}, packages)
        self.assertRaises(ValueError, history_case, events[::-1], receipt, packages)
        for n in range(len(events)):
            self.assertRaises(ValueError, history_case, events[:n]+events[n+1:], receipt, packages)
        for i, field, invalid in ((0, "listeners", 1), (1, "protected", False), (2, "flag", 3),
                                  (4, "rows", 2), (5, "exact", 1), (6, "listeners", 1), (7, "rows", 1),
                                  (8, "keys", 1), (9, "role", 0), (9, "sequence", False), (10, "multiline", False),
                                  (10, "keys", 2), (11, "body", "extra")):
            changed = deepcopy(events)
            changed[i][1][field] = invalid
            self.assertRaises(ValueError, history_case, changed, receipt, packages)

    def test_notepad_source_must_be_identified_and_cleared_in_the_same_session(self):
        def sample(active):
            return dict(focused=True, sequence=True, formats=True, returned=True, geometry=active,
                        exact=active, preview=active, elapsed_ms=710 if active else 1450)

        def audit(items, case="A", required=True, panels=(0, 4, 8), exits=(6, 13)):
            notepad_observations([dict(action="other")] * 9 + items, case, panels, exits, required)

        values = [
            dict(action="notepad-target", checks=dict(known_file=True, editor=True, packaged=True, classic=False)),
            dict(action="notepad-preview", checks=sample(True)), dict(action="notepad-empty", checks=sample(False)),
            dict(action="notepad-retired", checks=dict(window_closed=True, file_unchanged=True, next_alive=True)),
        ]
        audit(values)
        audit([], required=False)
        for wrong in [[], values[1:], values[:-1], values + values[:1], list(reversed(values))]:
            with self.assertRaises(ValueError):
                audit(wrong)
        for kwargs in (dict(case="B"), dict(exits=(6, 12)), dict(panels=(0, 4, 9))):
            with self.assertRaises(ValueError):
                audit(values, **kwargs)
        for row, field, wrong in [(0, "classic", True), (0, "packaged", 1), (1, "sequence", False),
                                  (1, "geometry", False), (1, "exact", False), (1, "returned", False),
                                  (2, "formats", 1), (2, "preview", True), (2, "elapsed_ms", 1199),
                                  (3, "file_unchanged", False), (3, "body", "extra")]:
            changed = deepcopy(values)
            changed[row]["checks"][field] = wrong
            with self.subTest(field=field), self.assertRaises(ValueError):
                audit(changed, required=False)

    def check(self, bundle):
        events = cycle(bundle, "snapshot", "fixed", "E")
        packages = dict(legacy=dict(setup_sha256="one"), next=dict(setup_sha256="two"),
                        upgrade_fixture=dict(setup_sha256="three"))
        return session(events, "E", packages, "proof")

    def test_fresh_and_returning_user(self):
        first = dict(foreground=True, passive=True, aligned=True, duration_ms=5000, empty_history=True,
                     defaults=True, old_unchanged=True, no_database=True, empty_database=False)
        later = dict(foreground=True, silent=True, duplicates=3, normal=2, single=True,
                     duration_ms=6113, samples=126)
        rows = [dict(action="first-desktop", checks=first), dict(action="next-start"), dict(action="next-quit"),
                dict(action="return-desktop", checks=later), dict(action="next-start"), dict(action="next-quit")]

        def inspect(events, case="A", required=True):
            startup_observations(events, case, [1, 4], [2, 5], required)

        inspect(rows)
        empty = deepcopy(rows)
        empty[0]["checks"].update(no_database=False, empty_database=True)
        inspect(empty)
        del empty[0]["checks"]["empty_database"]
        self.assertRaises(ValueError, inspect, empty)
        inspect([], required=False)  # Archived receipt without the additional check.
        self.assertRaises(ValueError, inspect, [])
        self.assertRaises(ValueError, inspect, rows, "H")
        self.assertRaises(ValueError, inspect, rows[3:]+rows[:3])
        self.assertRaises(ValueError, inspect, rows+rows[:1])
        for index, key, value in ((0, "duration_ms", 4299), (0, "duration_ms", 7001),
                                  (0, "aligned", False), (0, "passive", False), (0, "defaults", 1),
                                  (0, "empty_database", True), (0, "no_database", False),
                                  (0, "empty_database", 0), (0, "old_unchanged", False),
                                  (3, "samples", 59), (3, "silent", False), (3, "duration_ms", 5999),
                                  (3, "foreground", False), (3, "duplicates", 2), (3, "normal", 3)):
            invalid = deepcopy(rows)
            invalid[index]["checks"][key] = value
            self.assertRaises(ValueError, inspect, invalid, "A", False)

    def test_first_profile_does_not_inherit_old_options(self):
        defaults = dict(version=1, theme="system", accent="lavender", language="en", hotkey="Alt+Space",
                        first_tip_shown=True, show_recent=True, recent_limit=5)
        initial_defaults(defaults)
        for key, value in (("theme", "light"), ("language", "en-US"), ("first_tip_shown", 1),
                           ("selection_toolbar", True), ("annotation_hotkey", "Ctrl+F9"),
                           ("show_recent", False), ("version", True)):
            self.assertRaises(ValueError, initial_defaults, dict(defaults, **{key: value}))

    def test_identity_and_order(self):
        bundle = receipts()
        self.assertEqual(self.check(bundle), ([], dict(case="E", source="two")))
        for index, items in enumerate(bundle):
            for pos in range(len(items)):
                with self.subTest(bundle=index, item=pos), self.assertRaises(ValueError):
                    broken = deepcopy(bundle)
                    broken[index].pop(pos)
                    self.check(broken)
        broken = receipts()
        broken[2].insert(0, broken[2].pop(5))
        with self.assertRaises(ValueError):
            self.check(broken)

    def test_reject_replaced_receipts(self):
        for part, pos, field, bad in (
            (0, 1, "result", False), (0, 4, "rollback", False), (1, 0, "base", False),
            (2, 1, "iso", "OTHER"), (2, 1, "adapters", 1), (2, 2, "ordinary", False),
            (2, 3, "verified", 1), (2, 4, "case", "B"), (2, 8, "ms", 0),
            (2, -3, "code", 1), (2, -2, "apps", 1), (3, 2, "fresh", False),
            (4, 0, "id", "different"), (4, 0, "powered_off", False), (4, 0, "empty_dvd", False),
        ):
            with self.subTest(part=part, pos=pos, field=field), self.assertRaises(ValueError):
                bundle = receipts()
                bundle[part][pos][1][field] = bad
                self.check(bundle)

    def test_reject_unverified_console(self):
        for pos, field, bad in (
            (5, "session", 0), (5, "standard", False), (6, "off", -1),
            (7, "online", True), (7, "sharing", True), (7, "no_profiles", False),
            (8, "proof", "UNTRUSTED"), (8, "previous", "other"), (9, "passed", False),
            (10, "source", "changed"), (10, "case", "A"),
        ):
            with self.subTest(pos=pos, field=field), self.assertRaises(ValueError):
                bundle = receipts()
                bundle[2][pos][1]["detail"][field] = bad
                self.check(bundle)

    def test_removal_must_match_earlier_default(self):
        proof = "b" * 64
        kept = dict(case="F", interactive=True, clear=False)
        events = [("exit-code", dict(stage="install-next", exit=0, expected=0))]
        history = dict(preferences=True, integrity=True, success=True)
        pairs = [
            ("next-start", dict(tray=True, panel=True, instance=True)),
            ("tray-app.settings", dict(notification=True, owned_menu=True)),
            ("next-appearance", dict(startup=True, teal=True, dark=True)),
            ("record-target", {}), ("record-listening", dict(mouse=True, hit=True)),
            ("annotation-rebound", dict(prior_collision=False, recovered=True)),
            ("tray-app.quit", dict(notification=True, owned_menu=True)), ("next-quit", dict(exit=True, tray=True)), ("retained-history", history),
            ("verified-uninstaller", dict(digest=True, launcher=True, child=True, interactive=True)),
            ("removal-default", dict(clear=False, presets=6, samples=8, owned=True)),
        ]

        def wizard_steps(purge):
            final = [("explicit-removal", dict(checked=True, verified=True, baseline=proof))] if purge else []
            final.append(("deployment-result", dict(observed=True, exit=0)))
            final.append(("uninstall-layout", dict(clear=True, pixels=24)))
            final.append(("removal-finished", dict(closed=True, exit=0, clear=purge)))
            if not purge:
                final.append(("retained-history", history))
            final.append(("removal-verified", dict(clear=purge, uninstalled=True, samples=8, presets=6)))
            return events + [("paired", dict(action=a, checks=d)) for a, d in pairs + final] + [("checkpoint", {})] * 3

        wizard(wizard_steps(False), kept, "F", None)
        sample = wizard_steps(False)
        pos = next(i for i, (_, row) in enumerate(sample) if row.get("action") == "uninstall-layout")
        sample.insert(pos, ("paired", dict(action="brief-reader", checks=dict(delay=93, released=True))))
        wizard(sample, kept, "F", None, True)
        with self.assertRaises(ValueError):
            wizard(sample, kept, "F", None)
        sample[pos][1]["checks"]["delay"] = -1
        with self.assertRaises(ValueError):
            wizard(sample, kept, "F", None, True)
        removed = dict(case="D", interactive=True, clear=True)
        wizard(wizard_steps(True), removed, "D", proof)
        for records, receipt, case, default in (
            (wizard_steps(False), removed, "D", proof), (wizard_steps(True), kept, "F", None),
            (wizard_steps(True), removed, "D", "c" * 64), (wizard_steps(True), removed, "D", None),
        ):
            with self.assertRaises(ValueError):
                wizard(records, receipt, case, default)
        for name, key, value in (("removal-default", "clear", True), ("removal-default", "samples", 7),
                                 ("verified-uninstaller", "digest", False), ("explicit-removal", "checked", False),
                                 ("deployment-result", "exit", 14), ("uninstall-layout", "pixels", 9), ("removal-finished", "exit", 10), ("removal-verified", "uninstalled", False)):
            steps = deepcopy(wizard_steps(True))
            item = next(event for kind, event in steps if kind == "paired" and event["action"] == name)
            item["checks"][key] = value
            with self.subTest(action=name), self.assertRaises(ValueError):
                wizard(steps, removed, "D", proof)

    def test_wizard_uses_real_pages_and_distinct_inputs(self):
        packages = {"next": dict(setup_sha256="a"*64)}
        result = dict(variants=3, cancelled=True)
        body = []
        for index, (variant, digest) in enumerate((("auto", "a"), ("zh", "b"), ("en", "c"))):
            for page in ("welcome", "components", "directory"):
                fields = dict(variant=variant, lang="en" if variant == "en" else "zh",
                              page=page, width=580, height=474, guarded=True,
                              stamp=f"20260101T12000{index}.0000000Z", masked=page == "directory",
                              sha="d"*64, gap=27 if page == "welcome" else 0)
                body.append(("paired", dict(action="wizard", checks=fields)))
            fields = dict(variant=variant, hash=digest.upper()*64, exit=1, retired=True, no_install=True)
            body.append(("paired", dict(action="cancelled", checks=fields)))
        inspector(body, result, packages, "b"*64, "c"*64)
        for index, field, change in ((1, "page", "welcome"), (2, "masked", False), (3, "exit", 0),
                                     (4, "gap", -4), (7, "hash", "c"*64), (8, "lang", "zh"),
                                     (9, "stamp", "20260101T120000.0000000Z"), (11, "no_install", False)):
            broken = deepcopy(body)
            broken[index][1]["checks"][field] = change
            with self.subTest(page=index, field=field), self.assertRaises(ValueError):
                inspector(broken, result, packages, "b"*64, "c"*64)
        with self.assertRaises(ValueError):
            inspector(body, result, packages, "b"*64, "b"*64)

    @staticmethod
    def login_trace():
        _, _, guest, _, _ = receipts()
        trace = guest[:4]
        for i, phase in enumerate("LMN"):
            if i:
                trace.extend([("signed-out", dict(shutdown=True, next=phase)), guest[2]])
            witness = dict(phase=phase, known_user=True, processes=int(phase == "M"),
                           age=(15, 24, 56)[i], checks=(0, 3, 9)[i])
            trace.extend([("boot-checked", witness), ("launch", dict(case=phase))])
            trace.extend(deepcopy(guest[5:-1]))
        trace.append(("done", {}))
        return trace

    def test_logoff_requires_new_user_logons_with_no_reboot(self):
        trace = self.login_trace()
        with self.assertRaises(ValueError):
            login_cycles(trace, logoff=True)
        with self.assertRaises(ValueError):
            cycle(receipts(), "snapshot", "fixed", "E", logoff=True)
        for kind, event in trace:
            if kind == "signed-out":
                event.update(shutdown=False, logoff=True, verified_ordinary=True, retired=True)
            if kind == "boot-checked":
                resumed = event["phase"] != "L"
                event.update(interactive=True, new_logon=resumed, same_boot=resumed)
        self.assertEqual(list(login_cycles(trace, logoff=True)), list("LMN"))
        with self.assertRaises(ValueError):
            login_cycles(trace)
        for pos, (kind, event) in enumerate(trace):
            if kind not in {"signed-out", "boot-checked"}:
                continue
            for key, value in event.items():
                if type(value) is bool:
                    with self.subTest(index=pos, key=key), self.assertRaises(ValueError):
                        changed = deepcopy(trace)
                        changed[pos][1][key] = not value
                        login_cycles(changed, logoff=True)

    def test_three_separate_boot_observations(self):
        trace = self.login_trace()
        self.assertEqual(list(login_cycles(trace)), list("LMN"))
        for pos, (name, event) in enumerate(trace):
            if name not in {"signed-out", "boot-checked", "app-closed", "console"}:
                continue
            broken = deepcopy(trace)
            broken.pop(pos)
            with self.subTest(step=pos), self.assertRaises(ValueError):
                login_cycles(broken)
        observed = [data for kind, data in trace if kind == "boot-checked"]
        for i, value in ((0, 1), (1, 0), (2, 1)):
            observed[i]["processes"] = value
            with self.assertRaises(ValueError):
                login_cycles(trace)
            observed[i]["processes"] = int(i == 1)
        observed[2]["age"] = 2
        with self.assertRaises(ValueError):
            login_cycles(trace)

    def test_login_receipts_keep_upgrade_identity_and_account_state(self):
        packages = dict(legacy=dict(setup_sha256="one"), next=dict(setup_sha256="two"),
                        upgrade_fixture=dict(setup_sha256="three"))
        _, _, guest, _, _ = receipts()
        events = {}
        identity = "9B" * 32
        for phase in "LMN":
            common = [(data["state"], deepcopy(data["detail"])) for name, data in guest if name == "console"]
            common[0][1]["scenario"] = phase
            if phase != "L":
                common[2] = ("resume", dict(phase=phase, sharing=False, online=False))
            common[-1][1].update(case=phase, login=True)
            events[phase] = common

        def action(phase, name, **flags):
            events[phase].insert(-1, ("paired", dict(action=name, checks=flags)))

        def status(phase, name, code):
            events[phase].insert(-1, ("exit-code", dict(stage=name, exit=code, expected=code)))

        status("L", "previous-installation", 0)
        status("L", "reject-login-path", 12)
        status("L", "upgrade-login-path", 0)
        action("L", "login-before", enabled=True, preferences=True, history=True, sample=True)
        action("L", "login-ready", identity=identity, upgraded=True, retired=True, startup=True, sample=True)
        action("M", "login-installed", identity=identity, sample=True)
        action("M", "automatic-start", command=True, single=True, tray=True, silent=True, keys=True)
        action("M", "next-panel", key="Alt+Space", focus=True, panel=True)
        for step in ("tray-app.settings", "tray-app.quit"):
            action("M", step, notification=True, owned_menu=True)
        action("M", "login-disabled", restored=True, panel=True, tray=True, disabled=True, sample=True)
        status("N", "revalidate-disabled", 0)
        action("N", "login-installed", identity=identity, sample=True)
        action("N", "login-retired", disabled=True, no_app=True, uninstalled=True, retained=True, sample=True)
        login_actions(events, packages, "proof")
        with self.assertRaises(ValueError):
            login_actions(events, packages, "proof", denied=True)
        denial = deepcopy(events)
        flags = dict(blocked=True, retained=True, feedback=True, restored=True)
        denial["M"].insert(9, ("paired", dict(action="denied-feedback", checks=dict(blocked=True, retained=True, feedback=True))))
        denial["M"].insert(10, ("paired", dict(action="startup-denied", checks=flags)))
        login_actions(denial, packages, "proof", denied=True)
        with self.assertRaises(ValueError):
            login_actions(denial, packages, "proof")
        for flag in flags:
            with self.subTest(field=flag), self.assertRaises(ValueError):
                flags[flag] = False
                login_actions(denial, packages, "proof", denied=True)
            flags[flag] = True
        for phase, pos, key, bad in (
            ("L", 6, "exit", 0), ("L", 8, "enabled", False), ("L", 9, "startup", False),
            ("M", 5, "identity", "A" * 64), ("M", 6, "silent", False), ("M", 6, "single", 1),
            ("M", 7, "focus", False), ("M", 9, "owned_menu", False), ("M", 10, "disabled", False),
            ("N", 5, "exit", 14), ("N", 6, "identity", "A" * 64),
            ("N", 7, "retained", False), ("N", 7, "sample", False),
        ):
            with self.subTest(phase=phase, pos=pos, key=key), self.assertRaises(ValueError):
                invalid = deepcopy(events)
                kind, data = invalid[phase][pos]
                fields = data["checks"] if kind == "paired" else data
                self.assertIn(key, fields)
                fields[key] = bad
                login_actions(invalid, packages, "proof")

    def test_only_six_exact_system_probes_with_empty_scratch(self):
        names = ("headers", "removal", "roundtrip", "registration", "rebind", "tray")
        events = [("paired", dict(action=k, ran=1, passed=1, exact=True, temporary=True, empty=True)) for k in names]
        done = dict(case="J", temporary=True, checks=6, source="A"*64, platform="B"*64)
        system_tests(events, done, "a"*64, "b"*64)
        for key, value in (("action", "other"), ("ran", True), ("passed", 2), ("exact", False),
                           ("temporary", False), ("empty", False)):
            with self.subTest(key=key), self.assertRaises(ValueError):
                invalid = deepcopy(events)
                invalid[1][1][key] = value
                system_tests(invalid, done, "a"*64, "b"*64)
        with self.assertRaises(ValueError):
            system_tests(events[:-1], done, "a"*64, "b"*64)
        with self.assertRaises(ValueError):
            system_tests(events, done, "b"*64, "a"*64)

    def test_strict_lines(self):
        valid = b'{"state":"done","seconds":2,"detail":{}}\n'
        self.assertEqual(records(valid), [("done", {})])
        for raw in (b"", valid + valid.replace(b"2", b"1"), valid.replace(b"2", b"false"),
                    valid.replace(b"2", b'1,"seconds":2'), valid * 513):
            with self.assertRaises(ValueError):
                records(raw)


if __name__ == "__main__":
    unittest.main()
