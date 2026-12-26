"""Check the isolated command-history WAL reader against real SQLite writes."""
from contextlib import closing
from pathlib import Path
import sqlite3
import sys
import unittest
import uuid

sys.path.insert(0, str(Path(__file__).resolve().parent))
from commands import committed_frames
sys.path.insert(0, str(Path(__file__).resolve().parents[1]/"distribution"))
from source import ROOT, regular


def fixtures():
    # Only the two synthetic commands. Never open an application database.
    base = ROOT
    for part in ("target", "m11", "history", "wal-controls", uuid.uuid4().hex):
        base /= part
        base.mkdir(exist_ok=part in ("target", "m11", "history", "wal-controls"))
        regular(base, folder=True)
    path = base/"commands.sqlite3"
    wal = base/"commands.sqlite3-wal"
    with closing(sqlite3.connect(path)) as db:
        db.execute("PRAGMA page_size=512")
        db.execute("CREATE TABLE recent_commands(command_id TEXT PRIMARY KEY NOT NULL,"
                   "unix_ms INTEGER NOT NULL) STRICT, WITHOUT ROWID")
        db.execute("INSERT INTO recent_commands VALUES ('app.guide',1)")
        db.commit()
        if db.execute("PRAGMA journal_mode=WAL").fetchone() != ("wal",):
            raise ValueError("WAL unavailable")
        db.execute("PRAGMA wal_autocheckpoint=0")
        db.execute("INSERT INTO recent_commands VALUES ('app.toggle-theme',2)")
        db.commit()
        first = regular(wal).read_bytes()
        db.execute("UPDATE recent_commands SET unix_ms=3 WHERE command_id='app.toggle-theme'")
        db.commit()
        second = regular(wal).read_bytes()
    return first, second


class Tests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.first, cls.second = fixtures()

    def test_real_commit_count(self):
        self.assertTrue(self.second.startswith(self.first))
        self.assertEqual(committed_frames(self.first), 1)
        self.assertEqual(committed_frames(self.second), 2)

    def test_page_header_and_frame_integrity(self):
        n = len(self.first)
        for position in (12, 24, 28, 32, 40, 48, 55, 72, n+16, n+50):
            raw = bytearray(self.second)
            raw[position] ^= 1
            with self.subTest(position=position), self.assertRaises(ValueError):
                committed_frames(raw)

    def test_missing_repeated_or_reordered_page_is_not_a_clean_commit(self):
        a, b = self.first, self.second
        head, page1, page2 = a[:32], a[32:], b[len(a):]
        for raw in (b"", head, a[:-1], b[:-1], head+page2, a+page1, head+page2+page1, b+page2):
            with self.subTest(length=len(raw)), self.assertRaises(ValueError):
                committed_frames(raw)


if __name__ == "__main__":
    unittest.main()
