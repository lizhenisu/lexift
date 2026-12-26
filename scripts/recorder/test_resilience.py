"""Pure controls for the fault review. No device, media file or PCM is opened."""
import unittest

import numpy as np

from resilience import INTERRUPTIONS, PREPARATION, START, VIDEO, fault_receipts, readiness_receipts
from verify import check_recovery_spectra


def receipts():
    lines = []
    for tag, reason in PREPARATION.items():
        lines += [f"audio-error {tag} configure {endpoint} {reason}" for endpoint in ("Microphone", "System")]
    for tag, reason in START.items():
        lines.append(f"audio-error {tag} start Microphone {reason}")
    for tag, (stage, endpoint, reason, _, _) in INTERRUPTIONS.items():
        lines.append(f"audio-error {tag} {stage} {endpoint} {reason}")
    return lines + ["recovered " + tag for tag in sorted(set(PREPARATION) | START.keys() |
                                                         INTERRUPTIONS.keys() | VIDEO)]


def readiness():
    sequence = ["mode Readiness"]
    for dpi, base in ((96, 0), (120, 9)):
        for name, src, target, state, cause, latency in (
                ("IdleCancel", 1, 2, "unbound", "cancelled", 3_000),
                ("IdleTimeout", 3, 4, "unbound", "expired", 5_000_000),
                ("StartCancel", 5, 6, "bound", "cancelled", 1_999_999),
                ("StartTimeout", 7, 7, "bound", "expired", 6_999_999),
                ("Shutdown", 8, 9, "bound", "cancelled", 19_000)):
            tag = f"{dpi}-{name}"
            sequence.extend([f"withheld {tag} {base+src} {state}", f"exited {tag} {cause} {latency}",
                             f"artifact retry-{tag} 81 Silent 1350000", f"recovered {tag} {base+target}"])
    return sequence + ["passed release"]


def presentation():
    result = ["mode Presentation"]
    for dpi, base in ((96, 0), (120, 5)):
        for case, owner, retry, phase, outcome in (
                ("FenceCancel", 1, 2, "pending", "cancelled 100000"),
                ("FenceShutdown", 3, 4, "pending", "cancelled 1900000"),
                ("FenceTimeout", 5, 5, "presented", "expired 5030000")):
            tag = f"{dpi}-{case}"
            result.extend([f"withheld {tag} {owner+base} {phase}", f"exited {tag} {outcome}",
                           f"artifact retry-{tag} 81 Silent 1350000", f"recovered {tag} {retry+base}"])
    return result + ["passed release"]


class DeviceReadiness(unittest.TestCase):
    def test_presentation_is_a_separate_sequence_with_two_unconfirmed_starts_per_display(self):
        clips, checks = readiness_receipts(presentation(), presentation=True)
        self.assertEqual(len(clips), 6)
        self.assertEqual([x["dpi"] for x in checks if x["same_operation"]], [96, 120])
        self.assertEqual([x["target"] for x in checks], ["pending", "pending", "presented"]*2)
        with self.assertRaises(AssertionError):
            readiness_receipts(presentation())
        with self.assertRaises(AssertionError):
            readiness_receipts(readiness(), presentation=True)

    def test_rejects_early_permit_late_cancellation_and_cross_session_fence(self):
        original = "\n".join(presentation())
        for old, new in (("pending", "presented"), ("presented", "pending"), ("pending", "bound"),
                         ("cancelled 1900000", "cancelled 2000000"), ("expired 5030000", "expired 4900000"),
                         ("recovered 120-FenceTimeout 10", "recovered 120-FenceTimeout 11"),
                         ("recovered 96-FenceCancel 2", "recovered 96-FenceCancel 1"),
                         ("96-FenceCancel", "120-FenceCancel"), ("Silent", "System")):
            self.assertIn(old, original)
            with self.subTest(old=old), self.assertRaises(AssertionError):
                readiness_receipts(original.replace(old, new, 1).splitlines(), presentation=True)

    def test_lost_reply_must_retire_before_retry_on_both_displays(self):
        clips, actions = readiness_receipts(readiness())
        self.assertEqual(len(clips), 10)
        self.assertEqual(set(clips.values()), {"Silent"})
        self.assertEqual([a["dpi"] for a in actions if a["same_operation"]], [96, 120])
        self.assertEqual(sum("expired_us" in a for a in actions), 4)

    def test_no_missing_duplicate_or_reordered_event(self):
        valid = readiness()
        for i in range(1, len(valid)-1):
            for bad in (valid[:i] + valid[i+1:], valid[:i] + valid[i-1:],
                        valid[:i] + [valid[i+1], valid[i]] + valid[i+2:]):
                with self.subTest(line=i), self.assertRaises(AssertionError):
                    readiness_receipts(bad)

    def test_deny_early_binding_grants_wrong_deadline_and_lost_identity(self):
        valid = "\n".join(readiness())
        for old, new in (("1 unbound", "1 bound"), ("7 bound", "7 unbound"),
                         ("expired 5000000", "expired 4999999"), ("expired 6999999", "expired 7000000"),
                         ("cancelled 1999999", "cancelled 2000000"), ("cancelled 3000", "expired 5100000"),
                         ("Shutdown 9", "Shutdown 8"), ("StartTimeout 7\n", "StartTimeout 8\n"),
                         ("120-IdleCancel", "96-IdleCancel"), ("Silent", "Mixed"),
                         ("passed release", "failed driver"), ("withheld", "granted")):
            self.assertIn(old, valid)
            with self.subTest(old=old), self.assertRaises(AssertionError):
                readiness_receipts(valid.replace(old, new, 1).splitlines())


