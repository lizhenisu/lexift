"""In-memory recording timing checks. No product, media or device access."""
from contextlib import redirect_stdout
from copy import deepcopy
from importlib.util import module_from_spec, spec_from_file_location
from io import StringIO
import json
from pathlib import Path
import unittest
from unittest.mock import mock_open, patch

import compare


spec = spec_from_file_location("host_timing", Path(__file__).with_name("host-timing.py"))
host = module_from_spec(spec)
spec.loader.exec_module(host)


def clips(run):
    rows = []
    for dpi in (96, 120):
        for fps in (30, 60):
            for quality in ("Standard", "High"):
                for audio in ["Silent", "System"] * 5:
                    rows.append(dict(clip=len(rows)+1, dpi=dpi, fps=fps, quality=quality, audio=audio,
                                     width=640, height=360, target_bps=888888, submitted_us=50000+run,
                                     encoded_us=100000, sealed_us=100000, finalize_us=5000))
    return rows, [("A" if run % 2 else "B") * 64, "C" * 64]


def host_files(index, dpi, start=200):
    setup = dict(cycles=40, sha256=("A" if index < 4 else "B")*64, dpi=dpi,
                 language="en" if dpi == 96 else "zh", scene_proof=False, timing_matrix=True)
    events = []
    for n in range(40):
        tick = (index*50+n+1)*100_000_000
        events.append(dict(round=n+1, dpi=dpi, fps=30 if n < 20 else 60, standard=n//10 % 2 == 0,
                           system_sound=bool(n % 2), qpc_frequency=10_000_000, start_before=tick,
                           start_after=tick+250_000, finish_before=tick+20_000_000, finish_after=tick+20_250_000,
                           encoded_100ns=tick+start*10000, sealed_100ns=tick+21_000_000))
    return {"setup.json": json.dumps(setup), "recording-timing.jsonl": "\n".join(map(json.dumps, events)),
            "result.json": '{"status":"passed"}', "host-decode.json": '{"frames":125}',
            "lifetime-review.json": '{"cycles":40,"sound_cycles":20}'}


def opening_events():
    rows = [json.loads(s) for s in host_files(0, 96)["recording-timing.jsonl"].splitlines()]
    for row in rows:
        row["opening_100ns"] = [row["start_before"]+n*10000 for n in (43, 69, 70, 100, 135, 172)]
    return rows


