"""Read-only replay of the five controller receipts for one offline installation.

An independently established VM, blank snapshot, disc digest and package proof
are prerequisites. A local log cannot establish the platform's identity.
"""
from __future__ import annotations

import json
from pathlib import Path
import re
import sys
from uuid import UUID

sys.path.insert(0, str(Path(__file__).resolve().parent))
from checkpoint import digest, package_record, templates, verify
from preflight import Options, check_trial_upgrade, read, require, sha, unique_fields


def records(raw: bytes):
    rows = raw.decode("utf-8").splitlines()
    require(1 <= len(rows) <= 512, "wrong receipt length")
    parsed = []
    seconds = 0
    for row in rows:
        item = json.loads(row, object_pairs_hook=unique_fields)
        require(set(item) == {"seconds", "state", "detail"} and type(item["seconds"]) is int
                and seconds <= item["seconds"] <= 1800 and isinstance(item["detail"], dict),
                "invalid controller record")
        seconds = item["seconds"]
        parsed.append((item["state"], item["detail"]))
    return parsed


def project(events, expected):
    require([kind for kind, _ in events] == expected.split(), "missing or out of order event")
    return [value for _, value in events]


def match(actual, **expected):
    require(all(type(actual.get(k)) is type(v) and actual[k] == v for k, v in expected.items()),
            "incorrect evidence value")


def login_cycles(guest, *, logoff=False):
    # Verify the entire sequence. An explicit product launch from the runner
    # or a second cold boot without the enabled-start observation cannot pass.
    fixed = [(name, data) for name, data in guest if name not in {"sized-frame", "guest-frame", "console"}]
    sequence = "restored offline ready runtime boot-checked launch return app-closed "
    sequence += "signed-out ready boot-checked launch return app-closed " * 2 + "done"
    data = project(fixed, sequence)
    for phase, base in zip("LMN", (4, 10, 16), strict=True):
        if phase != "L":
            match(data[base-2], shutdown=not logoff, next=phase)
            if logoff:
                match(data[base-2], logoff=True, verified_ordinary=True, retired=True)
            else:
                require("logoff" not in data[base-2], "conflicting session transition")
            match(data[base-1], network=False, ordinary=True, logged_in=True, build=data[2]["build"])
        match(data[base], phase=phase, known_user=True, processes=int(phase == "M"))
        if logoff:
            match(data[base], interactive=True, same_boot=phase != "L", new_logon=phase != "L")
        else:
            require(not {"same_boot", "new_logon"}.intersection(data[base]), "unexpected interactive witness")
        match(data[base+1], case=phase)
        match(data[base+2], code=0, codes=[])
        match(data[base+3], apps=0, workers=0)
    require(data[10]["checks"] >= 3 and data[16]["checks"] >= 8 and data[16]["age"] >= 50,
            "startup interval not observed")
    result = {}
    current = None
    for name, event in guest:
        if name == "launch":
            current = event["case"]
            result[current] = []
        if name == "console":
            require(current is not None, "sign-in console outside a launch")
            result[current].append(event)
        if name == "app-closed":
            current = None
    verified = {}
    for phase, rows in result.items():
        stamps = [row["ms"] for row in rows]
        require(stamps == sorted(stamps) and 6 <= len(stamps) <= 240
                and all(type(ms) is int and 0 <= ms <= 1_800_000 for ms in stamps), "sign-in console ordering")
        verified[phase] = [(row["state"], row["detail"]) for row in rows]
    return verified


