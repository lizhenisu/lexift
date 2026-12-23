"""Observe only the disposable image editor's command row in rollback mode."""

from contextlib import closing
from hashlib import sha256
import importlib.util
import json
import os
from pathlib import Path
import re
import sqlite3
import struct
import sys


SPEC = importlib.util.spec_from_file_location("commands", Path(__file__).resolve().parents[1] / "history" / "commands.py")
COMMANDS = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(COMMANDS)
require = COMMANDS.require


def counter(data):
    # A file-change observation is valid only for a rollback journal. A
    # WAL front end has different commit semantics and is checked elsewhere.
    require(len(data) >= 100 and data[:16] == b"SQLite format 3\0" and data[18:20] == b"\x01\x01")
    value, = struct.unpack_from(">I", data, 24)
    require(value and data[24:28] == data[92:96])
    return value


def scope(label, process):
    require(re.fullmatch(r"p(en|zh)(96|120)-[0-9a-f]{32}", label))
    require(re.fullmatch(r"[1-9][0-9]{0,9}", process))
    parent = COMMANDS.ROOT / label
    COMMANDS.plain(parent, True)
    for name, expected in (("ready", process.encode("ascii")), ("context", b"empty"),
                           ("picture-history-probe", b"publication"), ("save-fault", b"0"),
                           ("save-picker", b"0"), ("save-paste", b"0")):
        require(COMMANDS.content(parent / name) == expected)
    for name in ("exports", "exports 2"):
        folder = parent / name
        COMMANDS.plain(folder, True)
        require(not any(folder.iterdir()))
    path = parent / "recent.sqlite3"
    for suffix in ("-wal", "-shm", "-journal"):
        require(not os.path.lexists(parent / (path.name + suffix)))
    COMMANDS.plain(path)
    return path


def inspect(label, process):
    path = scope(label, process)
    data = COMMANDS.content(path)
    changed = counter(data)
    COMMANDS.reject_content(data, label)
    with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True, timeout=0)) as db:
        db.execute("PRAGMA trusted_schema=OFF")
        require(db.execute("PRAGMA journal_mode").fetchone() == ("delete",))
        require(COMMANDS.verify_database(db, ("history.images",)) == 1)
        stamp, = db.execute("SELECT unix_ms FROM recent_commands").fetchone()
    require(scope(label, process) == path and COMMANDS.content(path) == data)
    return dict(counter=changed, stamp=stamp, checksum=sha256(data).hexdigest())


def controls():
    sample = bytearray(100)
    sample[:16] = b"SQLite format 3\0"
    sample[18:20] = b"\x01\x01"
    for index in (24, 92):
        struct.pack_into(">I", sample, index, 8193)
    require(counter(sample) == 8193)
    for byte in (0, 18, 19, 24, 92):
        broken = sample.copy()
        broken[byte] = 2
        try:
            counter(broken)
        except ValueError:
            continue
        raise ValueError("invalid database version accepted")
    for directory, pid in (("../bad", "1"), ("pen96-" + "f" * 32, "0")):
        try:
            scope(directory, pid)
        except ValueError:
            continue
        raise ValueError("unexpected profile shape accepted")
    return dict(checked=True)


if __name__ == "__main__":
    try:
        if sys.argv[1:] == ["--check"]:
            print(json.dumps(controls()))
        else:
            name, owner = sys.argv[1:]
            print(json.dumps(inspect(name, owner)))
    except (OSError, ValueError, sqlite3.Error, TypeError, struct.error, KeyError):
        sys.exit("Unexpected command receipt")
