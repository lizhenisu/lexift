"""Only the checked-in templates and synthetic records are used. No guest is opened."""
import copy
from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path, PureWindowsPath
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import checkpoint as c


def synthetic_package(role):
    fields = {key: c.sha((role + key).encode()) for key in (
        "setup_sha256", "binary_sha256", "record_sha256", "license_sha256", "notices_sha256", "deploy_sha256")}
    return dict(product="com.lexift.next", role=role, record_digest_checked=True,
                deployment_files_match=True, archived_m7=False, **fields)


class CheckpointControls(unittest.TestCase):
    def setUp(self):
        self.packages = dict(scope="read-only artifacts", expected_payloads=True,
                             legacy=dict(setup_sha256=c.LEGACY_SHA, binary_sha256=c.LEGACY_EXE),
                             next=synthetic_package("current"), upgrade_fixture=synthetic_package("previous"))
        self.samples = c.templates(lambda name: (Path(__file__).parent / "samples" / name).read_bytes())

    def rows(self, case):
        context = dict(case=case, run_digest=c.sha(b"controlled"), packages=c.sha(b"fixed"))
        rows = []
        for phase in c.CASES[case]:
            _, role, _, code = c.STATES[phase]
            registered = c.sha(role.encode()) if role else None
            values = c.expected(phase, self.packages, self.samples, registered)
            files = {key: dict(sha256=digest or c.sha(b"legacy uninstaller"),
                               identity=c.sha(key.encode())) for key, digest in values.items()}
            rows.append(dict(context=context.copy(), stage=phase, files=files, files_checked=True,
                             reported_exit=code, registered_uninstaller=registered, isolation_checked=False,
                             desktop_checked=False, rollback_checked=False))
        return context, rows

    def test_all_transitions_are_explicit(self):
        for case in c.CASES:
            context, rows = self.rows(case)
            c.verify(rows, context, self.packages, self.samples)
            self.assertEqual(set(rows[-1]["files"]), set() if case == "D" else set(c.PRESETS))
            for index in range(len(rows)):
                c.verify(rows[:index], context, self.packages, self.samples, count=index)
                with self.subTest(case=case, skipped=index), self.assertRaises(ValueError):
                    c.verify(rows[:index] + rows[index+1:], context, self.packages, self.samples)

    def test_missing_prior_or_wrong_case_stops_before_guest_access(self):
        argv = ["checkpoint.py", "--case", "A", "--stage", "legacy", "--run", "0123456789",
                "--guest-local", r"C:\Users\LxGuest-0123456789\AppData\Local",
                "--proof", "mock", "--proof-sha256", "1" * 64]
        with patch.object(c, "read", side_effect=AssertionError("unexpected read")), \
             patch.object(sys, "argv", argv), self.assertRaisesRegex(ValueError, "prior ledger"):
            c.main()
        context, rows = self.rows("C")
        rows[0]["context"]["case"] = "D"
        with self.assertRaises(ValueError):
            c.verify(rows[:1], context, self.packages, self.samples, count=1)

    def test_replacement_or_disappearance_fails_even_if_other_product_survives(self):
        for case, key in [("A", "old_remove"), ("A", "next"), ("B", "old"), ("C", "capture-regions.toml")]:
            context, rows = self.rows(case)
            repeated = [row for row in rows if key in row["files"]]
            self.assertGreaterEqual(len(repeated), 2)
            repeated[1]["files"][key]["identity"] = c.sha(b"replaced")
            with self.subTest(case=case, key=key), self.assertRaises(ValueError):
                c.verify(rows, context, self.packages, self.samples)

    def test_failure_code_guest_mismatch_or_unverified_claim_cannot_pass(self):
        context, rows = self.rows("C")
        for index, name, value in [(3, "reported_exit", 0), (4, "reported_exit", 1), (5, "reported_exit", False),
                                   (6, "reported_exit", 10), (6, "registered_uninstaller", c.sha(b"changed")),
                                   (2, "desktop_checked", True), (8, "extra", "unknown")]:
            bad = copy.deepcopy(rows)
            bad[index][name] = value
            with self.subTest(phase=index, field=name), self.assertRaises(ValueError):
                c.verify(bad, context, self.packages, self.samples)
        rows[-1]["context"]["run_digest"] = c.sha(b"other")
        with self.assertRaises(ValueError):
            c.verify(rows, context, self.packages, self.samples)

    def test_retention_and_authorized_cleanup_cannot_be_substituted(self):
        for case, source in [("A", "D"), ("D", "B")]:
            context, rows = self.rows(case)
            rows[-1]["files"] = self.rows(source)[1][-1]["files"]
            with self.assertRaises(ValueError):
                c.verify(rows, context, self.packages, self.samples)

    def test_unchanged_bytes_are_required_through_upgrade_and_uninstall(self):
        context, rows = self.rows("C")
        for file in c.PRESETS:
            altered = copy.deepcopy(rows)
            altered[-1]["files"][file]["sha256"] = c.sha(b"changed")
            with self.assertRaises(ValueError):
                c.verify(altered, context, self.packages, self.samples)
        with self.assertRaises(ValueError):
            c.templates(lambda _: b"version=1\n")

    def test_must_use_dedicated_guest_alias(self):
        alias = r"C:\Users\LxGuest-0123456789\AppData\Local"
        self.assertEqual(c.guest_directory(alias, "0123456789"), PureWindowsPath(alias))
        for invalid in (alias.replace("0123456789", "1234567890"), alias + r"\..\Local",
                        alias.replace("LxGuest-0123456789", "Public"), r"\\server\share"):
            with self.assertRaises(ValueError):
                c.guest_directory(invalid, "0123456789")

    def test_wrong_presence_stops_before_reading_unrequested_bytes(self):
        with patch.object(c, "validate_path"), patch.object(c, "inspect", return_value=object()), \
             patch.object(c, "read", side_effect=AssertionError("unexpected read")), self.assertRaises(ValueError):
            c.observe(PureWindowsPath(r"C:\mock"), "current", dict(self.samples))

    def test_measured_files_match_both_role_and_stable_identity(self):
        root = PureWindowsPath(r"C:\mock")
        contents = {
            root / "Programs/Lexift Next/lexift-next.exe": b"currentbinary_sha256",
            root / "Programs/Lexift Next/Uninstall.exe": b"registered",
            root / "Programs/Lexift Next/LICENSE.txt": b"currentlicense_sha256",
            root / "Programs/Lexift Next/THIRD-PARTY-NOTICES.txt": b"currentnotices_sha256",
        }
        for name in c.PRESETS:
            contents[root / "LexiftNext" / name] = (Path(__file__).parent / "samples" / name).read_bytes()
        wanted = c.expected("current", self.packages, self.samples, c.sha(b"registered"))
        identities = {name: index for index, name in enumerate(contents, 1)}

        def metadata(path, *, directory=False):
            if directory:
                return object() if path == root else None
            if path not in contents:
                return None
            return SimpleNamespace(st_dev=1, st_ino=identities[path], st_size=len(contents[path]), st_mtime_ns=7)

        with patch.object(c, "validate_path"), patch.object(c, "inspect", side_effect=metadata), \
             patch.object(c, "read", side_effect=lambda path, _: contents[path]) as reader:
            files = c.observe(root, "current", wanted)
            self.assertEqual(set(files), {"next", "next_remove", "license", "notices", *c.PRESETS})
            self.assertEqual(reader.call_count, 10)
            sample = root / "LexiftNext" / "custom-capture.toml"
            contents[sample] += b"\n"
            with self.assertRaisesRegex(ValueError, "installed bytes"):
                c.observe(root, "current", wanted)

            def replacing(path, _):
                identities[path] += 20
                return contents[path]

            reader.side_effect = replacing
            with self.assertRaisesRegex(ValueError, "replaced during checkpoint"):
                c.observe(root, "current", wanted)

    def test_package_record_requires_controller_hash_and_independent_sidecars(self):
        encoded = json.dumps(self.packages).encode()
        self.assertEqual(c.package_record(encoded, c.sha(encoded), "C"), self.packages)
        with self.assertRaises(ValueError):
            c.package_record(encoded, c.sha(b"different"), "C")
        self.packages["upgrade_fixture"]["record_digest_checked"] = False
        encoded = json.dumps(self.packages).encode()
        with self.assertRaises(ValueError):
            c.package_record(encoded, c.sha(encoded), "C")

    def test_command_line_round_trip_never_claims_ui_or_snapshot_results(self):
        proof = json.dumps(self.packages).encode()
        source = Path(__file__).parent / "samples"
        inputs = {"proof": proof, "ledger": b"", **{k: (source / k).read_bytes() for k in c.PRESETS}}
        base = ["checkpoint.py", "--case", "C", "--run", "0123456789", "--proof", "proof",
                "--proof-sha256", c.sha(proof)]
        local = r"C:\Users\LxGuest-0123456789\AppData\Local"

        def execute(options, sample):
            output = StringIO()
            with patch.object(sys, "argv", base + options), redirect_stdout(output), \
                 patch.object(c, "read", side_effect=lambda path, _: inputs[path.name]), \
                 patch.object(c, "observe", return_value=sample) as observer:
                c.main()
            self.assertEqual(observer.call_count, int(sample is not None))
            return output.getvalue()

        for index, row in enumerate(self.rows("C")[1]):
            options = ["--guest-local", local, "--stage", row["stage"]]
            if index:
                options += ["--prior", "ledger"]
            if row["registered_uninstaller"]:
                options += ["--registered-uninstaller", row["registered_uninstaller"].upper()]
            if row["reported_exit"] is not None:
                options += ["--reported-exit", str(row["reported_exit"])]
            inputs["ledger"] += execute(options, row["files"]).encode()
        summary = json.loads(execute(["--verify", "ledger"], None))
        self.assertTrue(summary["file_matrix_passed"])
        self.assertEqual(summary["checkpoints"], 9)
        for name in ("isolation_checked", "desktop_checked", "rollback_checked"):
            self.assertIs(summary[name], False)


if __name__ == "__main__":
    unittest.main()