def login_actions(events, packages, proof, *, denied=False):
    fingerprint = None
    expected = {
        "L": ("login-before", "login-ready"),
        "M": ("login-installed", "automatic-start", "next-panel", "tray-app.settings", "tray-app.quit",
              "login-disabled"),
        "N": ("login-installed", "login-retired"),
    }
    if denied:
        expected["M"] = (*expected["M"][:4], "denied-feedback", "startup-denied", *expected["M"][4:])
    exits = {"L": ["previous-installation", "reject-login-path", "upgrade-login-path"], "M": [], "N": ["revalidate-disabled"]}
    for phase in "LMN":
        body, result = session(events[phase], phase, packages, proof)
        match(result, login=True)
        names = exits[phase]
        project(body, " ".join(["exit-code"] * len(names) + ["paired"] * (len(body) - len(names))))
        for stage, (_, event) in zip(names, body[:len(names)], strict=True):
            code = 12 if stage == "reject-login-path" else 0
            match(event, stage=stage, exit=code, expected=code)
        actions = [(item["action"], item["checks"]) for _, item in body[len(names):]
                   if item["action"] not in {"notification", "overflow-closed"}]
        project(actions, " ".join(expected[phase]))
        checks = dict(actions)
        if phase == "L":
            match(checks["login-before"], enabled=True, preferences=True, history=True, sample=True)
            match(checks["login-ready"], upgraded=True, retired=True, startup=True, sample=True)
            fingerprint = checks["login-ready"]["identity"]
            require(digest(fingerprint.lower()), "invalid installed file witness")
        else:
            match(checks["login-installed"], identity=fingerprint, sample=True)
        if phase == "M":
            match(checks["automatic-start"], command=True, single=True, tray=True, silent=True, keys=True)
            match(checks["next-panel"], key="Alt+Space", focus=True, panel=True)
            for step in ("tray-app.settings", "tray-app.quit"):
                match(checks[step], notification=True, owned_menu=True)
            if denied:
                match(checks["denied-feedback"], blocked=True, retained=True, feedback=True)
                match(checks["startup-denied"], blocked=True, retained=True, feedback=True, restored=True)
            match(checks["login-disabled"], restored=True, panel=True, tray=True, disabled=True, sample=True)
        if phase == "N":
            match(checks["login-retired"], disabled=True, no_app=True, uninstalled=True, retained=True, sample=True)


def cycle(bundles, snapshot, disc, scenario, *, logoff=False):
    require(not logoff or scenario == "L", "logoff only applies to the login suite")
    main, start, guest, end, audit = bundles
    results = project(main, "substep substep substep substep cycle done")
    for event, name in zip(results[:4], ("Initial", "Run", "Rollback", "Inspect"), strict=True):
        match(event, name=name, result=0)
    match(results[4], test=True, rollback=True)
    for restore in (start, end):
        pre, _, post, _ = project(restore, "verified-snapshot restore-returned new-differencing-disk done")
        match(pre, base=True, iso=False)
        match(post, fresh=True)
    final, _ = project(audit, "restored done")
    fixed = [(k, v) for k, v in guest if k not in {"sized-frame", "guest-frame", "console"}]
    if scenario == "L":
        sessions = login_cycles(guest, logoff=logoff)
        before, medium, system, runtime = project(fixed[:4], "restored offline ready runtime")
    else:
        before, medium, system, runtime, launch, outcome, stopped, _ = project(
            fixed, "restored offline ready runtime launch return app-closed done")
    for state in (before, final):
        match(state, id=snapshot, offline=True, empty_dvd=True, fresh=True, powered_off=True)
    match(medium, adapters=0, disks=1, name_verified=True, case=scenario, iso=disc.upper())
    match(system, network=False, ordinary=True, logged_in=True)
    require(type(system["build"]) is int and system["build"] >= 22000, "expected Windows 11")
    match(runtime, verified=True, optical=True)
    if scenario == "L":
        return sessions
    match(launch, case=scenario)
    match(outcome, code=0, codes=[])
    match(stopped, apps=0, workers=0)
    stamps = []
    console = []
    opened = False
    for kind, data in guest:
        if kind in {"launch", "app-closed"}:
            opened = kind == "launch"
        if kind == "console":
            require(opened, "console outside guest lifetime")
            require(set(data) == {"ms", "state", "detail"} and type(data["ms"]) is int
                    and 0 <= data["ms"] <= 1_800_000, "invalid console event")
            stamps.append(data["ms"])
            console.append((data["state"], data["detail"]))
    require(stamps == sorted(stamps) and 6 <= len(stamps) <= 240, "unordered console events")
    return console


def session(events, scenario, packages, proof, *, vault=None):
    resume = scenario in {"M", "N"}
    status = "resume" if resume else "empty"
    bound, options, empty, payloads, controls = project(events[:5], f"bound sharing-prefs {status} payloads controls")
    match(bound, scenario=scenario, standard=True)
    require(type(bound["session"]) is int and bound["session"] > 0, "no interactive session")
    require(all(type(options[k]) is int and options[k] >= 0 for k in ("off", "unset"))
            and options["off"] + options["unset"] == 2, "unexpected sharing configuration")
    if resume:
        match(empty, sharing=False, online=False, phase=scenario)
    else:
        match(empty, no_profiles=True, sharing=False, online=False, no_apps=True)
    match(payloads, proof=proof.upper(), legacy=packages["legacy"]["setup_sha256"],
          current=packages["next"]["setup_sha256"], previous=packages["upgrade_fixture"]["setup_sha256"])
    match(controls, passed=True)
    done, = project(events[-1:], "passed")
    if scenario == "J":
        require(digest(vault), "missing vault input")
        match(done, case=scenario, source=vault.upper())
    else:
        match(done, case=scenario, source=packages["next"]["setup_sha256"])
    return events[5:-1], done


