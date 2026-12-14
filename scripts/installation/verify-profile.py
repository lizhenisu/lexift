"""Read-only validation of an installation fixture after the test process exits."""
import os
import sqlite3
import sys
from pathlib import Path

EXPECTED = b'''version = 1
language = "en"
theme = "dark"
accent = "teal"
hotkey = "Alt+Space"
first_tip_shown = false
show_recent = true
recent_limit = 5
'''
TABLE = """CREATE TABLE recent_commands (
    command_id TEXT PRIMARY KEY NOT NULL CHECK (
        length(command_id) BETWEEN 1 AND 128 AND command_id GLOB '[A-Za-z0-9]*'
        AND command_id NOT GLOB '*[^A-Za-z0-9._-]*'
    ),
    unix_ms INTEGER NOT NULL CHECK (unix_ms >= 0)
) STRICT, WITHOUT ROWID"""


def inspect_history(db, first, last):
    if db.execute("PRAGMA integrity_check").fetchall() != [("ok",)]:
        raise ValueError
    if db.execute("PRAGMA user_version").fetchone() != (1,):
        raise ValueError
    if db.execute("PRAGMA freelist_count").fetchone() != (0,):
        raise ValueError
    if db.execute("SELECT sql FROM sqlite_schema").fetchall() != [(TABLE,)]:
        raise ValueError
    if db.execute("SELECT count(*) FROM recent_commands").fetchone() != (1,):
        raise ValueError
    where = "WHERE command_id='app.quit' AND unix_ms BETWEEN ? AND ?"
    if db.execute("SELECT count(*) FROM recent_commands " + where, (first, last)).fetchone() != (1,):
        raise ValueError


def check():
    # No file, application or real profile is opened.
    db = sqlite3.connect(":memory:")
    try:
        db.execute("PRAGMA user_version=1")
        db.execute(TABLE)
        db.execute("INSERT INTO recent_commands VALUES ('app.quit', 1234)")
        inspect_history(db, 1230, 1250)
        for change in ("UPDATE recent_commands SET unix_ms=0",
                       "INSERT INTO recent_commands VALUES ('app.settings', 1235)",
                       "CREATE TABLE extra (id INTEGER PRIMARY KEY)"):
            db.execute("SAVEPOINT negative")
            db.execute(change)
            try:
                inspect_history(db, 1230, 1250)
            except ValueError:
                pass
            else:
                raise ValueError("unrecognized history accepted")
            db.execute("ROLLBACK TO negative")
            db.execute("RELEASE negative")
    finally:
        db.close()


def validate(first, last):
    root = Path(os.environ["LOCALAPPDATA"]) / "LexiftNext"
    config, store = root / "config.toml", root / "recent.sqlite3"
    for path in config, store:
        if not path.is_absolute() or path.resolve(strict=True) != path:
            raise ValueError
    if config.stat().st_size != len(EXPECTED) or config.read_bytes() != EXPECTED:
        raise ValueError
    if not 0 < store.stat().st_size <= 256 * 1024:
        raise ValueError
    db = sqlite3.connect(store.as_uri() + "?mode=ro&immutable=1", uri=True)
    try:
        db.execute("PRAGMA query_only=ON")
        db.execute("PRAGMA trusted_schema=OFF")
        inspect_history(db, first, last)
    finally:
        db.close()


if __name__ == "__main__":
    try:
        if sys.argv[1:] == ["--check"]:
            check()
        else:
            validate(int(sys.argv[1]), int(sys.argv[2]))
    except Exception:
        sys.exit("profile differs from controlled settings or history")
