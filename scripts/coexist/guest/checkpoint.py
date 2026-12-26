"""Check a fixed file inventory in an externally isolated disposable Windows guest.

No installation, process control, registry access, file writes or enumeration.
The controller owns VM isolation, native interaction and snapshot rollback.
"""
from __future__ import annotations

import json
import os
from pathlib import Path, PureWindowsPath
import re
import stat
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from preflight import (LEGACY_EXE, LEGACY_SHA, MAX_UNPACKED, Options, read, require, sha,
                       unique_fields, validate_path)

PRESETS = ("capture-parameters.toml", "capture-regions.toml", "capture.toml",
           "clipboard.toml", "custom-capture.toml", "save-paths.toml")
TEMPLATES = "d823af691dc6e12bcb90d437dd1e47195ae68de22b4f6661c9cb37a045ca5800"
OLD = PureWindowsPath("Lexift")
NEW = PureWindowsPath("Programs", "Lexift Next")
DATA = PureWindowsPath("LexiftNext")
FILES = {
    "old": OLD / "lexift.exe", "old_remove": OLD / "uninstall.exe",
    "next": NEW / "lexift-next.exe", "next_remove": NEW / "Uninstall.exe",
    "license": NEW / "LICENSE.txt", "notices": NEW / "THIRD-PARTY-NOTICES.txt",
    **{name: DATA / name for name in PRESETS},
}

# (legacy installed, Next package, six exact presets, controller-reported exit)
STATES = {
    "empty": (False, None, False, None),
    "legacy": (True, None, False, None),
    "current": (False, "next", True, None),
    "both": (True, "next", True, None),
    "older": (True, "upgrade_fixture", True, None),
    "busy-upgrade": (True, "upgrade_fixture", True, 10),
    "busy-uninstall": (True, "upgrade_fixture", True, 10),
    "upgraded": (True, "next", True, 0),
    "downgrade": (True, "next", True, 13),
    "legacy-survives": (True, None, True, None),
    "next-survives": (False, "next", True, None),
    "retained": (False, None, True, None),
    "cleared": (False, None, False, None),
}
CASES = {
    "A": ("empty", "legacy", "both", "next-survives", "retained"),
    "B": ("empty", "current", "both", "legacy-survives", "retained"),
    "C": ("empty", "legacy", "older", "busy-upgrade", "busy-uninstall", "upgraded",
          "downgrade", "legacy-survives", "retained"),
    "D": ("empty", "current", "cleared"),
    "F": ("empty", "current", "retained"),
    "H": ("empty", "legacy", "both", "next-survives", "retained"),
}


def digest(value: object) -> bool:
    return isinstance(value, str) and re.fullmatch("[0-9a-f]{64}", value) is not None


def templates(source) -> dict:
    rows = {name: source(name) for name in PRESETS}
    normalized = {name: sha(data.replace(b"\r\n", b"\n")) for name, data in rows.items()}
    proof = "".join(f"{name}\0{value}\n" for name, value in normalized.items())
    require(sha(proof.encode("ascii")) == TEMPLATES, "wrong preset templates")
    # Compare exact bytes, including the line endings supplied by the medium.
    return {name: sha(data) for name, data in rows.items()}


def guest_directory(local: str, run: str) -> PureWindowsPath:
    require(re.fullmatch("[0-9a-f]{10}", run), "invalid guest run")
    expected = rf"C:\Users\LxGuest-{run}\AppData\Local"
    require(local.casefold() == expected.casefold(), "expected a dedicated test profile")
    return PureWindowsPath(expected)