class Timing(unittest.TestCase):
    def test_opening_parts_sum_to_the_original_endpoint_even_on_a_different_qpc_frequency(self):
        events = opening_events()
        for row in events:
            row["qpc_frequency"] *= 3
            for name in ("start_before", "start_after", "finish_before", "finish_after"):
                row[name] *= 3
            row["start_before"] += 1
        rows = host.align(events, 40, 96)
        for row in rows:
            self.assertAlmostEqual(sum(row["opening_ms"].values()), row["start_ms"])
            self.assertEqual(row["opening_ms"]["writer_to_permit"], 1)
            self.assertEqual(row["opening_ms"]["submit_to_encoded"], 28)
        self.assertLess(rows[0]["opening_ms"]["input_to_control"], 43)
        for row in events:
            del row["opening_100ns"]
        original = host.align(events, 40, 96)
        self.assertEqual(host.summarize(rows), host.summarize(original))

    def test_opening_rejects_partial_out_of_range_and_malformed_counters(self):
        events = opening_events()
        values = events[3].pop("opening_100ns")
        with self.assertRaisesRegex(AssertionError, "partial opening"):
            host.align(events, 40, 96)
        for invalid in [None, {}, values[:-1], values+[1], [True]+values[1:],
                        [float(values[0])]+values[1:], [events[3]["start_before"]-1]+values[1:],
                        list(reversed(values)), values[:-1]+[events[3]["encoded_100ns"]+1]]:
            events[3]["opening_100ns"] = invalid
            with self.subTest(invalid=invalid), self.assertRaisesRegex(AssertionError, "opening trace"):
                host.align(events, 40, 96)

    def test_opening_requires_all_phases_and_reports_each_rate_and_audio_mode(self):
        stamp = "20261223T120000.0000000Z"
        files = host_files(0, 96)
        with patch.object(Path, "read_text", lambda p, **kw: files[p.name]):
            with self.assertRaisesRegex(AssertionError, "details unavailable"):
                host.opening(stamp)
            files["recording-timing.jsonl"] = "\n".join(map(json.dumps, opening_events()))
            report = host.opening(stamp)
            self.assertEqual(report["overall"]["samples"], 40)
            for key, values in (("frame_rate", (30, 60)), ("audio", ("silent", "system"))):
                for group in values:
                    self.assertEqual(report[key][group]["samples"], 20)
                    self.assertEqual(report[key][group]["permit_to_grant"]["p95_ms"], 30)
            self.assertNotIn("gates", report)

    def test_failed_summary_uses_exclusive_creation_and_keeps_the_triggering_group(self):
        data = clips(1)[0]+clips(3)[0]
        data[0]["sealed_us"] = data[80]["sealed_us"] = 2000001
        result = dict(gates=compare.gates(data, compare.LIMITS_US))
        with patch.object(Path, "open", mock_open()) as output, redirect_stdout(StringIO()):
            with self.assertRaisesRegex(AssertionError, "96-30-Standard"):
                compare.publish(Path("."), "comparison", result, True)
        output.assert_called_once_with("x", encoding="utf8")
        report = json.loads("".join(call.args[0] for call in output().write.call_args_list))
        self.assertEqual(report["gates"]["status"], "failed")
        self.assertEqual(report["gates"]["groups"]["96-30-Standard"]["over_limit"], ["sealed_us"])

    def test_decode_rows_must_match_original_timing_even_when_p95_is_unchanged(self):
        rows = clips(1)[0]
        log = ["mode Matrix"]
        for r in rows:
            r["frames"], r["rate"] = 90, r["fps"]
            log.append(("clip {clip} {dpi} {fps} {quality} {audio} {width} {height} {frames} "
                        "1000 80 60 0 {submitted_us} {encoded_us} {sealed_us} {finalize_us} 0 1 3 4").format(**r))
        files = {"native.log": "\n".join([*log, "passed release"]),
                 "probe.sha256": "E"*64, "source.sha256": "A"*64,
                 "negative.json": json.dumps(dict(rejected=["missing", "count", "repeated", "lost",
                                                             "pause", "marker", "color", "truncated"]))}
        totals = dict(first_encoded_p95_us=100000, stop_to_sealed_p95_us=100000)
        with patch.object(Path, "read_text", lambda p, **kw: files[p.name]):
            for delta in (0, 1):
                rows[0]["encoded_us"] += delta
                files["decode.jsonl"] = "\n".join(map(json.dumps, [*rows, totals, {"passed": 80}]))
                if delta:
                    with self.assertRaisesRegex(AssertionError, "native measurement"):
                        compare.load("20261223T120000.0000000Z")
                else:
                    self.assertEqual(compare.load("20261223T120000.0000000Z")[0], rows)

    def test_one_group_regresses_while_the_pooled_p95_and_group_median_do_not(self):
        old = clips(1)[0] + clips(3)[0]
        new = deepcopy(old)
        for i in (0, 80):
            new[i]["encoded_us"] = 110000
        at_limit = compare.gates(new, compare.LIMITS_US, old)
        self.assertEqual(at_limit["status"], "passed")
        self.assertEqual(at_limit["groups"]["96-30-Standard"]["metrics"]["encoded_us"]["change_percent"], 10)
        for i in (0, 80):
            new[i]["encoded_us"] += 1
        actual = compare.gates(new, compare.LIMITS_US, old)
        self.assertTrue(actual["overall"]["passed"])
        self.assertEqual(actual["failed"], ["96-30-Standard"])
        self.assertEqual(actual["groups"]["96-30-Standard"]["over_10_percent"], ["encoded_us"])

    def test_short_group_keeps_its_warning_and_aggregate_remains_hard(self):
        old = clips(1)[0]
        new = deepcopy(old)
        new[0]["sealed_us"] = 120000
        checks = compare.gates(new, compare.LIMITS_US, old)
        self.assertEqual(checks["status"], "observation")
        self.assertEqual(len(checks["observation_only"]), 8)
        self.assertIsNone(checks["groups"]["96-30-Standard"]["passed"])
        self.assertEqual(checks["groups"]["96-30-Standard"]["over_10_percent"], ["sealed_us"])
        for row in new[:10]:
            row["sealed_us"] = 120000
        self.assertEqual(compare.gates(new, compare.LIMITS_US, old)["failed"], ["overall"])

    def test_incomplete_groups_and_bad_durations_are_not_passes(self):
        for count in (1, 10, 19, 20):
            data = [{"dpi": 96, "fps": 60, "quality": "high", "start": 750}] * count
            actual = compare.gates(data, {"start": 750})
            self.assertIs(actual["groups"]["96-60-high"]["passed"], True if count >= 20 else None)
        for bad in (0, -1, float("nan"), float("inf"), True):
            with self.subTest(bad=bad), self.assertRaisesRegex(AssertionError, "invalid"):
                compare.gates([dict(data[0], start=bad)], {"start": 750})

    def test_distinct_builds_and_raw_measurements_are_required_across_batches(self):
        data = {str(i): clips(i) for i in (1, 2, 3, 4)}
        with patch.object(compare, "load", side_effect=data.__getitem__), redirect_stdout(StringIO()):
            result = compare.compare("1", "2", "3", "4", write=False)
            self.assertEqual(result["gates"]["overall"]["count"], 160)
            self.assertEqual(result["gates"]["status"], "passed")
            with self.assertRaisesRegex(AssertionError, "distinct"):
                compare.compare("1", "2", "1", "2", write=False)
            data["4"][1][0] = "D"*64
            with self.assertRaisesRegex(AssertionError, "mixed builds"):
                compare.compare("1", "2", "3", "4", write=False)
            data["4"] = clips(4)
            data["4"][0][3] = data["2"][0][3]
            with self.assertRaisesRegex(AssertionError, "duplicated native"):
                compare.compare("1", "2", "3", "4", write=False)

    def test_host_combines_two_screen_pairs_and_checks_each_against_reference(self):
        stamps = [f"20261223T12000{i}.0000000Z" for i in range(8)]
        files = {stamp: host_files(i, (96, 120)[i % 2]) for i, stamp in enumerate(stamps)}
        with patch.object(Path, "read_text", lambda p, **kw: files[p.parent.name][p.name]), \
                redirect_stdout(StringIO()), patch.object(Path, "open", side_effect=AssertionError("write")):
            short = host.review(stamps[:2], write=False)
            self.assertEqual(short["gates"]["status"], "observation")
            self.assertTrue(short["gates"]["overall"]["passed"])
            result = host.review(stamps[4:], stamps[:4], write=False)
            self.assertEqual(result["gates"]["status"], "passed")
            self.assertEqual(result["group"]["120-60-high"]["count"], 20)
            for index in (5, 7):
                name = "recording-timing.jsonl"
                events = list(map(json.loads, files[stamps[index]][name].splitlines()))
                events[-1]["encoded_100ns"] += 210000
                files[stamps[index]][name] = "\n".join(map(json.dumps, events))
            with self.assertRaisesRegex(AssertionError, "120-60-high"):
                host.review(stamps[4:], stamps[:4], write=False)

    def test_timing_compares_only_identical_shortcut_allocations(self):
        stamps = [f"20261223T12100{i}.0000000Z" for i in range(8)]
        files = {stamp: host_files(i, (96, 120)[i % 2]) for i, stamp in enumerate(stamps)}
        for i, stamp in enumerate(stamps):
            run = files[stamp]
            busy = i >= 4
            held = [65] if busy else []
            ours = [32, 49, 83, 84, 88, 118] if busy else [32, 49, 65, 83, 84, 88]
            setup = json.loads(run["setup.json"])
            setup.update(keys=False, audio=True, synthetic_input="System", fixture_version=2,
                         source="guarded synthetic rear HWND", busy_annotation=busy, busy_bindings=False,
                         host_keys=ours, external_keys=held)
            run["setup.json"] = json.dumps(setup)
            run["result.json"] = json.dumps(dict(status="passed", external_keys_preserved=held,
                                                 released_keys=ours, host_keys_released=6, record_keys_released=2))
        with patch.object(Path, "read_text", lambda p, **kw: files[p.parent.name][p.name]), redirect_stdout(StringIO()):
            with self.assertRaisesRegex(AssertionError, "reference timing profile mismatch"):
                host.review(stamps[4:], stamps[:4], write=False)
            files[stamps[0]]["result.json"] = files[stamps[4]]["result.json"]
            with self.assertRaisesRegex(AssertionError, "restore the exact key allocation"):
                host.review(stamps[4:], stamps[:4], write=False)

    def test_absolute_host_limit_and_unpaired_or_copied_screens(self):
        stamps = [f"20261223T12100{i}.0000000Z" for i in range(4)]
        files = {stamp: host_files(i, (96, 120)[i % 2]) for i, stamp in enumerate(stamps)}
        with patch.object(Path, "read_text", lambda p, **kw: files[p.parent.name][p.name]), redirect_stdout(StringIO()):
            with self.assertRaisesRegex(AssertionError, "complete 96/120"):
                host.review(stamps[::2], write=False)
            files[stamps[2]] = files[stamps[0]]
            with self.assertRaisesRegex(AssertionError, "repeated input"):
                host.review(stamps, write=False)
            files[stamps[2]] = host_files(2, 96, 751)
            with self.assertRaisesRegex(AssertionError, "overall"):
                host.review(stamps, write=False)


if __name__ == "__main__":
    unittest.main()
