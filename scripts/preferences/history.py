"""Hold a writer or seed a retired command, only in an isolated test profile."""
from pathlib import Path
import re
import sqlite3
import sys

path = Path(sys.argv[1]).resolve(strict=True)
root = Path(__file__).resolve().parents[2] / "target" / "m3" / "profiles"
if (
    path.parent.parent != root.resolve()
    or not re.fullmatch(r"privacy-[0-9a-f]{32}", path.parent.name)
    or path.name != "recent.sqlite3"
):
    raise ValueError("expected an existing disposable profile")
with sqlite3.connect(path.as_uri() + "?mode=rw", uri=True, timeout=0) as db:
    db.execute("BEGIN IMMEDIATE")
    if sys.argv[2:] == ["retire"]:
        if db.execute("SELECT command_id FROM recent_commands").fetchall() != [("app.quit",)]:
            raise ValueError("unexpected fixture contents")
        db.execute("UPDATE recent_commands SET command_id='test.retired' WHERE command_id='app.quit'")
    elif sys.argv[2:] == ["lock"]:
        print("locked", flush=True)
        if sys.stdin.readline().strip() != "release":
            raise RuntimeError("controller disconnected")
        db.rollback()
    else:
        raise ValueError("unknown scenario")
