"""Offline checks after both test children retire. Never inspect real application data."""
from __future__ import annotations

import json
from pathlib import Path
import re
import sqlite3
import stat
import sys
import tomllib

sys.path.insert(0, str(Path(__file__).resolve().parent))
from archive import BASE, ROOT, confined, require


def regular(path: Path, limit: int) -> Path:
    require(path.is_relative_to(ROOT / "target"), "outside the test tree")
    current = ROOT
    for part in path.relative_to(ROOT).parts:
        current = current / part
        require(part != ".." and not current.lstat().st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT,
                "invalid test artifact")
    require(path.is_file() and 0 < path.stat().st_size <= limit, "unexpected artifact size")
    return path


def verify(identifier: str, key: str) -> dict:
    require(bool(re.fullmatch(r"[a-f0-9]{32}", identifier)) and key in ("Ctrl+F9", "Alt+A"),
            "invalid test identity")
    old = confined(BASE / "runs" / identifier)
    profile = ROOT / "target/m3/profiles" / ("pair-" + identifier)
    require(regular(old / "permit", 32).read_bytes() == identifier.encode("ascii"), "inactive fixture")
    require(regular(profile / "context", 5).read_bytes() == b"empty", "unexpected context")
    first = tomllib.loads(regular(old / "config.toml", 65536).read_text(encoding="utf-8"))
    second = tomllib.loads(regular(profile / "config.toml", 65536).read_text(encoding="utf-8"))
    legacy = first["settings"]
    require(not first.get("credentials") and legacy["theme"] == "dark"
            and legacy["ui_language"] == "en-US", "legacy settings mismatch")
    for option in ("launch_at_login", "ocr_enabled", "selection_toolbar", "clipboard_history_enabled"):
        require(legacy[option] is False, "legacy side effects enabled")
    require(legacy["annotation_hotkey"] == dict(alt=True, key="A", control=False, shift=False, meta=False),
            "legacy shortcut changed")
    require(second == dict(version=1, language="en", theme="dark", accent="lavender", hotkey=key,
                           first_tip_shown=True, show_recent=True, recent_limit=5), "next settings mismatch")
    database = regular(profile / "recent.sqlite3", 1024 * 1024)
    connection = sqlite3.connect(database.as_uri() + "?mode=ro&immutable=1", uri=True)
    try:
        connection.execute("PRAGMA trusted_schema = OFF")
        connection.execute("PRAGMA query_only = ON")
        require(connection.execute("PRAGMA integrity_check").fetchall() == [("ok",)], "history check failed")
        tables = connection.execute(
            "SELECT type, name FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*'"
        ).fetchall()
        require(tables == [("table", "recent_commands")], "unexpected command table")
        columns = connection.execute("PRAGMA table_info(recent_commands)").fetchall()
        require([row[1] for row in columns] == ["command_id", "unix_ms"], "history fields mismatch")
        entries = connection.execute("SELECT command_id, unix_ms FROM recent_commands LIMIT 4").fetchall()
        require(len(entries) == 3 and {row[0] for row in entries} == {"app.settings", "app.toggle-theme", "app.quit"}
                and all(isinstance(row[1], int) and row[1] > 0 for row in entries), "unexpected command history")
        return {"distinct_settings": True, "legacy_side_effects_disabled": True,
                "next_history_verified": True, "command_count": len(entries)}
    finally:
        connection.close()


if __name__ == "__main__":
    try:
        print(json.dumps(verify(*sys.argv[1:])))
    except Exception as error:
        # No exception payload, system path or SQLite bytes in the diagnostics.
        print(type(error).__name__, file=sys.stderr)
        raise SystemExit(1) from None
