"""Pure controls for the fault review. No device, media file or PCM is opened."""
import unittest

import numpy as np

from resilience import INTERRUPTIONS, PREPARATION, START, VIDEO, fault_receipts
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
