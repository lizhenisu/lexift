"""Validate only the offline disposable user's synthetic preferences and command history."""
from contextlib import closing
import os
from pathlib import Path
import re
import sqlite3
import stat
import sys
import tomllib


def initial_defaults(data):
    expected = dict(version=1, theme="system", accent="lavender", language="en",
                    hotkey="Alt+Space", first_tip_shown=True, show_recent=True, recent_limit=5)
    if not all(type(data.get(k)) is type(v) and data[k] == v for k, v in expected.items()):
        raise ValueError()
    if data.get("selection_toolbar", False) is not False or data.get("annotation_hotkey", "Alt+A") != "Alt+A":
        raise ValueError()


def validate(run, *, initial=False):
    account = f"LxGuest-{run}"
    if (os.name != "nt" or not re.fullmatch("[0-9a-f]{10}", run)
            or os.environ["USERNAME"] != account or os.environ["COMPUTERNAME"].lower() != "lx"+run):
        raise ValueError()
    base = Path(os.environ["LOCALAPPDATA"])
    if base != Path(os.environ["SystemDrive"] + "/", "Users", account, "AppData", "Local"):
        raise ValueError()
    folder = base / "LexiftNext"
    config = folder / "config.toml"
    history = folder / "recent.sqlite3"
    for file in config, history:
        if file == history and initial and not os.path.lexists(file):
            continue
        for item in [*reversed(file.parents), file]:
            meta = item.lstat()
            if meta.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT:
                raise ValueError()
        if not stat.S_ISREG(meta.st_mode) or meta.st_nlink != 1 or not 0 < meta.st_size <= 4*1024*1024:
            raise ValueError()
    expected = {"theme": "dark", "accent": "teal", "annotation_hotkey": "Ctrl+F9"}
    data = tomllib.loads(config.read_text(encoding="utf-8"))
    if initial:
        initial_defaults(data)
    elif not expected.items() <= data.items() or data.get("hotkey", "Alt+Space") != "Alt+Space":
        raise ValueError()
    if any(os.path.lexists(str(history)+s) for s in ("-wal", "-shm", "-journal")):
        raise ValueError()
    if initial and not os.path.lexists(history):
        return "absent"
    with closing(sqlite3.connect(history.as_uri()+"?mode=ro&immutable=1", uri=True)) as db:
        db.execute("PRAGMA query_only=ON")
        db.execute("PRAGMA trusted_schema=OFF")
        if db.execute("PRAGMA integrity_check").fetchall() != [("ok",)]:
            raise ValueError()
        if initial:
            if db.execute("SELECT count(*) FROM recent_commands").fetchone() != (0,):
                raise ValueError()
            return "empty"
        if db.execute("SELECT count(*) FROM recent_commands WHERE command_id='app.quit' AND unix_ms>0").fetchone() != (1,):
            raise ValueError()


if __name__ == "__main__":
    try:
        if sys.argv[2:] not in ([], ["--initial"]):
            raise ValueError()
        result = validate(sys.argv[1], initial=bool(sys.argv[2:]))
    except (OSError, IndexError, KeyError, ValueError, sqlite3.Error, TypeError):
        raise SystemExit("Rejected guest preferences or history") from None
    print(result or "verified")