def installation_case(body, result, packages, from_m7):
    require(not body, "unexpected installation records")
    match(result, clean=True, upgraded=True, verified_retention=True)
    prior = packages["upgrade_fixture"]
    if from_m7:
        check_trial_upgrade(prior, packages["next"])
        match(result, previous=prior["setup_sha256"], previous_app=prior["binary_sha256"], from_m7=True)
    else:
        require(prior["role"] == "previous" and "from_m7" not in result, "wrong upgrade source")


def history_case(body, result, packages):
    binary = packages["next"]["binary_sha256"]
    require(digest(binary) and not packages["next"]["archived_m7"] and
            packages["next"]["manifest_digest_checked"] is True, "unverified history image")
    match(result, case="K", source=packages["next"]["setup_sha256"], binary=binary.upper(),
          launches=2, exclusions=3, protected=True, portable=True)
    expected = [
        dict(action="before-consent", listeners=0, rows=0, published=2, persisted=False, passive=True),
        dict(action="enabled", listeners=1, rows=1, protected=True, exact=True, single_row=True),
        *(dict(action="excluded", flag=index, rows=1, unchanged=True) for index in (2, 3, 4)),
        dict(action="changed", rows=2, ordered=True, exact=True),
        dict(action="paused", listeners=0, rows=2, unchanged=True, exited=True),
        dict(action="reopened", listeners=0, rows=2, unchanged=True, protected=True),
        *(dict(action="refusal", role=target, empty=True, sequence=True, keys=0, feedback=True)
          for target in (0, 1)),
        dict(action="pasted", multiline=True, exact=True, focus=True, keys=1, closed=True),
        dict(action="retired", rows=2, unchanged=True, exited=True)
    ]
    events = project(body, " ".join(["paired"] * len(expected)))
    for data, proof in zip(events, expected, strict=True):
        require(set(data) == set(proof), "unexpected history disclosure")
        match(data, **proof)


def scene_case(body, result, packages):
    current = packages["next"]
    binary = current["binary_sha256"]
    require(digest(binary) and current["archived_m7"] is False and
            current["manifest_digest_checked"] is True, "unverified scene image")
    final = dict(case="Q", source=current["setup_sha256"], binary=binary.upper(),
                 launches=1, formats=2, pixels=384*224, portable=True)
    require(set(result) == set(final), "unexpected scene result")
    match(result, **final)
    expected = [
        dict(action="composite", dpi=96, windows=4, covered=1, alpha=128, pixels=384*224, empty=True),
        dict(action="freeze", width=384, height=224, hidden_after=3, empty=True),
        dict(action="formats", png=True, dibv5=True, equal=384*224, opaque=True, changed_desktop=True,
             returned=True, released=True),
        dict(action="image-preview", lazy=True, dimensions=True, focus=True, unchanged=True),
        dict(action="retired", keys=2, unchanged=True, exited=True)
    ]
    events = project(body, " ".join(["paired"] * len(expected)))
    for data, proof in zip(events, expected, strict=True):
        require(set(data) == set(proof), "unexpected scene disclosure")
        match(data, **proof)


def system_tests(body, result, vault, platform):
    require(digest(vault) and digest(platform) and vault != platform, "unbound system probes")
    match(result, case="J", temporary=True, source=vault.upper(), platform=platform.upper(), checks=6)
    names = ("headers", "removal", "roundtrip", "registration", "rebind", "tray")
    for event, name in zip(project(body, " ".join(["paired"] * len(names))), names, strict=True):
        match(event, action=name, ran=1, passed=1, exact=True, temporary=True, empty=True)


