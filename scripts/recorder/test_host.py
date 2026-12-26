"""In-memory boundary tests for the synthetic host decoder."""
from pathlib import Path
import runpy
import unittest

import numpy as np
import raw
import tone_segments
import visible
from packet_sync import segment_report
from check_result import reason
from option_checks import check_options
from verify import FINAL, field_levels, pause_boundaries

review = runpy.run_path(str(Path(__file__).with_name("host-output.py")))
confirm_sequence = review["confirm_sequence"]
marker = review["marker"]
seek_frames = review["seek_frames"]
interaction_proof = review["interaction_proof"]
theme_pixels = review["theme_pixels"]
check_gain = review["check_gain"]


class HostEvidence(unittest.TestCase):
    def test_failed_graphics_readiness_needs_immediate_silent_retry(self):
        setup = dict(device_proof=True, dpi=96, language="en", audio=False, fps=60)
        rejection = dict(step="device-rejection", prepare_ms=5080, start_ms=4700,
                         retry=True, timer=True, retired=True, exports=0)
        valid = [dict(step="ready"), rejection, dict(step="started"),
                 dict(step="device-retry", feedback_cleared=True), dict(step="preview"), dict(step="saved")]
        interaction_proof(setup, valid)
        for bad in [valid[1:], valid + [valid[2]], valid + [dict(step="audio-toggle")],
                    valid[:3]+[dict(step="device-retry", feedback_cleared=False)]+valid[4:],
                    valid[:1]+[valid[2], valid[1]]+valid[3:]]:
            with self.assertRaises(AssertionError):
                interaction_proof(setup, bad)
        for field, value in [("retry", False), ("timer", False), ("retired", 1), ("exports", 1),
                             ("prepare_ms", 4999), ("prepare_ms", 8500), ("start_ms", 5080)]:
            with self.subTest(field=field), self.assertRaises(AssertionError):
                interaction_proof(setup, [valid[0], {**rejection, field: value}] + valid[2:])
        for bad in [dict(device_proof=False), dict(audio=True), dict(fps=30), dict(dpi=144)]:
            with self.assertRaises(AssertionError):
                interaction_proof({**setup, **bad}, valid)

    def test_access_denial_timeout_and_interruption_belong_to_one_retry(self):
        setup = dict(audio_proof=True, scene_proof=True, audio=True, synthetic_input="Mixed")
        rows = [
            dict(step="audio-toggle", checked=4, selected=["record-silent"]),
            dict(step="audio-rejection", source="Microphone", access_denied=True, timeout_ms=5070,
                 retry_source_required=True, retired=True),
            dict(step="audio-selection", selected="Mixed", initial="Silent"),
            dict(step="started"), dict(step="preview"),
            dict(step="audio-interruption", source="Microphone", cause="disconnected", save_enabled=True),
        ]
        interaction_proof(setup, rows)
        for edits in [dict(checked=3), dict(selected=["record-mic"])]:
            with self.assertRaises(AssertionError):
                interaction_proof(setup, [dict(rows[0], **edits)] + rows[1:])
        for edits in [dict(retired=False), dict(retry_source_required=False), dict(timeout_ms=4999),
                      dict(timeout_ms=8501), dict(access_denied=False)]:
            with self.assertRaises(AssertionError):
                interaction_proof(setup, [rows[0], dict(rows[1], **edits)] + rows[2:])
        for edits in [dict(source="System"), dict(cause="busy"), dict(save_enabled=False)]:
            with self.assertRaises(AssertionError):
                interaction_proof(setup, rows[:-1] + [dict(rows[-1], **edits)])
        for damaged in (rows[:-1], rows + rows[-1:], rows[:-2] + rows[-2:][::-1]):
            with self.assertRaises(AssertionError):
                interaction_proof(setup, damaged)
        with self.assertRaises(AssertionError):
            interaction_proof(dict(setup, audio_proof=False), rows)

    def test_rectangular_video_keeps_the_cutout_and_the_unselected_corner(self):
        from shape_checks import check_frame
        image = np.full((360, 640, 3), (51, 85, 170), np.uint8)
        image[66:154, 152:256] = [255, 0, 0]
        check_frame(image)
        for y, x in [(94, 190), (307, 555)]:
            changed = image.copy()
            changed[y, x] = 0
            with self.assertRaises(AssertionError):
                check_frame(changed)

    def test_restored_shape_checks_alpha_hole_and_both_ink_layers(self):
        from shape_checks import check_restored
        image = np.full((360, 640, 4), [51, 85, 170, 255], np.uint8)
        image[66:154, 152:256, :3] = [255, 0, 0]
        image[249:258, 38:133, :3] = [217, 71, 43]
        # Clip by the scan line's right edge. Use paired non-opaque edge
        # samples so both weighted area and half-coverage remain deterministic.
        for y in range(360):
            end = round(640 - (y+.5)*16/9)
            image[y, end:] = 0
            image[y, end-1, 3] = 228
            image[y, end, 3] = 27
        for y in range(56):
            end = round(64 - (y+.5)*8/7)
            image[84+y, 180:180+end] = 0
        self.assertEqual(check_restored(image)["area_pixels"], 113408)
        for y, x in [(100, 190), (270, 560), (253, 72), (184, 111)]:
            bad = image.copy()
            bad[y, x] = [130, 23, 164, 255]
            with self.assertRaises(AssertionError):
                check_restored(bad)
        bad = image.copy()
        bad[300, 510, 0] = 1
        with self.assertRaises(AssertionError):
            check_restored(bad)

    def test_external_bindings_are_kept_separate_from_registered_keys(self):
        from quit_checks import check_bindings

        for busy, ours, other in [(False, [32, 49, 65, 83, 84, 88], []),
                                  (True, [32, 83, 84, 88, 118], [49, 65])]:
            setup = dict(busy_bindings=busy, host_keys=ours, external_keys=other, shaped=True)
            status = dict(released_keys=ours, external_keys_preserved=other,
                          host_keys_released=len(ours), record_keys_released=2)
            self.assertEqual(check_bindings(setup, status), len(ours))
            for change in [dict(released_keys=ours[::-1]), dict(host_keys_released=4),
                           dict(external_keys_preserved=[49]), dict(record_keys_released=1)]:
                with self.assertRaises(AssertionError):
                    check_bindings(setup, status | change)
            with self.assertRaises(AssertionError):
                check_bindings(setup | dict(busy_bindings=not busy), status)
        with self.assertRaises(AssertionError):
            check_bindings(setup | dict(shaped=False), status)
        with self.assertRaises(AssertionError):
            check_bindings({}, status)

    def test_timing_allows_only_the_controlled_annotation_conflict(self):
        from quit_checks import check_bindings

        ours = [32, 49, 83, 84, 88, 118]
        setup = dict(busy_bindings=False, busy_annotation=True, host_keys=ours, external_keys=[65],
                     timing_matrix=True, audio=True, synthetic_input="System", keys=False, scene_proof=False,
                     fixture_version=2, source="guarded synthetic rear HWND")
        status = dict(released_keys=ours, external_keys_preserved=[65], host_keys_released=6,
                      record_keys_released=2)
        for count in (4, 40):
            run = setup | dict(cycles=count)
            self.assertEqual(check_bindings(run, status), 6)
            for wrong in (dict(cycles=8), dict(timing_matrix=False), dict(audio=False), dict(keys=True),
                          dict(synthetic_input="Mixed"), dict(source="other"), dict(scene_proof=True),
                          dict(fixture_version=1), dict(external_keys=[49])):
                with self.assertRaises(AssertionError):
                    check_bindings(run | wrong, status)

    def test_preview_conflict_preserves_exactly_the_preexisting_chords(self):
        from quit_checks import check_bindings

        for two, ours, other in ((False, [32, 49, 83, 84, 88, 118], [65]),
                                 (True, [32, 83, 84, 88, 118], [49, 65])):
            setup = dict(busy_bindings=two, busy_annotation=not two, host_keys=ours,
                         external_keys=other, slow_preview=True)
            status = dict(released_keys=ours, external_keys_preserved=other,
                          host_keys_released=len(ours), record_keys_released=2)
            self.assertEqual(check_bindings(setup, status), len(ours))
            for wrong in (dict(busy_annotation=two), dict(busy_annotation=1), dict(slow_preview=False),
                          dict(host_keys=ours+[65]), dict(external_keys=[])):
                with self.assertRaises(AssertionError):
                    check_bindings(setup | wrong, status)
            with self.assertRaises(AssertionError):
                check_bindings(setup, status | dict(external_keys_preserved=[]))
            if not two:
                for mode in ("Retry", "Direct"):
                    held = setup | dict(slow_preview=False, preview_lock=mode, keys=True, export_lock=True)
                    self.assertEqual(check_bindings(held, status), 6)
                    with self.assertRaises(AssertionError):
                        check_bindings(held | dict(export_lock=False), status)

    def test_guarded_quit_keeps_the_session_then_releases_the_owner_and_worker(self):
        from copy import deepcopy
        from quit_checks import check_quit

        digest = "DA" * 32
        status = dict(status="passed", host_keys_released=6, record_keys_released=2)
        owner = dict(pid=15, handles=720, threads=26, visible=1, windows=9,
                     gpu_instances=1, gpu_bytes=32000, engines=8)
        gone = dict(pid=15, handles=0, windows=0, code=0, gpu_instances=0, engines=0, gpu_bytes=None)
        helper = dict(exited=True, window=False, code=0)
        for phase, cancel in (("Recording", False), ("Playing", False), ("Export", False), ("Export", True)):
            worker = phase == "Recording"
            gif = phase == "Export" and not cancel
            setup = dict(quit_during=phase, cancel_gif="Encoding" if cancel else "None",
                         gif=gif, close_encoding=cancel, source="guarded synthetic rear HWND",
                         fixture_version=2, profile="3" * 32, sha256="1B" * 32, abort_host="None",
                         cycles=0, edited=False, speed="1x", sound="Original", language="zh")
            active = dict(step="active", phase=phase, owner=owner, worker=dict(owner, pid=16) if worker else None,
                          profile=setup["profile"], sha256=setup["sha256"])
            blocked = dict(step="blocked", phase=phase, pid=15, language="zh", active_before=2, active_after=3,
                           notice_ms=42, notice_passive=True, clip_held=True, stage_held=phase == "Export",
                           tray=True, cancel=cancel, surfaces={name: dict(affinity=17, dpi=96, overlap=7)
                               for name in ("owner", "preserved", "panel", "notice")})
            seal = dict(step="sealed", pid=15, digest="00" * 32 if gif else digest, bytes=1024)
            ready = dict(step="ready", owner=dict(owner, visible=0), worker_exit=0 if worker else None,
                         digest=digest, clip_retired=True, tray=True)
            exited = dict(step="exit", owner=gone, worker=dict(gone, pid=16) if worker else None,
                          processes=0, threads=0, shell_retired=True, icon_status=-1, exit_ms=290,
                          host_keys=6, record_keys=2, digest=digest)
            events = [dict(step=s) for s in ("started", "preview", "playback")]
            events.append(dict(helper, step="save-cancel"))
            if cancel:
                events.extend([dict(helper, step="cancel-gif-Encoding"), dict(step="cancel-gif")])
            events.extend([dict(helper, step="save"), dict(step="saved")])
            pos = 1 if worker else 2 if phase == "Playing" else 5
            events.insert(pos, dict(step="quit-blocked", pid=15, phase=phase))
            rows = [active, blocked, seal] if worker else [seal, active, blocked]
            rows.extend([ready, dict(exited, check_ms=6), dict(exited, check_ms=169)])
            self.assertEqual(check_quit(setup, status, rows, events, digest)["phase"], phase)
            if phase == "Recording":
                self.assertIs(check_quit(setup, status, rows, events, digest)["protected"], True)
                for name in blocked["surfaces"]:
                    leaking = deepcopy(rows)
                    leaking[1]["surfaces"][name]["affinity"] = 0
                    self.assertIs(check_quit(setup, status, leaking, events, digest)["protected"], False)
            # Another PID, late refusal, leaked source, partial file or a stale
            # second sample must independently invalidate a nominal clean exit.
            for index, changes in [(rows.index(blocked), dict(clip_held=False)),
                                   (rows.index(blocked), dict(stage_held=phase != "Export")),
                                   (rows.index(blocked), dict(active_after=1)),
                                   (rows.index(active), dict(owner=dict(owner, pid=22))),
                                   (3, dict(clip_retired=False)), (3, dict(digest="11" * 32)),
                                   (4, dict(host_keys=5)), (5, dict(processes=1)), (5, dict(threads=2)),
                                   (5, dict(check_ms=7)), (5, dict(icon_status=0)),
                                   (5, dict(owner=dict(gone, handles=1))), (5, dict(owner=dict(gone, code=1))),
                                   (5, dict(owner=dict(gone, gpu_instances=1))),
                                   (5, dict(worker=None if worker else gone))]:
                bad = deepcopy(rows)
                bad[index].update(changes)
                with self.assertRaisesRegex(AssertionError, "quit"):
                    check_quit(setup, status, bad, events, digest)
            for wrong in (events[::-1], events[:pos] + events[pos+1:]):
                with self.assertRaisesRegex(AssertionError, "quit"):
                    check_quit(setup, status, rows, wrong, digest)

    def test_recording_does_not_add_to_image_history(self):
        validate = review["check_recording_history"]
        digest = "AF" * 32
        before = dict(step="before", observations=4, origins=0, files=0, same_host=True,
                      retired=True, clipboard=False, sha256=None)
        after = dict(before, step="after", files=1, sha256=digest)
        validate([before, after], digest)
        for pair in ([before], [after, before], [before, after, after], [before, dict(after, files=2)],
                     [before, dict(after, origins=1)], [dict(before, observations=3), after],
                     [before, dict(after, same_host=False)], [dict(before, retired=False), after],
                     [dict(before, clipboard=True), after], [before, dict(after, sha256="0" * 64)]):
            with self.assertRaisesRegex(AssertionError, "image history"):
                validate(pair, digest)

    def test_clean_ink_reaches_the_last_admitted_slot_on_commit_or_escape(self):
        from copy import deepcopy
        from fractions import Fraction
        from ink_checks import check_ink
        for fps in (30, 60):
            for mode in ("Cancel", "Commit"):
                setup = dict(ink_probe=mode, scene_proof=True, input_probe=True, keys=True, fixture_version=2,
                             speed="1x", sound="Original", gif=False, edited=False, fps=fps, dpi=120)
                initial = dict(step="ink-resume", pid=9, session=1, request=4, revision=8, dpi=120,
                               stroke_bins=[107, 105, 106, 106], outside=0, text=False, text_pixels=0, text_span=0)
                tail = dict(initial, step="ink-tail", request=8, revision=16)
                slot = dict(step="ink-slot", pid=9, request=9, frames=fps+1, fps=fps, marker=1204,
                            fresh=60_130_000, source=60_220_000, sealed=61_360_000, pts=10_000_000)
                clock = dict(step="ink-clock", frequency=1_000_000, trigger=6_000_000, preview=6_190_000)
                preview = dict(step="ink-preview", last_ms=1000, frames=fps+1)
                events = [initial, tail, slot, clock, preview]
                if mode == "Commit":
                    tail.update(text=True, text_pixels=400, text_span=99)
                else:
                    events.append(dict(step="ink-cancel-text", field_closed=True, keys_live=True))

                def inspect(rows):
                    return check_ink(setup, rows, [0]*fps+[1204], 1204, 90_000, Fraction(1, 90_000))

                self.assertEqual(inspect(events)["source_after_grant_ms"], 9)
                protected = deepcopy(events)
                protected[0]["switches"] = [2, 1, 1]
                protected[1]["switches"] = [4, 2, 2]
                self.assertEqual(inspect(protected)["switches"], [[2, 1, 1], [4, 2, 2]])
                if mode == "Commit":
                    denied = deepcopy(protected)
                    denied[1] = dict(step="ink-denied", pid=9, request=7, switches=[4, 2, 2])
                    denied[2].update(interrupted=True, fresh=30_000_000, source=40_000_000)
                    setup.update(switch_proof=True, reject_switch=True, finish_paused=True)
                    self.assertEqual(inspect(denied)["held_ms"], 2000)
                    for i, key, value in [(2, "source", 60_000_000), (2, "marker", 1203),
                                          (2, "interrupted", False), (1, "request", 8)]:
                        invalid = deepcopy(denied)
                        invalid[i][key] = value
                        with self.assertRaises(AssertionError):
                            inspect(invalid)
                    with self.assertRaises(AssertionError):
                        inspect(denied + [tail])
                    setup.update(switch_proof=False, reject_switch=False, finish_paused=False)
                for counts in ([3, 2, 2], [4, 2, 0], [4, 1, 5]):
                    protected[1]["switches"] = counts
                    with self.assertRaisesRegex(AssertionError, "window transition counts"):
                        inspect(protected)
                wrong_ink = 0 if mode == "Commit" else 500
                for i, key, value in [(1, "request", 7), (1, "revision", 3), (1, "pid", 6),
                                      (0, "outside", 8), (0, "text_pixels", 9), (1, "text", mode != "Commit"),
                                      (1, "stroke_bins", [100, 100, 100, 100]), (1, "text_pixels", wrong_ink),
                                      (2, "frames", 25), (2, "pts", 10_333_333),
                                      (2, "marker", 1203), (2, "source", 59_999_999), (3, "trigger", 6_114_598),
                                      (4, "last_ms", 983)]:
                    invalid = deepcopy(events)
                    invalid[i][key] = value
                    with self.assertRaises(AssertionError):
                        inspect(invalid)
                with self.assertRaises(AssertionError):
                    inspect(events[:-1])
                with self.assertRaises(AssertionError):
                    inspect(events + [slot])

    def test_option_groups_retain_position_and_ignore_a_repeat_at_the_timer(self):
        from copy import deepcopy
        spec = [("record-timer", ["delay-3", "delay-5", "delay-10"]),
                ("record-video", ["record-30", "record-60", "record-standard", "record-high"]),
                ("record-audio", ["record-silent", "record-system", "record-mic", "record-mixed"])]
        for dpi in (96, 120):
            def scaled(value):
                return round(value*dpi/96)

            menus = []
            for name, labels in spec:
                delay = name == "record-timer"
                left = 260 if delay else 144
                choices = [dict(id=label, left=scaled(left+i*(120 if delay else 116)), top=scaled(14),
                                height=scaled(32), width=scaled(112 if delay else 116))
                           for i, label in enumerate(labels)]
                menus.append(dict(entry=name, trigger=scaled(455), back_right=scaled(107),
                                  width=scaled(620), height=scaled(60), double=delay,
                                  limit_ms=500 if delay else 0, repeat_ms=75 if delay else 0,
                                  restored=True, buttons=choices))
            check_options(dpi, menus)
            preflight = [dict(step="record-menu", **menu) for menu in menus]
            initial = dict(step="video-selection", selected=["record-30", "record-high"])
            preflight.insert(1, initial)
            preflight.append(dict(step="audio-toggle", checked=4, selected=["record-silent"]))
            locked = [dict(step="recording-options", phase=p, mutable=[]) for p in ("running", "paused")]
            setup = dict(options_probe=True, scene_proof=True, check_locks=True, dpi=dpi, fps=60)
            interaction_proof(setup, preflight + locked)
            order = ("record-audio", "record-video", "record-drawing", "record-timer",
                     "record-back", "delay-3", "delay-5", "delay-3")
            keys = [dict(step="option-focus", id=name, back=i == 7) for i, name in enumerate(order)]
            keyboard = dict(setup, option_keys=True)
            interaction_proof(keyboard, preflight + keys + locked)
            with self.assertRaisesRegex(AssertionError, "focus order"):
                interaction_proof(keyboard, preflight + keys[:-1] + locked)
            keys[-1]["back"] = False
            with self.assertRaisesRegex(AssertionError, "focus order"):
                interaction_proof(keyboard, preflight + keys + locked)
            for mode, expected in [("Mixed", "record-mixed"), ("System", "record-system"),
                                   ("Microphone", "record-mic")]:
                source = dict(setup, audio=True, synthetic_input=mode)
                configured = dict(step="audio-selection", selected=mode, initial="Silent")
                toggled = dict(step="audio-toggle", checked=4, selected=[expected])
                interaction_proof(source, preflight + [configured, toggled] + locked)
                with self.assertRaisesRegex(AssertionError, "audio selection state"):
                    interaction_proof(source, preflight + [configured] + locked)
                toggled["selected"].append("record-silent")
                with self.assertRaisesRegex(AssertionError, "audio selection state"):
                    interaction_proof(source, preflight + [configured, toggled] + locked)
            standard = [initial, dict(step="video-selection", selected=["record-30", "record-standard"]),
                        dict(step="video-selection", selected=["record-60", "record-standard"])]
            setup.update(standard=True)
            interaction_proof(setup, preflight + standard + locked)
            with self.assertRaisesRegex(AssertionError, "quality selection"):
                interaction_proof(setup, preflight + standard[1:] + locked)
            with self.assertRaisesRegex(AssertionError, "quality selection"):
                interaction_proof(setup, preflight + standard + [initial] + locked)
            with self.assertRaisesRegex(AssertionError, "options not locked"):
                interaction_proof(setup, preflight + standard)
            for key, value in [("double", False), ("trigger", 60), ("restored", False),
                               ("repeat_ms", 500), ("limit_ms", 60)]:
                invalid = deepcopy(menus)
                invalid[0][key] = value
                with self.assertRaises(AssertionError):
                    check_options(dpi, invalid)
            for key, value in [("left", 10), ("height", 10), ("width", 30), ("top", 50)]:
                invalid = deepcopy(menus)
                invalid[2]["buttons"][-1][key] = value
                with self.assertRaises(AssertionError):
                    check_options(dpi, invalid)

    def test_pause_phase_cancellation_is_separate_from_missing_or_changed_audio(self):
        # Two equal-gain synthetic tones restart 800 ms into the first
        # second.  The phases alone make the old one-second ratio < .7.
        fps = 30
        ids = np.arange(42)*7
        ids[24:] += 240
        time = np.arange(42*1600)/48000
        after = time >= .8
        one = .04*np.sin(2*np.pi*440*time + after*np.pi)
        two = .04*np.sin(2*np.pi*660*time + after*1.08)
        stereo = np.column_stack([one+two]*2)
        result = tone_segments.segment_check(stereo, ids, fps)
        self.assertEqual(result["split_frame"], 24)
        self.assertLess(max(result["first_second_ratios"]), .7)
        self.assertEqual([s["windows"] for s in result["segments"]], [6, 4])
        for begin in (4800, 43200):
            region = slice(begin, begin+4800)
            for replacement in (one, two, one+.5*two, one+.04*np.sin(2*np.pi*680*time)):
                changed = stereo.copy()
                changed[region, 1] = replacement[region]
                with self.assertRaisesRegex(AssertionError, "unbalanced"):
                    tone_segments.segment_check(changed, ids, fps)
        with self.assertRaisesRegex(AssertionError, "phase boundary"):
            tone_segments.segment_check(stereo, np.arange(42)*7, fps)

    def test_cli_errors_preserve_invariant_names_and_omit_paths(self):
        self.assertEqual(reason(AssertionError("moving background inconsistency")),
                         "moving background inconsistency")
        for label in (r"Z:\demo\example.png", "/fixture/example.mp4", "line\nembedded"):
            self.assertEqual(reason(AssertionError(label)), "AssertionError")
            self.assertEqual(reason(FileNotFoundError(label)), "FileNotFoundError")

    def test_raw_reader_attributes_a_mixed_bottom_row_without_passing_the_frame(self):
        ids = np.arange(134501, 134801, 3)
        cells = field_levels(ids)*12
        metrics, rows = raw.rows(ids, cells)
        self.assertEqual(rows, [])
        self.assertTrue(metrics["within_thresholds"])
        cells[7, -60:] = field_levels([ids[7]-2])[0, -60:]*12
        metrics, rows = raw.rows(ids, cells)
        self.assertFalse(metrics["within_thresholds"])
        self.assertEqual(metrics["previous_last_row"], 1)
        self.assertEqual(metrics["other_than_prior"], 1)
        self.assertEqual(rows[0]["lag"], [0]*7 + [2]*3)
        self.assertEqual(rows[0]["residual"], [0]*10)

    def test_raw_observer_format_is_strict_and_checks_freshness(self):
        ids = np.arange(0, 2400, 3)
        cells = field_levels(ids)*12
        log = ["mode Raw", "samples 800 37785600"]
        log.extend(f"raw {1+150000*i} {frame} " + "".join(f"{v:03X}" for v in cells[i])
                   for i, frame in enumerate(ids))
        log.append("passed release")
        observed, sums, rate = raw.capture(log)
        self.assertTrue(np.array_equal(observed, ids))
        self.assertTrue(np.array_equal(sums, cells))
        self.assertGreater(rate, 60)
        for i, replacement in [(1, "samples 799 37785600"), (2, log[2][:-1]), (80, log[2])]:
            damaged = log.copy()
            damaged[i] = replacement
            with self.assertRaises(AssertionError):
                raw.capture(damaged)

    def test_recorded_pauses_are_measured_independently_of_the_controller(self):
        for n, length in ((2, 75), (6, 6000)):
            frame = np.arange(n*length)
            ids = (262040+frame*10//3+frame//length*72) % (1 << 18)
            ids[ids >= FINAL-1] = 0
            ids[-1] = FINAL
            active = pause_boundaries(ids, n == 6)
            self.assertEqual([a["start"] for a in active], list(range(0, n*length, length)))
            self.assertEqual([a["hz"] for a in active], [60.] * n)
            self.assertTrue(all(375 <= a["preceding_gap_ms"] <= 380 for a in active[1:]))
            for start, shift in ((length, -72), (13, 72)):
                broken = ids.copy()
                broken[start:-1] = (broken[start:-1] + shift) % (1 << 18)
                with self.assertRaisesRegex(AssertionError, "pause count"):
                    pause_boundaries(broken, n == 6)
            with self.assertRaisesRegex(AssertionError, "active segment length"):
                pause_boundaries(ids[14:], n == 6)
            slow = ids.copy()
            slow[1:length:2] = slow[:length-1:2]
            with self.assertRaisesRegex(AssertionError, "slow active segment"):
                pause_boundaries(slow, n == 6)

    def test_pulse_on_first_resumed_frame_belongs_to_next_segment(self):
        active = [dict(start=0, end=6001), dict(start=6001, end=12000)]
        events = [dict(video_frame=i, delta_ms=2, uncertainty_ms=.05) for i in range(1, 12000, 120)]
        events[50].update(delta_ms=-7)
        result = segment_report(events, active)
        self.assertEqual([row["events"] for row in result], [50, 50])
        self.assertEqual(result[1]["first_ms"], -7)
        self.assertEqual(result[1]["peak_upper_ms"], 7.05)
        with self.assertRaisesRegex(AssertionError, "segment event count"):
            segment_report(events[:-4], active)
        with self.assertRaisesRegex(AssertionError, "events outside"):
            segment_report(events + [dict(video_frame=12000)], active)

    def test_media_absence_preserves_selection_and_retries_on_the_same_startup(self):
        def modules(phase):
            loaded = phase in ("retry", "retired")
            return dict(step="media-modules", phase=phase, platform=loaded, streams=loaded)

        setup = dict(missing_media=True, media_modules="Lazy")
        events = [modules("startup"), modules("selected"), modules("missing"),
                  dict(step="missing-media", notice=True, released=True, preserved=True, published=False,
                       left=340, top=24, width=320, height=42, client_width=1000, client_height=800,
                       picture=False, affinity=17),
                  modules("retry"), dict(step="ready"), dict(step="saved"), modules("retired")]
        def baseline(platform):
            states = [platform, False]
            trial = dict(before=[True, False], missing_error=126, released=True, after=states)
            return dict(startup=[False, False], settled=states, trials=[trial.copy() for _ in range(3)])
        reference = baseline(False)
        interaction_proof(setup, events, reference)
        # Physical 96 DPI case from the original clipped English notice.
        scene = dict(setup, feedback_geometry=True, dpi=96)
        original = dict(events[3], left=709, top=24, width=502, height=41, client_width=1920, client_height=1080,
                        gap=8, label=dict(left=656, top=12, width=91, height=28))
        def check(message, config=scene):
            return interaction_proof(config, events[:3]+[message]+events[4:], reference)
        with self.assertRaisesRegex(AssertionError, "feedback overlap"):
            check(original)
        with self.assertRaisesRegex(AssertionError, "dimension evidence"):
            check(events[3])
        check(dict(original, left=755))
        check(dict(original, left=757, gap=10), dict(scene, dpi=120))
        check(dict(original, top=48))
        for changes in (dict(left=754), dict(top=47), dict(left=755, gap=1),
                        dict(label={}), dict(label=dict(original["label"],height=0)),
                        dict(left=755.5), dict(left=755, client_width=800)):
            with self.assertRaises(AssertionError):
                check(dict(original, **changes))
        retained = list(events)
        retained[2] = {**events[2], "platform": True}
        interaction_proof(setup, retained, baseline(True))
        with self.assertRaisesRegex(AssertionError, "media module lifecycle"):
            interaction_proof(setup, events, baseline(True))
        with self.assertRaisesRegex(AssertionError, "unclean module baseline"):
            interaction_proof(setup, events)
        for key, value in (("before", [True, True]), ("missing_error", 5), ("released", False),
                           ("after", [True, False])):
            damaged = baseline(False)
            damaged["trials"][1][key] = value
            with self.assertRaisesRegex(AssertionError, "release reference"):
                interaction_proof(setup, events, damaged)
        for i, key, value in [(0, "platform", True), (1, "streams", True), (2, "platform", True),
                              (3, "notice", False), (3, "preserved", False), (3, "published", True),
                              (3, "left", 690), (3, "picture", True), (4, "streams", False)]:
            changed = list(events)
            changed[i] = {**changed[i], key: value}
            with self.assertRaises(AssertionError):
                interaction_proof(setup, changed, reference)
        with self.assertRaisesRegex(AssertionError, "media module lifecycle"):
            interaction_proof(setup, events[:-1], reference)

    def test_media_modules_are_observed_in_one_ordinary_session(self):
        for mode in ("Lazy", "Linked"):
            events = [dict(step="media-modules", phase=phase, platform=loaded, streams=loaded)
                      for phase, loaded in (("startup", mode == "Linked"), ("selected", mode == "Linked"),
                                            ("ready", True), ("retired", True))]
            events[3:3] = [dict(step="ready"), dict(step="saved")]
            interaction_proof({"media_modules": mode}, events)
            for index in (0, 1, 2, 5):
                corrupt = list(events)
                corrupt[index] = {**events[index], "streams": not events[index]["streams"]}
                with self.assertRaisesRegex(AssertionError, "media module lifecycle"):
                    interaction_proof({"media_modules": mode}, corrupt)
            with self.assertRaisesRegex(AssertionError, "media module lifecycle"):
                interaction_proof({"media_modules": mode}, events[:-2]+list(reversed(events[-2:])))

    def test_moving_field_uses_the_card_number_and_all_twenty_columns(self):
        identities = [0, 82065, 262142, 262143]
        reference = []
        for identity in identities:
            row = []
            for i in range(200):
                seed = (identity * 374761393 + i * 668265263) % 2**32
                seed = ((seed ^ (seed >> 13)) * 1274126177) % 2**32
                row.append(38 + 60*((seed ^ (seed >> 16)) >> 30))
            reference.append(row)
        self.assertEqual(field_levels(identities).tolist(), reference)

    @staticmethod
    def observations(fps=60):
        sequence = [(262128 + i*3) % (1 << 18) for i in range(fps*3)]
        flashes = [int(fps <= i < fps+fps//6) for i in range(len(sequence))]
        initial = 1_000_000_000
        points = []
        for i, identity in enumerate(sequence):
            actual = initial-500_000 if not i else initial+int(i*10_000_000/fps)
            points.append(dict(id=identity, frame=actual, read=actual+10_000, flash=flashes[i]))
        record = dict(points=points, frequency=10_000_000, samples=len(points), before=initial,
                      after=initial+50_000, end=initial+30_500_000)
        return record, sequence, flashes

    def test_visible_clock_pairs_with_a_file_pulse_without_claiming_playback_sound(self):
        for fps in (30, 60):
            record, ids, flashes = self.observations(fps)
            for audio in (None, [(48012, 4)]):
                result = visible.align(record, ids, flashes, fps, audio)
                self.assertAlmostEqual(result["speed"], 1, places=5)
                self.assertEqual(result["rate_hz"], fps)
                self.assertEqual(result["review"], [])
                self.assertEqual(len(result["events"]), 1)
                edge = result["events"][0]
                if audio:
                    self.assertAlmostEqual(edge["relative_delta_ms"], -.25, places=3)
                else:
                    self.assertNotIn("sample", edge)

    @staticmethod
    def steady(seconds):
        fps = 60
        frames = (seconds+1)*fps
        sequence = [(262070+i*3+int(i >= seconds*fps)*250) % (1 << 18) for i in range(frames)]
        flashes = [int(i//fps % 2 and i % fps < 10) for i in range(frames)]
        audio = [(s*48000+48, 4) for s in range(1, seconds, 2)]
        base = 2_000_000_000
        points = []
        for i, identity in enumerate(sequence):
            tick = base + (i*10_000_000//fps if i else -300_000)
            points.append(dict(frame=tick, read=tick+30_000, id=identity, flash=flashes[i]))
        window = dict(points=points, samples=len(points), frequency=10_000_000, before=base,
                      after=base+40000, end=base+(seconds+1)*10_000_000)
        return window, sequence, flashes, fps, audio, seconds

    def test_continuous_window_tracks_pairs_and_signed_drift_on_both_budgets(self):
        for seconds in (12, 600):
            args = self.steady(seconds)
            result = visible.align(*args)
            self.assertEqual(result["review"], [])
            self.assertEqual(result["continuous"]["paired"], seconds//2)
            self.assertAlmostEqual(result["continuous"]["drift_ms"], 0)
            self.assertAlmostEqual(result["continuous"]["first_ms"], -1, places=3)
            with self.assertRaisesRegex(AssertionError, "visible sample count"):
                visible.align({**args[0], "samples": 196609}, *args[1:])

    def test_continuous_window_detects_missed_events_and_drift(self):
        args = self.steady(12)
        args[0]["points"] = [p for i, p in enumerate(args[0]["points"]) if not 180 <= i < 190]
        with self.assertRaisesRegex(AssertionError, "incomplete continuous"):
            visible.align(*args)
        args = self.steady(12)
        args[4].insert(1, (96000, 4))
        with self.assertRaisesRegex(AssertionError, "missing or reused"):
            visible.align(*args)
        args = self.steady(12)
        args[4][-1] = (11*48000 + 1200, 4)
        self.assertEqual(visible.align(*args)["review"], ["flash_to_file_drift_over_20ms"])
        args = self.steady(12)
        args[4].pop(1)
        with self.assertRaisesRegex(AssertionError, "unpaired sound event"):
            visible.align(*args)

    def test_visual_clock_detects_wrong_identity_missing_flash_and_impossible_arrival(self):
        for key, invalid in (("id", 131072), ("flash", 1), ("read", 1), ("frame", 1)):
            record, ids, flashes = self.observations()
            record["points"][30][key] = invalid
            with self.assertRaises(AssertionError):
                visible.align(record, ids, flashes, 60, None)
        record, ids, flashes = self.observations()
        with self.assertRaisesRegex(AssertionError, "sound pulse"):
            visible.align(record, ids, flashes, 60, [])
        record["points"] = [row for row in record["points"] if not row["flash"]]
        with self.assertRaisesRegex(AssertionError, "missing visible flash"):
            visible.align(record, ids, flashes, 60, None)

    def test_visible_clock_keeps_delivery_timing_and_frame_drops_separate(self):
        record, ids, flashes = self.observations()
        record["points"] = record["points"][::2] + [record["points"][-1]]
        record["points"][-1]["read"] += 900_000
        report = visible.align(record, ids, flashes, 60, None)
        self.assertEqual(report["review"], ["fewer_than_90_percent_visible"])
        self.assertGreater(report["max_cpu_minus_frame_ms"], 90)
        record["points"][-1]["frame"] += 700_000
        report = visible.align(record, ids, flashes, 60, [(44500, 3)])
        self.assertIn("frame_residual_over_50ms", report["review"])
        self.assertIn("last_frame_residual_over_20ms", report["review"])
        self.assertIn("flash_to_file_pulse_over_50ms", report["review"])

    def test_surface_clock_can_lead_cpu_readback_without_losing_signed_offset(self):
        record, ids, flashes = self.observations()
        for row in record["points"]:
            row["read"] = row["frame"]-120_000
        report = visible.align(record, ids, flashes, 60, None)
        self.assertEqual(report["review"], [])
        self.assertEqual(report["min_cpu_minus_frame_ms"], -12)
        self.assertEqual(report["max_cpu_minus_frame_ms"], -12)
        self.assertAlmostEqual(report["last_cpu_residual_ms"], report["last_residual_ms"])

    def test_matrix_comparison_keeps_the_tail_and_the_paired_delta_separate(self):
        compare = runpy.run_path(str(Path(__file__).with_name("compare.py")))["statistics"]
        before = [dict(ms=100)] * 20
        after = [dict(ms=100)] * 18 + [dict(ms=125), dict(ms=160)]
        result = compare(before, after, "ms")
        self.assertEqual(result["median_paired_delta"], 0)
        self.assertEqual(result["p95"], [100, 125])
        self.assertEqual(result["p95_change_percent"], 25)
        with self.assertRaisesRegex(AssertionError, "paired durations"):
            compare(before, after[1:], "ms")

    def test_abrupt_retirement_requires_a_new_session_and_no_remaining_file(self):
        setup = dict(abort_host="Capture")
        first = dict(step="abrupt-retirement", phase="Capture", child_exited=True, released=True,
                     windows=False, restarted=True, published=False, elapsed_ms=250)
        ready = dict(step="ready")
        interaction_proof(setup, [ready, first, ready])
        for key in ("released", "child_exited", "windows", "published", "restarted"):
            with self.assertRaisesRegex(AssertionError, "process retirement"):
                interaction_proof(setup, [ready, {**first, key: not first[key]}, ready])
        with self.assertRaisesRegex(AssertionError, "missing disposable restart"):
            interaction_proof(setup, [ready, first])

    def test_overlong_gif_warns_before_releasing_the_dialog_and_retains_the_edit(self):
        setup = dict(overlong_gif=True, gif=False, edited=False, speed="1x")
        dialog = dict(step="gif-limit-cancel", exited=True, code=0, window=False)
        note = dict(step="gif-limit", visible=True, preserved=True, published=False)
        interaction_proof(setup, [dialog, note])
        for event in ({**note, "visible": False}, {**note, "published": True}, {**note, "preserved": False}):
            with self.assertRaisesRegex(AssertionError, "GIF limit"):
                interaction_proof(setup, [dialog, event])
        with self.assertRaisesRegex(AssertionError, "GIF limit"):
            interaction_proof(setup, [{**dialog, "window": True}, note])

    def test_unicode_shell_name_must_survive_format_change(self):
        setup = dict(unicode_name=True, gif=True)
        change = dict(step="unicode-output", extension="gif", stem_length=114, exact=True)
        interaction_proof(setup, [change])
        for key, wrong in (("stem_length", 113), ("exact", False), ("extension", "mp4")):
            with self.assertRaisesRegex(AssertionError, "Unicode output name"):
                interaction_proof(setup, [{**change, key: wrong}])

    def test_wall_clock_review_detects_wrong_speed_or_stale_position(self):
        samples = [dict(index=i, before_ms=i / 90*1000, after_ms=i / 90*1000+1) for i in range(0, 120, 5)]
        samples.append(dict(index=119, before_ms=1331, after_ms=1333))
        evidence = dict(frames=120, points=samples, elapsed_ms=1333.)
        measured = review["playback_rate"](evidence, 120, 60, 1.5)
        self.assertAlmostEqual(measured["observed_rate"], 1.5)
        with self.assertRaisesRegex(AssertionError, "playback duration"):
            review["playback_rate"](evidence, 120, 60, 1.)
        rushed = [dict(index=p["index"], before_ms=p["before_ms"]*.75, after_ms=p["after_ms"]*.75)
                  for p in samples[:-1]] + [samples[-1]]
        with self.assertRaisesRegex(AssertionError, "wrong presentation speed"):
            review["playback_rate"]({**evidence, "points": rushed}, 120, 60, 1.5)
        samples[4]["index"] = 14
        with self.assertRaisesRegex(AssertionError, "playback order"):
            review["playback_rate"](evidence, 120, 60, 1.5)

    def test_single_frame_publication_requires_the_selected_image(self):
        events = [dict(step="publish-one", first=38, exclusive=39),
                  dict(step="seek", kind="publication", index=38),
                  dict(step="kept-playing", paused=True, position=10)]
        setup = dict(keep_playing=True, publish_one=True)
        interaction_proof(setup, events)
        with self.assertRaisesRegex(AssertionError, "close during playback"):
            interaction_proof(setup, events[:2])
        events[1]["index"] = 39
        with self.assertRaisesRegex(AssertionError, "unconfirmed"):
            interaction_proof(setup, events)
        events[0]["exclusive"] = 40
        with self.assertRaisesRegex(AssertionError, "single-frame output"):
            interaction_proof(setup, events)

    def test_pause_at_finish_replaces_only_the_last_active_slot(self):
        ids = np.arange(60) * 3
        ids[20:] += 300
        ids[-1] += 260
        terminal = {"paused_lower_ms": 1240, "paused_upper_ms": 1600}
        self.assertEqual(confirm_sequence(ids, ids[0], ids[-1], 60, None, terminal), 60)
        with self.assertRaisesRegex(AssertionError, "pause boundary"):
            confirm_sequence(ids, ids[0], ids[-1], 60, None)
        ids[-2] += 260
        with self.assertRaisesRegex(AssertionError, "final paused frame"):
            confirm_sequence(ids, ids[0], ids[-1], 60, None, terminal)

    def test_single_mixed_gain_and_routing_follow_selected_source(self):
        for half in (False, True):
            amplitude = .04 if half else .08
            rms = np.full(2, amplitude / np.sqrt(2))
            levels = np.array([[amplitude/2, amplitude/2], [0., 0.]])
            check_gain(rms, levels, "System", half)
            check_gain(rms, levels[::-1], "Microphone", half)
            with self.assertRaisesRegex(AssertionError, "routing"):
                check_gain(rms, levels[::-1], "System", half)
            check_gain(np.full(2, amplitude/2), np.full((2, 2), amplitude/4), "Mixed", half)

    def test_recovery_tracks_real_cross_screen_controls_and_retry_order(self):
        check = review["recovery_layout"]
        options = dict(preview_lock="Direct", dpi=96, export_lock=True, keyboard_probe=False)
        first = dict(sample="preview", dpi=96, localized=True, contained=True, focusable=True, save=True)
        compact = dict(first, sample="compact", dpi=120)
        export = dict(compact, sample="export")
        check([first, compact, export], options)
        for rows in [[], [first], [first, compact], [first, export, compact],
                     [first, dict(compact, dpi=96), export], [first, compact, export, export]]:
            with self.assertRaises(AssertionError):
                check(rows, options)
        for key in ("localized", "contained", "focusable", "save"):
            with self.assertRaises(AssertionError):
                check([dict(first, **{key:1}), compact, export], options)
        check([first, compact], dict(options, export_lock=False))
        retry = dict(options, preview_lock="Retry", keyboard_probe=True)
        keyboard = dict(sample="keyboard", tabs=1, enter=True)
        check([first, keyboard], retry)
        check([first], dict(retry, keyboard_probe=False))
        for broken in (dict(enter=False), dict(tabs=True), dict(tabs=17), dict(tabs=-1)):
            with self.assertRaises(AssertionError):
                check([first, dict(keyboard, **broken)], retry)

    def test_decode_failure_checks_live_action_and_inactive_timeline_separately(self):
        for source, scale in [(96, 1.25), (120, 1.)]:
            setup = dict(theme="light", preview_lock="Direct", dpi=source)
            h, w = round(360*scale), round(640*scale)
            canvas = np.full((h, w, 3), [252,252,254], dtype=np.uint8)
            primary = [113,84,191]
            # Misleading accent ink on the wrong side of the control strip.
            canvas[-round(123*scale):-round(94*scale), 16:110] = primary
            with self.assertRaisesRegex(AssertionError, "save action accent"):
                theme_pixels(canvas, setup, recovery=True)
            button = canvas[-round(123*scale):-round(94*scale), -round(89*scale):-round(18*scale)]
            button[:] = primary
            theme_pixels(canvas, setup, recovery=True)
            with self.assertRaisesRegex(AssertionError, "missing restored timeline"):
                theme_pixels(canvas, dict(setup, preview_lock="Retry"), recovery=True)
            canvas[-round(77*scale):-round(45*scale), 16:50] = primary
            with self.assertRaisesRegex(AssertionError, "enabled timeline"):
                theme_pixels(canvas, setup, recovery=True)
            theme_pixels(canvas, dict(setup, preview_lock="Retry"), recovery=True)
            with self.assertRaisesRegex(AssertionError, "compact recovery geometry"):
                theme_pixels(canvas, dict(setup, dpi=216-source), recovery=True)
            button[:] = [188,166,255]
            with self.assertRaisesRegex(AssertionError, "save action accent"):
                theme_pixels(canvas, dict(setup, preview_lock="Retry"), recovery=True)

    def test_system_levels_must_be_stable_across_the_controlled_view(self):
        setup = {"theme": "system"}
        scene = np.full((110, 320, 3), [252, 252, 254], dtype=np.uint8)
        scene[20:40, 100:125] = [113, 84, 191]
        theme_pixels(scene, setup)
        self.assertEqual(setup["observed_theme"], "light")
        scene[:] = [28, 28, 37]
        scene[20:40, 100:125] = [188, 166, 255]
        with self.assertRaisesRegex(AssertionError, "appearance changed"):
            theme_pixels(scene, setup)
        theme_pixels(scene, {"theme": "dark"})

    def test_cancel_and_confirmation_evidence_cannot_be_omitted(self):
        setup = dict(overwrite=True, replacement_race=True, cancel_gif="Both")
        events = [dict(step="cancel-gif", phase=p, same_edit=True, published=False)
                  for p in ("Colors", "Encoding")]
        for accept, race in [(False, False), (True, True), (True, False)]:
            events.append(dict(step="overwrite-prompt", accept=accept, race=race,
                               target=True, yes=True, no=True))
        with self.assertRaisesRegex(AssertionError, "intervening file"):
            interaction_proof(setup, events)
        events.append(dict(step="overwrite-preserved", unchanged=True, same_edit=True))
        interaction_proof(setup, events)
        with self.assertRaisesRegex(AssertionError, "cancelled export"):
            interaction_proof(setup, events[1:])

    def test_seek_pixels_are_bound_to_acknowledged_frame_and_one_frame_range(self):
        rows = [{"key_frame": not i % 5} for i in range(60)]
        ids = np.arange(60) * 3
        poses = {"center": 30, "repeat": 30, "advance": 31, "escape": 31,
                 "resumed": 26, "single": 11, "restored": 0}
        events = [dict(step="seek", kind=k, index=v) for k, v in poses.items()]
        events.append(dict(step="one-frame", first=11, exclusive=12))

        def sample(name):
            return ids[poses[name]]

        self.assertEqual(seek_frames(events, rows, ids, sample), poses)
        with self.assertRaisesRegex(AssertionError, "display target"):
            seek_frames(events, rows, ids, lambda k: sample(k) + int(k == "resumed"))
        with self.assertRaisesRegex(AssertionError, "non-keyframe"):
            seek_frames(events, [{"key_frame": True}]*60, ids, sample)
        events[-1]["exclusive"] = 13
        with self.assertRaisesRegex(AssertionError, "single frame"):
            seek_frames(events, rows, ids, sample)
        events[-1]["exclusive"] = 12
        poses["capture"] = 31
        events.insert(4, dict(step="seek", kind="capture", index=31))
        self.assertEqual(seek_frames(events, rows, ids, sample, True), poses)
        events[4]["index"] = poses["capture"] = 45
        with self.assertRaisesRegex(AssertionError, "lost capture confirmed"):
            seek_frames(events, rows, ids, sample, True)

    def test_close_during_encoding_is_distinct_from_the_cancel_button(self):
        setup = dict(close_encoding=True, cancel_gif="Both", keyboard_probe=True, audio=True)
        events = [dict(step="cancel-gif", phase=p, same_edit=True, published=False, close=p == "Encoding")
                  for p in ("Colors", "Encoding")]
        with self.assertRaisesRegex(AssertionError, "keyboard route"):
            interaction_proof(setup, events)
        events.insert(0, dict(step="keyboard", mute=True, save=True))
        interaction_proof(setup, events)
        events[-1]["close"] = False
        with self.assertRaisesRegex(AssertionError, "closing during export"):
            interaction_proof(setup, events)

    def test_menu_escape_never_cancels_the_entire_recording(self):
        setup = dict(check_locks=True, drawing=True, cancel_with="Escape")
        events = [dict(step="recording-options", phase=p, mutable=[]) for p in ("running", "paused")]
        events += [dict(step="escape-menu", option=o, closed=True) for o in
                   ("record-video", "record-audio", "record-timer")]
        events.append(dict(step="discard", separate_ink=True, source_unchanged=True, via="Escape"))
        interaction_proof(setup, events)
        with self.assertRaisesRegex(AssertionError, "recording menu escape"):
            interaction_proof(setup, events[:3] + events[4:])
        with self.assertRaisesRegex(AssertionError, "recording cancellation"):
            interaction_proof({**setup, "cancel_with": "AltF4"}, events)
        events[1]["mutable"].append("record-audio")
        with self.assertRaisesRegex(AssertionError, "not locked"):
            interaction_proof(setup, events)

    def test_odd_region_requires_both_padding_and_restoration(self):
        setup = dict(odd_selection=True, drawing=True, cancel_with="Button")
        events = [dict(step="odd-recording", width=640, height=360, restored=True),
                  dict(step="discard", separate_ink=True, source_unchanged=True, via="Button")]
        interaction_proof(setup, events)
        for field, value in (("width", 638), ("height", 359), ("restored", False)):
            with self.assertRaisesRegex(AssertionError, "odd selection"):
                interaction_proof(setup, [{**events[0], field: value}, events[1]])

    def test_same_file_replacement_requires_unchanged_write_time(self):
        setup = dict(overwrite=True, replacement_race=True, in_place_race=True)
        events = [dict(step="overwrite-prompt", accept=a, race=r, yes=True, no=True, target=True)
                  for a, r in ((False, False), (True, True), (True, False))]
        events.append(dict(step="overwrite-preserved", same_edit=True, unchanged=True))
        with self.assertRaisesRegex(AssertionError, "same-file change"):
            interaction_proof(setup, events)
        events.insert(2, dict(step="same-file", length=33, mtime_preserved=True, new_bytes=True))
        interaction_proof(setup, events)
        events[2]["mtime_preserved"] = False
        with self.assertRaisesRegex(AssertionError, "same-file change"):
            interaction_proof(setup, events)

    def test_native_moves_and_capture_loss_require_actual_release_and_restoration(self):
        setup = dict(cross_bar=True, dpi=96, timeline=True, crop_probe=True, capture_loss=True)
        events = [dict(step="drag-cancel", mode=m, state=0, dx=0, dy=0) for m in ("escape", "cancelmode")]
        events.append({"step": "drag-cross", "from": 96, "to": 120, "affinity": 17,
                       "state": 0, "other_dx": 0, "other_dy": 0})
        for part in ("seek", "crop"):
            events += [dict(step="capture-held", part=part, state=1), dict(step="capture-lost", part=part, state=0)]
        events.append(dict(step="crop-restored", width=16, height=16))
        interaction_proof(setup, events)
        for key, field, wrong, label in ((0, "dx", 62, "move cancellation"), (2, "to", 96, "cross-screen"),
                                         (4, "state", 1, "client capture"), (7, "width", 78, "crop not restored")):
            modified = list(events)
            modified[key] = {**modified[key], field: wrong}
            with self.assertRaisesRegex(AssertionError, label):
                interaction_proof(setup, modified)

    def test_counter_wrap_and_measured_pause(self):
        ids = (np.arange(60) * 3 + (1 << 18) - 2) % (1 << 18)
        ids[30:] += 300
        pause = {"lower_ms": 1240, "upper_ms": 1670}
        self.assertEqual(confirm_sequence(ids, ids[0], ids[-1], 60, pause), 60)
        with self.assertRaisesRegex(AssertionError, "final frame"):
            confirm_sequence(ids, ids[0], 0, 60, pause)
        with self.assertRaisesRegex(AssertionError, "first frame"):
            confirm_sequence(ids, 0, ids[-1], 60, pause)
        with self.assertRaisesRegex(AssertionError, "source gap"):
            confirm_sequence(ids, ids[0], ids[-1], 60, {"lower_ms": 1790, "upper_ms": 1850})

    def test_pause_and_update_rejections(self):
        ids = np.arange(60) * 3
        with self.assertRaisesRegex(AssertionError, "pause boundary"):
            confirm_sequence(ids, ids[0], ids[-1], 60, None)

    def test_still_is_an_explicit_fixture_not_a_dynamic_rate_exception(self):
        check = review["held_content"]
        pause = dict(lower_ms=1210, upper_ms=1460)
        basic = dict(mode="Still", hold_lower_ms=0, hold_upper_ms=0,
                     active_lower_ms=1950, active_upper_ms=2190)
        ids = [12345] * 120
        self.assertEqual(check(ids, 12345, 12345, 60, pause, basic), dict(held=120, rates=[]))
        with self.assertRaisesRegex(AssertionError, "unexpected changes"):
            check(ids[:-2]+[10, 12345], 12345, 12345, 60, pause, basic)
        with self.assertRaisesRegex(AssertionError, "wall time"):
            check(ids+ids, 12345, 12345, 60, pause, basic)
        motion = dict(mode="Hold", hold_lower_ms=1250, hold_upper_ms=1310,
                      active_lower_ms=3990, active_upper_ms=4400)
        seq = list(range(0, 180, 3)) + list(range(440, 620, 3)) + [12345]*76 + list(range(880, 1060, 3))
        self.assertEqual(check(seq, 0, 1057, 60, pause, motion), dict(held=76, rates=[60, 60]))
        with self.assertRaisesRegex(AssertionError, "motion did not resume"):
            check(seq[:-45]+[1057]*45, 0, 1057, 60, pause, motion)

    def test_pause_rejects_backtracking_double_pause_and_low_rates(self):
        ids = np.arange(60) * 3
        ids[30:] += 300
        bad = ids.copy()
        bad[14] = ids[13] - 1
        with self.assertRaisesRegex(AssertionError, "pause boundary"):
            confirm_sequence(bad, bad[0], bad[-1], 60, None)
        bad = ids.copy()
        bad[40:] += 300
        with self.assertRaisesRegex(AssertionError, "pause boundary"):
            confirm_sequence(bad, bad[0], bad[-1], 60, None)
        ids[1::2] = ids[::2]
        with self.assertRaisesRegex(AssertionError, "insufficient"):
            confirm_sequence(ids, ids[0], ids[-1], 60, None)

    def test_resolution_chart_rejects_a_missing_single_line_or_one_sided_offset(self):
        image = np.zeros((360, 640, 3), dtype=np.uint8)
        image[:2] = image[-2:] = 255
        image[:, :2] = image[:, -2:] = 255
        image[244:292, 128:208:2] = 255
        image[244:292:2, 412:492] = 255
        self.assertEqual(review["resolution_chart"](image), [255.] * 6)
        for damaged in (np.roll(image, 1, axis=0), np.roll(image, -1, axis=1)):
            with self.assertRaisesRegex(AssertionError, "line contrast"):
                review["resolution_chart"](damaged)
        image[:, 184] = 0
        with self.assertRaisesRegex(AssertionError, "line contrast"):
            review["resolution_chart"](image)

    def test_minimum_crop_retains_every_id_with_chroma_rounding(self):
        for expected in (0, 7, 0x10F7F, 0x2B106, 0x3FFFF):
            for left, top in ((0, 0), (2, 0), (2, 2), (4, 4), (4, 2)):
                picture = np.full((16, 16, 3), 128, dtype=np.uint8)
                for i in range(18):
                    x, y = left + i % 6 * 2, top + i // 6 * 4
                    picture[y:y+4, x:x+2] = 232 if expected & (1 << i) else 19
                self.assertEqual(review["compact_marker"](picture), expected)
                zoomed = np.repeat(np.repeat(picture, 5, axis=0), 5, axis=1)
                view = dict(width=80, height=80, x=0, y=0)
                self.assertEqual(review["displayed_minimum"](zoomed, view), expected)
        with self.assertRaisesRegex(AssertionError, "ambiguous minimum"):
            review["compact_marker"](np.full((16, 16, 3), 127, dtype=np.uint8))

    def test_minimum_save_is_distinct_from_a_small_input(self):
        for key, step in (("save_minimum", "minimum-save"), ("tiny_record", "tiny-record")):
            interaction_proof({key: True}, [dict(step=step, width=16, height=16)])
            with self.assertRaisesRegex(AssertionError, "minimum size"):
                interaction_proof({key: True}, [dict(step=step, width=48, height=48)])

    def test_terminated_helper_preserves_the_edit_and_respects_external_focus(self):
        setup = dict(helper_exit=True, helper_focus=True)
        base = dict(step="helper-exit", same_edit=True, published=False, error_shown=True)
        events = [dict(base, route="dialog", focus="preview", restored=True),
                  dict(base, route="external", focus="source", restored=True)]
        interaction_proof(setup, events)
        interaction_proof(setup, [{**events[0], "focus":"source"}, events[1]])
        interaction_proof(dict(helper_exit=True), [base])
        for bad in ([base], events[:1], events[::-1], events + [events[1]]):
            with self.assertRaises(AssertionError):
                interaction_proof(setup, bad)
        for i, key, value in [(0,"published",True), (1,"restored",False), (1,"same_edit",False),
                              (1,"focus","preview"), (0,"focus","outside"), (0,"error_shown",False)]:
            bad = list(events)
            bad[i] = {**bad[i], key:value}
            with self.assertRaises(AssertionError):
                interaction_proof(setup, bad)
        with self.assertRaises(AssertionError):
            interaction_proof(dict(helper_exit=True), events[:1])

    def test_wrong_extension_requires_specific_refusal_and_dialog_retirement(self):
        setup = dict(wrong_extension=True)
        events = [dict(step="wrong-extension", visible=True, preserved=True, published=False),
                  dict(step="wrong-extension-cancel", exited=True, code=0, window=False)]
        interaction_proof(setup, events)
        for index, field, wrong in [(0, "step", "gif-limit"), (0, "visible", False),
                                     (0, "published", True), (0, "preserved", False),
                                     (1, "code", 1), (1, "window", True), (1, "exited", False)]:
            bad = list(events)
            bad[index] = {**bad[index], field: wrong}
            with self.assertRaisesRegex(AssertionError, "extension mismatch"):
                interaction_proof(setup, bad)

    def test_source_read_lock_requires_denial_consistent_identity_and_retry(self):
        setup = dict(preview_lock="Retry", export_lock=True)
        lock = dict(step="read-lock", phase="preview", length=4096, denied=True, digest="1A"*32)
        events = [lock, dict(step="read-release", phase="preview", retry=True, visible=True,
                             save=True, blocked_edit=True, published=False),
                  {**lock, "phase": "export"},
                  dict(step="read-release", phase="export", visible=True, published=False, preserved=True)]
        interaction_proof(setup, events)
        detailed = dict(setup, source_read_hint=True, edited=False, gif=False, crop_probe=False,
                        speed="1x", sound="Original")
        precise = events[:-1]+[dict(events[-1], reason="source-read", hint="overlay")]
        interaction_proof(detailed, precise)
        with self.assertRaisesRegex(AssertionError, "read lock"):
            interaction_proof(detailed, events)
        for key, value in (("reason", "destination"), ("hint", "empty")):
            with self.assertRaisesRegex(AssertionError, "read lock"):
                interaction_proof(detailed, precise[:-1]+[precise[-1] | {key: value}])
        for index, field, wrong in [(0, "denied", False), (0, "length", 45), (1, "retry", False),
                                     (1, "save", False), (2, "digest", "1B"*32), (3, "published", True)]:
            bad = list(events)
            bad[index] = {**bad[index], field: wrong}
            with self.assertRaisesRegex(AssertionError, "read lock"):
                interaction_proof(setup, bad)
        setup.update(preview_lock="Direct", edited=False, gif=False, speed="1x", sound="Original")
        events[1]["retry"] = False
        interaction_proof(setup, events)
        with self.assertRaisesRegex(AssertionError, "unmodified"):
            interaction_proof({**setup, "edited": True}, events)

    def test_timing_brackets_match_dpi_session_rate_and_native_qpc(self):
        groups = []
        for i in range(4):
            tick = (i+1)*100_000_000
            groups.append(dict(round=i+1, dpi=120, fps=30 if i < 2 else 60, standard=not i % 2,
                               system_sound=bool(i % 2), qpc_frequency=20_000_000,
                               start_before=2*tick, start_after=2*tick+500_000,
                               finish_before=2*tick+40_000_000, finish_after=2*tick+40_500_000,
                               encoded_100ns=tick+2_000_000, sealed_100ns=tick+21_000_000))
        align = runpy.run_path(str(Path(__file__).with_name("host-timing.py")))["align"]
        result = align(groups, 4, 120)
        self.assertEqual([row["start_ms"] for row in result], [200.] * 4)
        self.assertEqual([row["start_lower_ms"] for row in result], [175.] * 4)
        self.assertEqual([row["stop_ms"] for row in result], [100.] * 4)
        self.assertEqual([row["stop_lower_ms"] for row in result], [75.] * 4)
        for field, wrong in (("round", 2), ("dpi", 96), ("fps", 60), ("standard", False),
                             ("system_sound", True), ("encoded_100ns", 0), ("sealed_100ns", 0),
                             ("qpc_frequency", 0), ("finish_after", 2)):
            with self.assertRaises(AssertionError):
                align([{**groups[0], field: wrong}, *groups[1:]], 4, 120)

    def test_inner_marker_survives_chroma_alignment(self):
        frame = np.zeros((360, 640, 3), dtype=np.uint8)
        expected = 0x2953A
        for i in range(18):
            offset = 96 + 24 * i
            if expected & (1 << i):
                frame[200:228, offset:offset + 20] = 255
        for x in (78, 80, 82):
            for y in (42, 44, 46):
                crop = frame[y:y + 270, x:x + 480]
                self.assertEqual(marker(crop, 26 + np.arange(18)*24, 169), expected)
        frame[214, 106] = 100
        with self.assertRaisesRegex(AssertionError, "ambiguous"):
            marker(frame, 106 + np.arange(18)*24, 214)


if __name__ == "__main__":
    unittest.main()
