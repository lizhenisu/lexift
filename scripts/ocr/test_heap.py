"""Counter arithmetic and reject paths. These tests never run a native host."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from heap import audit, IDLE, MODES

CASE = "a"*32


def data(mode="reload", count=100):
    tag = f"{CASE} {mode} {count}"
    lines = ["ready "+tag]

    def sample(i, phase, t):
        n = len(lines)
        lines.append(f"sample {i} {phase} {t} 5000 4200 1 7000 9000 10000 8000 0 6732 {10000+2*i}"
                     f" 7400 41 {n*80}")

    sample(0, "start", 0)
    for i in range(1, count+1):
        if i == count:
            sample(i, "held", i*100-1)
        sample(i, mode, i*100)
    for t in IDLE:
        sample(t, "idle", 1_000_000*t)
    return ("\n".join([*lines, "complete "+tag])+"\n").encode()


class Tests(unittest.TestCase):
    def test_exact_sizes(self):
        for mode in MODES:
            for n in (100, 1000):
                row = audit(data(mode, n), CASE, mode, n)
                self.assertEqual(row["series"]["private"]["late_slope"], 2)
                self.assertEqual(row["series"]["live"]["blocks"], [5000]*10)
                self.assertEqual(row["held"]["cpu_100ns"], 80*(n+1))
                self.assertEqual(row["exact_reads"], 0 if mode == "verify" else 2*n)
                self.assertEqual(row["missing_samples"], {})

    def test_reject_wrong_trace(self):
        good = data()
        for value in [good[:-1], good+good, good.replace(b"sample 56", b"sample 57"),
                      good.replace(b"reload 100\n", b"reload 1000\n"),
                      good.replace(b"reload", b"reuse"), good.replace(b"held", b"reload"),
                      good.replace(CASE.encode(), b"1"*32), good.replace(b"45000000", b"44999999"),
                      good.replace(b"135 idle", b"105 idle"), good.replace(b"1100 5000", b"1000 5000")]:
            with self.assertRaises(ValueError):
                audit(value, CASE, "reload", 100)

    def test_reject_broken_counter(self):
        for old, bad in [(b" 1 7000", b" 2 7000"), (b"5000 4200", b"4000 4200"),
                         (b"7000", b"9100"), (b"6732", b"0"), (b"7400 41", b"7400 0"),
                         (b"41 400", b"41 0"), (b"7400", b"-7400"), (b"5000", b"05000")]:
            with self.subTest(key=bad), self.assertRaises(ValueError):
                audit(data().replace(old, bad, 1), CASE, "reload", 100)

    def test_no_invented_aggregate_for_missing_summary(self):
        edited = data().replace(b"7000 9000 10000", b"0 0 0", 1).replace(b"8000 0 6732", b"0 0 0")
        report = audit(edited, CASE, "reload", 100)
        self.assertEqual(report["missing_samples"], {"heap_used": 1, "mem_private": 109})
        for key in ("heap_commit", "heap_used", "heap_reserve", "mem_private", "mem_mapped", "mem_image"):
            self.assertNotIn(key, report["series"])
            self.assertIsNone(report["idle"][-1][key])
        self.assertEqual(report["series"]["working"]["minimum"], 7400)


if __name__ == "__main__":
    unittest.main()