def inspector(body, result, packages, proof_zh, proof_en):
    match(result, variants=3, cancelled=True)
    steps = project(body, " ".join(["paired"] * 12))
    variants = {"auto": packages["next"]["setup_sha256"], "zh": proof_zh, "en": proof_en}
    require(all(digest(v) for v in variants.values()) and len(set(variants.values())) == 3,
            "distinct wizard inputs required")
    runs = set()
    for i, (variant, expected) in enumerate(variants.items()):
        screens = steps[4 * i:4 * i + 4]
        stamps = set()
        for entry, name in zip(screens[:3], ("welcome", "components", "directory"), strict=True):
            match(entry, action="wizard")
            data = entry["checks"]
            match(data, variant=variant, page=name, lang="en" if variant == "en" else "zh",
                  guarded=True, masked=name == "directory")
            width, height, gap = data["width"], data["height"], data["gap"]
            require(type(width) is type(height) is type(gap) is int and 300 <= width <= 2600 and 200 <= height <= 1900
                    and (12 <= gap < width if name == "welcome" else gap == 0)
                    and digest(data["sha"].lower()) and re.fullmatch("[0-9]{8}T[0-9]{6}[.][0-9]{7}Z", data["stamp"]),
                    "bad wizard screen")
            stamps.add(data["stamp"])
        match(screens[3], action="cancelled")
        match(screens[3]["checks"], variant=variant, hash=expected.upper(), exit=1, retired=True, no_install=True)
        require(len(stamps) == 1 and not runs.intersection(stamps), "inconsistent wizard session")
        runs.update(stamps)


def wizard(body, result, case, baseline, brief=False):
    purge = case == "D"
    match(result, interactive=True, clear=purge)
    actions = [data for kind, data in body if kind == "paired"]
    project(body, " ".join(["exit-code"] + ["paired"] * len(actions) + ["checkpoint"] * 3))
    match(body[0][1], stage="install-next", exit=0, expected=0)
    expected = ("next-start tray-app.settings next-appearance record-target record-listening annotation-rebound "
                "tray-app.quit next-quit retained-history verified-uninstaller removal-default ")
    expected += "explicit-removal uninstall-layout removal-finished " if purge else "uninstall-layout removal-finished retained-history "
    expected += "removal-verified"
    helpers = [row["checks"] for row in actions if row["action"] == "deployment-result"]
    require(len(helpers) == 1, "missing deployment result")
    match(helpers[0], observed=True, exit=0)
    samples = [row["checks"] for row in actions if row["action"] == "brief-reader"]
    require(len(samples) == int(brief) and not (brief and purge), "unexpected reader")
    if brief:
        match(samples[0], released=True)
        delay = samples[0]["delay"]
        require(type(delay) is int and 85 <= delay < 10000, "reader did not outlive first move")
    critical = [(event["action"], event["checks"]) for event in actions
                if event["action"] not in {"notification", "overflow-closed", "deployment-result", "brief-reader"}]
    steps = project(critical, expected)
    by_name = dict(critical)
    match(by_name["next-start"], tray=True, panel=True, instance=True)
    for action in ("tray-app.settings", "tray-app.quit"):
        match(by_name[action], notification=True, owned_menu=True)
    match(by_name["next-appearance"], dark=True, teal=True, startup=True)
    match(by_name["record-listening"], hit=True, mouse=True)
    match(by_name["annotation-rebound"], prior_collision=False, recovered=True)
    match(by_name["next-quit"], tray=True, exit=True)
    for name, fields in critical:
        if name == "retained-history":
            match(fields, integrity=True, preferences=True, success=True)
    match(by_name["verified-uninstaller"], child=True, launcher=True, interactive=True, digest=True)
    match(by_name["removal-default"], clear=False, samples=8, presets=6, owned=True)
    if purge:
        require(digest(baseline), "missing prior default retention digest")
        match(by_name["explicit-removal"], checked=True, verified=True, baseline=baseline)
    match(by_name["uninstall-layout"], clear=True)
    gap = by_name["uninstall-layout"]["pixels"]
    require(type(gap) is int and gap >= 12, "insufficient wizard gutter")
    match(by_name["removal-finished"], closed=True, exit=0, clear=purge)
    match(steps[-1], clear=purge, presets=6, samples=8, uninstalled=True)


