"""Synthetic host-series manifests only. Does not launch a desktop or decoder."""
from copy import deepcopy
from hashlib import sha256
import unittest
from unittest.mock import patch

import series


class Replay(unittest.TestCase):
    def setUp(self):
        self.plan = dict(reference="A"*64, current="B"*64, order=["reference", "current", "current", "reference"],
                         dpi=[96, 120, 120, 96, 96, 120, 120, 96], cycles=40, busy_annotation=True)
        self.rows = []
        for i, dpi in enumerate(self.plan["dpi"]):
            arm = self.plan["order"][i // 2]
            self.rows.append(dict(index=i+1, arm=arm, dpi=dpi, sha256=self.plan[arm],
                                  session=f"20261226T11230{i}.0000000Z", files={name: "C"*64 for name in series.FILES}))

    def validate(self, plan, rows):
        return series.validate(plan, rows, self.plan["reference"], self.plan["current"])

    def test_orders(self):
        output = self.validate(self.plan, self.rows)
        for arm, ids in [("reference", [0, 1, 6, 7]), ("current", [2, 3, 4, 5])]:
            self.assertEqual(output[arm], [self.rows[i]["session"] for i in ids])
        self.assertRaises(AssertionError, self.validate, self.plan, self.rows[:-1])
        self.assertRaises(AssertionError, self.validate, self.plan, self.rows[::-1])
        for delta in (dict(cycles=4), dict(dpi=self.plan["dpi"][1:]+[96]),
                      dict(reference="B"*64), dict(current="0"*64), dict(busy_annotation=1)):
            with self.subTest(delta=delta):
                self.assertRaises(AssertionError, self.validate, {**self.plan, **delta}, self.rows)

    def test_receipts(self):
        for delta in (dict(index=True), dict(arm="current"), dict(sha256="0"*64), dict(dpi=120),
                      dict(session=self.rows[7]["session"]), dict(session="../other"),
                      dict(files={}), dict(files={**self.rows[0]["files"], "other": "A"*64}),
                      dict(files={**self.rows[0]["files"], "setup.json": "invalid"})):
            changed = deepcopy(self.rows)
            changed[0].update(delta)
            with self.subTest(fields=list(delta)):
                self.assertRaises(AssertionError, self.validate, self.plan, changed)

    def test_unmodified_bytes_only(self):
        with patch.object(series, "checked") as read:
            read.return_value.read_bytes.return_value = b"abc"
            identity = sha256(b"abc").hexdigest().upper()
            self.assertEqual(series.contents(None, identity), b"abc")
            read.return_value.read_bytes.return_value = b"abC"
            self.assertRaises(AssertionError, series.contents, None, identity)

    def test_recomputed_report_types_and_display_keys(self):
        self.assertTrue(series.equal({96: "en", 120: "zh"}, {"96": "en", "120": "zh"}))
        self.assertFalse(series.equal({"relative": 1}, {"relative": True}))
        self.assertFalse(series.equal({"count": 160.0}, {"count": 160}))
        self.assertRaises(ValueError, series.equal, {"input": float("nan")}, {})


if __name__ == "__main__":
    unittest.main()
