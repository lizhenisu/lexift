"""Verify the app database through the independent Python SQLite binding."""
from pathlib import Path
import sqlite3
import sys
import time

database = Path(sys.argv[1]).resolve()
expected = set(sys.argv[2:])
with sqlite3.connect(database.as_uri() + "?mode=ro", uri=True) as connection:
    assert connection.execute("PRAGMA integrity_check").fetchall() == [("ok",)]
    tables = connection.execute("SELECT name FROM sqlite_schema WHERE type = 'table'").fetchall()
    assert tables == [("recent_commands",)]
    cursor = connection.execute("SELECT * FROM recent_commands")
    assert [field[0] for field in cursor.description] == ["command_id", "unix_ms"]
    data = dict(cursor.fetchall())
    assert set(data) == expected
    assert all(0 <= int(time.time() * 1000) - stamp < 3_600_000 for stamp in data.values())
    print(f"Verified {len(data)} recent commands, timestamps, schema and integrity")