def startup_observations(actions, case, starts, exits, required):
    fresh = [i for i, row in enumerate(actions) if row["action"] == "first-desktop"]
    repeat = [i for i, row in enumerate(actions) if row["action"] == "return-desktop"]
    if not (required or fresh or repeat):
        return
    require(case == "A" and len(fresh) == len(repeat) == 1 and len(starts) == len(exits) == 2,
            "missing entry samples")
    require(fresh[0] + 1 == starts[0] < exits[0] < repeat[0] and repeat[0] + 1 == starts[1] < exits[1],
            "startup order")
    tip, quiet = (actions[index]["checks"] for index in (fresh[0], repeat[0]))
    match(tip, foreground=True, passive=True, aligned=True, empty_history=True, defaults=True, old_unchanged=True)
    match(quiet, foreground=True, silent=True, duplicates=3, normal=2, single=True)
    require(type(tip.get("no_database")) is bool and type(tip.get("empty_database")) is bool
            and tip["no_database"] != tip["empty_database"], "missing initial database state")
    require(type(tip.get("duration_ms")) is int and 4300 <= tip["duration_ms"] <= 7000,
            "first launch tip")
    require(type(quiet.get("duration_ms")) is int and quiet["duration_ms"] >= 6000
            and type(quiet.get("samples")) is int and quiet["samples"] >= 60, "short relaunch test")


def about_observation(actions, case, installed, required):
    positions = [i for i, item in enumerate(actions) if item["action"] == "installed-about"]
    if not required and not positions:
        return
    require(case == "A" and len(positions) == 1 and positions[0] > 0 and
            actions[positions[0]-1]["action"] == "next-appearance", "missing installed version check")
    version = installed["app"]["version"]
    require(version and installed["setup"]["version"] == version and digest(installed["binary_sha256"]),
            "different installation versions")
    match(actions[positions[0]]["checks"], version_digest=sha(version.encode("utf8")).upper(),
          binary=installed["binary_sha256"].upper(), workspace=True, registered=True, file_version=True, links=3)


def notepad_observations(actions, case, panels, exits, required):
    selected = [(i, row) for i, row in enumerate(actions) if row["action"].startswith("notepad-")]
    if not (required or selected):
        return
    names = ["notepad-target", "notepad-preview", "notepad-empty", "notepad-retired"]
    require(case == "A" and len(panels) == 3 and len(exits) == 2 and
            [row["action"] for _, row in selected] == names and
            panels[-1] < selected[0][0] < selected[-1][0] < exits[-1], "missing or displaced editor test")
    target, preview, empty, closed = (row["checks"] for _, row in selected)
    require(set(target) == {"packaged", "classic", "known_file", "editor"} and
            type(target["packaged"]) is bool and type(target["classic"]) is bool and
            target["packaged"] != target["classic"], "unknown editor identity")
    match(target, known_file=True, editor=True)
    for item, active in ((preview, True), (empty, False)):
        require(set(item) == {"focused", "sequence", "formats", "returned",
                              "exact", "geometry", "preview", "elapsed_ms"} and
                type(item["elapsed_ms"]) is int and 0 < item["elapsed_ms"] < 20000 and
                (active or item["elapsed_ms"] >= 1200), "editor checks or duration")
        match(item, focused=True, sequence=True, formats=True, returned=True,
              exact=active, geometry=active, preview=active)
    require(set(closed) == {"window_closed", "file_unchanged", "next_alive"}, "unexpected editor data")
    match(closed, window_closed=True, file_unchanged=True, next_alive=True)