def package_record(data: bytes, trusted: str, scenario: str) -> dict:
    require(sha(data) == trusted.lower(), "package receipt digest mismatch")
    record = json.loads(data, object_pairs_hook=unique_fields)
    require(record["expected_payloads"] is True and record["scope"] == "read-only artifacts"
            and record["legacy"]["setup_sha256"] == LEGACY_SHA
            and record["legacy"]["binary_sha256"] == LEGACY_EXE, "wrong package receipt")
    for key, role in [("next", "current"), ("upgrade_fixture", "previous")]:
        if role == "previous" and scenario != "C":
            continue
        entry = record[key]
        require(entry and entry["product"] == "com.lexift.next" and entry["role"] == role
                and entry["record_digest_checked"] is True and entry["deployment_files_match"] is True
                and all(digest(entry[k]) for k in ("setup_sha256", "binary_sha256", "record_sha256",
                                                  "license_sha256", "notices_sha256", "deploy_sha256")),
                "missing trusted build record")
    if scenario == "C":
        require(all(record["next"][key] != record["upgrade_fixture"][key]
                    for key in ("setup_sha256", "binary_sha256")), "identical upgrade inputs")
    if scenario in {"D", "F"}:
        require(record["next"]["archived_m7"] is False, "archived removal fixture not approved")
    return record


def expected(stage, packages, samples, registered):
    legacy, role, keep, _ = STATES[stage]
    files = {}
    if legacy:
        # The old NSIS uninstaller is generated at install time. Compare its
        # digest and identity across checkpoints; never run it from this tool.
        files.update(old=LEGACY_EXE, old_remove=None)
    if role:
        require(digest(registered), "missing registered uninstaller hash")
        spec = packages[role]
        files.update(next=spec["binary_sha256"], next_remove=registered,
                     license=spec["license_sha256"], notices=spec["notices_sha256"])
    else:
        require(registered is None, "unexpected uninstaller hash")
    if keep:
        files.update(samples)
    return files


def inspect(path: Path, *, directory=False):
    # Stop on the first missing ancestor. Never probe a descendant of a link.
    for part in [*reversed(path.parents), path]:
        try:
            info = part.lstat()
        except FileNotFoundError:
            return None
        require(not info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT, "linked checkpoint")
        if directory or part != path:
            require(stat.S_ISDIR(info.st_mode), "unexpected path type")
        else:
            require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_ino,
                    "ambiguous file ownership")
    return info


def observe(local: Path, stage: str, wanted: dict) -> dict:
    validate_path(local)
    require(inspect(local, directory=True) is not None, "missing guest folder")
    if stage == "empty":
        require(all(inspect(local / root, directory=True) is None for root in (OLD, NEW, DATA)),
                "nonempty guest snapshot")
    if STATES[stage][1] is None:
        require(inspect(local / NEW, directory=True) is None, "Next installation directory remains")
    if stage == "cleared":
        require(inspect(local / DATA, directory=True) is None, "sample directory remains")
    result = {}
    for key, name in FILES.items():
        path = local / name
        before = inspect(path)
        require((before is not None) == (key in wanted), "wrong file presence")
        if before is None:
            continue
        actual = sha(read(path, 2048 if key in PRESETS else MAX_UNPACKED))
        after = inspect(path)
        require(after and os.path.samestat(before, after) and before.st_size == after.st_size
                and before.st_mtime_ns == after.st_mtime_ns, "file replaced during checkpoint")
        require(wanted[key] in (None, actual), "unexpected installed bytes")
        result[key] = {"sha256": actual, "identity": sha(f"{before.st_dev}:{before.st_ino}".encode())}
    return result