class Recovery(unittest.TestCase):
    def test_retries_keep_audio_and_change_routes_after_an_interruption(self):
        outputs = fault_receipts(receipts())
        self.assertEqual(len(outputs), 38)
        self.assertEqual(sum(tag.startswith("retry-") for tag in outputs), 22)
        self.assertEqual(outputs["retry-AudioDenied"], "Mixed")
        self.assertEqual(outputs["retry-AudioNoSamples"], "Microphone")
        for tag in INTERRUPTIONS:
            self.assertNotEqual(outputs[tag], "Silent")
            self.assertNotEqual(outputs["retry-" + tag], "Silent")
            self.assertNotEqual(outputs["retry-" + tag], outputs[tag])

    def test_wrong_phase_endpoint_reason_missing_or_extra_retry(self):
        valid = receipts()
        text = "\n".join(valid)
        for old, new in [("PauseTail pause", "PauseTail finish"),
                         ("FinishTail finish Microphone", "FinishTail finish System"),
                         ("ServiceUnavailable", "InitializationFailed")]:
            self.assertIn(old, text)
            with self.assertRaises(AssertionError):
                fault_receipts(text.replace(old, new).splitlines())
        for bad in [valid[:-1], valid[1:], valid + [valid[-1]], valid + [valid[0]]]:
            with self.assertRaises(AssertionError):
                fault_receipts(bad)

    def test_both_channels_must_carry_only_the_selected_source_in_every_window(self):
        # Fixture magnitudes only, in [time, frequency, channel] order.
        for mode, bands in [("System", [.04, 0]), ("Microphone", [0, .04]), ("Mixed", [.02, .02])]:
            levels = np.broadcast_to(np.asarray(bands)[:, None], (9, 2, 2))
            check_recovery_spectra(levels, mode)
            for channel in range(2):
                for band in range(2):
                    bad = levels.copy()
                    bad[3, band, channel] = 0 if bands[band] else .01
                    with self.subTest(mode=mode, band=band, channel=channel), self.assertRaises(AssertionError):
                        check_recovery_spectra(bad, mode)

    def test_initial_tone_cannot_hide_a_later_silent_or_unbalanced_interval(self):
        levels = np.full((8, 2, 2), .02)
        for bad in (levels[:7], levels[:, :, :1], np.zeros_like(levels)):
            with self.assertRaises(AssertionError):
                check_recovery_spectra(bad, "Mixed")
        for value in (0, .05, np.inf, np.nan):
            bad = levels.copy()
            bad[-1, 0, 0] = value
            with self.assertRaises(AssertionError):
                check_recovery_spectra(bad, "Mixed")


if __name__ == "__main__":
    unittest.main()