def desktop(body, result, case, packages, ledger, *, first_run=False, notepad=False, about=False):
    match(result, verified_retention=True)
    start = ["install-legacy", "install-next"]
    stop = ["remove-next", "remove-legacy"]
    if case == "B":
        start.reverse()
    if case in {"A", "H"}:
        stop.reverse()
    steps = start + (["busy-upgrade", "busy-uninstall", "upgrade", "reject-downgrade"] if case == "C" else []) + stop
    actions = [data for kind, data in body if kind == "paired"]
    project(body, " ".join(["exit-code"] * len(steps) + ["paired"] * len(actions) + ["checkpoint"] * len(ledger)))
    require(not any("failed" in row["action"] or row["action"] == "record-not-listening" for row in actions),
            "failed check in success stream")
    for name, (_, event) in zip(steps, body[:len(steps)], strict=True):
        code = {"busy-upgrade": 10, "busy-uninstall": 10, "reject-downgrade": 13}.get(name, 0)
        match(event, stage=name, exit=code, expected=code)

    def checks(name, count=1, **values):
        selected = [i for i, item in enumerate(actions) if item["action"] == name]
        require(len(selected) == count, "incorrect number of desktop operations")
        for index in selected:
            match(actions[index]["checks"], **values)
        return selected

    old_survives = case not in {"A", "H"}
    old = packages["legacy"]
    removal = next(row["files"]["old_remove"]["sha256"] for row in ledger if "old_remove" in row["files"])
    checks("legacy-files", app=old["app"]["version"], shell=old["setup"]["version"], app_id=True,
           desktop=True, menu=True, payload=True, uninstaller=removal.upper())
    checks("next-appearance", dark=True, teal=True, startup=True)
    checks("two-instances", 3 if case == "C" else 2, independent=True, icons=2)
    checks("existing-conflict", 0 if case == "B" else 1, visible=True, retry=True)
    checks("upgrade-controls", 1 if case == "C" else 0, blocked=True, preserved=True, startup=True)
    checks("tray-app.settings", 2, notification=True, owned_menu=True)
    checks("tray-app.quit", 1 if old_survives else 2, notification=True, owned_menu=True)
    checks("duplicate-next", 1 if old_survives else 2, single=True, foreground_returned=True)
    checks("duplicate-legacy", 2 if old_survives else 1, single=True, foreground_returned=True)
    visits = 2 if old_survives else 1
    checks("legacy-guide-menu-settings", visits, successful=True)
    for role in ("legacy-Guide", "legacy-Settings"):
        checks(role, visits, role_ok=True)
    checks("legacy-Annotation", 3 if old_survives else 1, role_ok=True)
    checks("legacy-Menu", visits * 3, role_ok=True)

    old_starts = checks("old-start", 2 if old_survives else 1, tray=True, annotation=True, instance=True)
    new_starts = checks("next-start", 1 if old_survives else 2, tray=True, panel=True, instance=True)
    require((new_starts[0] < old_starts[0]) == (case == "B"), "wrong launch order")
    a, b, c = checks("record-listening", 3, hit=True, mouse=True)
    rebound, = checks("annotation-rebound", recovered=True, prior_collision=case != "B")
    conflict, = checks("pair-conflict", blocked=True, old_registration=True, retained=True, retry=True, restored=True)
    pair, = checks("paired-interactions", two_trays=True, two_shortcuts=True, isolated=True)
    old_keys = checks("legacy-hotkey", 3 if old_survives else 1, key="Alt+A", retired=True, real_toolbar=True)
    new_keys = checks("next-panel", 1 if old_survives else 3, key="Alt+Space", panel=True, focus=True)
    if case == "H":
        restart, = checks("shell-replaced", fresh=True, old_exited=True, icons=2, bindings=3)
        require(rebound < restart < b, "wrong shell restart order")
        kinds = [event["checks"]["input"] for event in actions if event["action"] == "notification"]
        require(kinds == ["right", "keyboard", "right", "right"], "missing post-restart input")
    else:
        checks("shell-replaced", 0)
    require(new_starts[0] < a < rebound < b < c < conflict < new_keys[0] < old_keys[0] < pair
            and old_starts[0] < b, "incorrect order of interactive tests")
    old_exit = checks("old-quit", len(old_starts), tray=True, exit=True)
    new_exit = checks("next-quit", len(new_starts), tray=True, exit=True)
    startup_observations(actions, case, new_starts, new_exit, first_run)
    about_observation(actions, case, packages["next"], about)
    notepad_observations(actions, case, new_keys, new_exit, notepad)
    old_removed, = checks("legacy-retained", absent=True, data=True)
    new_removed, = checks("next-retained", absent=True, data=True)
    kept, = checks("retained-history", integrity=True, preferences=True, success=True)
    if old_survives:
        order = (pair, new_exit[0], new_removed, old_keys[1], old_exit[0], old_starts[1], old_keys[2],
                 old_exit[1], old_removed, kept)
    else:
        order = (pair, old_exit[0], old_removed, new_keys[1], new_exit[0], new_starts[1], new_keys[2],
                 new_exit[1], new_removed, kept)
    require(list(order) == sorted(order), "invalid survivor check order")