def verify(rows: list[dict], context: dict, packages: dict, samples: dict, *, count=None) -> None:
    steps = CASES[context["case"]]
    if count is not None:
        require(0 <= count <= len(steps), "invalid checkpoint count")
        steps = steps[:count]
    require(len(rows) == len(steps), "incomplete checkpoint sequence")
    previous, previous_role = {}, None
    for stage, row in zip(steps, rows, strict=True):
        _, role, _, code = STATES[stage]
        require(set(row) == {"context", "stage", "reported_exit", "registered_uninstaller", "files",
                             "files_checked", "isolation_checked", "desktop_checked", "rollback_checked"}
                and all(row[key] is False for key in ("isolation_checked", "desktop_checked", "rollback_checked")),
                "unexpected checkpoint claims")
        require(row["context"] == context and row["stage"] == stage and row["reported_exit"] == code
                and type(row["reported_exit"]) is type(code)
                and row["files_checked"] is True, "checkpoint order or identity mismatch")
        files = row["files"]
        wanted = expected(stage, packages, samples, row["registered_uninstaller"])
        require(files.keys() == wanted.keys(), "missing or unexpected checkpoint field")
        for key, item in files.items():
            require(set(item) == {"sha256", "identity"} and all(digest(v) for v in item.values())
                    and wanted[key] in (None, item["sha256"]), "bad checkpoint digest")
            if key in previous and (key in PRESETS or key.startswith("old") or role == previous_role):
                require(item == previous[key], "unchanged file was replaced")
        previous, previous_role = files, role


def ledger(path: Path, count: int) -> list[dict]:
    records = read(path, 128 * 1024).decode("utf-8").splitlines()
    require(len(records) == count, "wrong checkpoint count")
    return [json.loads(line, object_pairs_hook=unique_fields) for line in records]


def main():
    parser = Options(description=__doc__, allow_abbrev=False)
    parser.add_argument("--case", required=True, choices=CASES)
    parser.add_argument("--run", required=True)
    parser.add_argument("--proof", type=Path, required=True)
    parser.add_argument("--proof-sha256", required=True)
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument("--stage", choices=STATES)
    action.add_argument("--verify", type=Path)
    parser.add_argument("--guest-local")
    parser.add_argument("--prior", type=Path)
    parser.add_argument("--registered-uninstaller", type=str.lower)
    parser.add_argument("--reported-exit", type=int)
    args = parser.parse_args()
    require(re.fullmatch("[0-9a-f]{10}", args.run), "invalid guest run")
    if args.stage:
        require(args.stage in CASES[args.case] and args.guest_local, "unexpected guest checkpoint")
        index = CASES[args.case].index(args.stage)
        require((args.prior is None) == (index == 0), "unexpected or missing prior ledger")
        guest = guest_directory(args.guest_local, args.run)
        require(args.reported_exit == STATES[args.stage][3], "wrong reported installer result")
    else:
        require(args.prior is None and args.guest_local is None and args.reported_exit is None
                and args.registered_uninstaller is None,
                "ledger verification cannot inspect a guest profile")
    packages = package_record(read(args.proof, 65536), args.proof_sha256, args.case)
    samples = templates(lambda name: read(Path(__file__).with_name("samples") / name, 2048))
    context = dict(case=args.case, run_digest=sha(args.run.encode()), packages=args.proof_sha256.lower())
    result = dict(context=context, isolation_checked=False, desktop_checked=False, rollback_checked=False)
    if args.stage:
        prior = ledger(args.prior, index) if args.prior else []
        verify(prior, context, packages, samples, count=index)
        wanted = expected(args.stage, packages, samples, args.registered_uninstaller)
        files = observe(Path(guest), args.stage, wanted)
        result.update(stage=args.stage, files=files, registered_uninstaller=args.registered_uninstaller,
                      reported_exit=args.reported_exit, files_checked=True)
        verify([*prior, result], context, packages, samples, count=index + 1)
    else:
        records = ledger(args.verify, len(CASES[args.case]))
        verify(records, context, packages, samples)
        result.update(file_matrix_passed=True, checkpoints=len(records))
    print(json.dumps(result, separators=(",", ":"), sort_keys=True))


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        reason = str(error) if type(error) is ValueError and re.fullmatch(r"[a-zA-Z0-9 _.+-]{1,95}", str(error)) \
            else type(error).__name__
        print(json.dumps({"files_checked": False, "reason": reason}))
        raise SystemExit(1) from None