def main():
    parser = Options(description=__doc__, allow_abbrev=False)
    parser.add_argument("--case", required=True, choices=("A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "Q"))
    parser.add_argument("--run", required=True)
    parser.add_argument("--proof", type=Path, required=True)
    parser.add_argument("--proof-sha256", required=True)
    parser.add_argument("--cycle", type=Path, required=True)
    parser.add_argument("--disc-sha256", required=True)
    parser.add_argument("--snapshot", required=True)
    parser.add_argument("--default-receipt")
    parser.add_argument("--proof-zh", type=str.lower)
    parser.add_argument("--proof-en", type=str.lower)
    parser.add_argument("--vault-sha256", type=str.lower)
    parser.add_argument("--platform-sha256", type=str.lower)
    parser.add_argument("--brief-reader", action="store_true")
    parser.add_argument("--logoff", action="store_true")
    parser.add_argument("--startup-denial", action="store_true")
    parser.add_argument("--from-m7", action="store_true")
    parser.add_argument("--first-run", action="store_true")
    parser.add_argument("--notepad", action="store_true")
    parser.add_argument("--about", action="store_true")
    args = parser.parse_args()
    require(not args.first_run or args.case == "A", "unexpected first launch")
    require(not (args.about or args.notepad) or args.first_run, "missing first launch checks")
    require(not args.startup_denial or args.case == "L", "unexpected startup check")
    require(not args.from_m7 or args.case == "I", "unexpected trial scenario")
    require(all((value is not None) == (args.case == "J") for value in (args.vault_sha256, args.platform_sha256)),
            "unexpected probe inputs")
    require(not args.brief_reader or args.case == "F", "unexpected contention test")
    require(all((value is not None) == (args.case == "G") for value in (args.proof_zh, args.proof_en)),
            "unexpected wizard inputs")
    require((args.default_receipt is not None) == (args.case == "D"), "unexpected default receipt")
    require(re.fullmatch("[0-9a-f]{10}", args.run)
            and digest(args.disc_sha256.lower()) and str(UUID(args.snapshot)) == args.snapshot
            and re.fullmatch("[a-z][a-z0-9-]{1,42}[0-9][.]jsonl", args.cycle.name), "invalid identity")
    packages = package_record(read(args.proof, 65536), args.proof_sha256, args.case)
    require(packages["upgrade_fixture"]["role"] == ("current" if args.from_m7 else "previous"),
            "unexpected package role")
    raw = [read(args.cycle.with_name(args.cycle.stem + part + ".jsonl"), 1_048_576)
           for part in ("", "a", "b", "c", "d")]
    events = cycle([records(data) for data in raw], args.snapshot, args.disc_sha256, args.case, logoff=args.logoff)
    if args.case == "L":
        body, result = [], {}
    else:
        body, result = session(events, args.case, packages, args.proof_sha256, vault=args.vault_sha256)
    if args.case == "L":
        login_actions(events, packages, args.proof_sha256, denied=args.startup_denial)
        count = 0
    elif args.case == "Q":
        scene_case(body, result, packages)
        count = 0
    elif args.case == "K":
        history_case(body, result, packages)
        count = 0
    elif args.case == "J":
        system_tests(body, result, args.vault_sha256, args.platform_sha256)
        count = 0
    elif args.case == "I":
        installation_case(body, result, packages, args.from_m7)
        count = 0
    elif args.case == "G":
        inspector(body, result, packages, args.proof_zh, args.proof_en)
        count = 0
    elif args.case == "E":
        require(not body, "unexpected migration records")
        match(result, restored=True, migrated=True, verified_samples_deleted=True,
              rejected_nonempty=True, clean=True)
        count = 0
    else:
        context = dict(case=args.case, run_digest=sha(args.run.encode()), packages=args.proof_sha256.lower())
        samples = templates(lambda name: read(Path(__file__).with_name("samples") / name, 2048))
        ledger = [data for name, data in body if name == "checkpoint"]
        verify(ledger, context, packages, samples)
        count = len(ledger)
        if args.case in {"F", "D"}:
            wizard(body, result, args.case, args.default_receipt, args.brief_reader)
        else:
            desktop(body, result, args.case, packages, ledger, first_run=args.first_run,
                    notepad=args.notepad, about=args.about)
    fingerprint = sha("".join(sha(data) for data in raw).encode())
    print(json.dumps(dict(case=args.case, checks=count, receipt_set=fingerprint, replay=True,
                          current=packages["next"]["setup_sha256"]), sort_keys=True))


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        reason = str(error) if type(error) is ValueError and re.fullmatch(r"[a-zA-Z0-9 _.+-]{1,95}", str(error)) \
            else type(error).__name__
        print(json.dumps({"replay": False, "reason": reason}))
        raise SystemExit(1) from None
