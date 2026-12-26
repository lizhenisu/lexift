"""Independent SQLite verifier for one freshly created disposable profile."""

from contextlib import closing
import json
import os
from pathlib import Path
import re
import sqlite3
import stat
import struct
import sys
import time

ROOT = Path(__file__).resolve().parents[2] / "target/m3/profiles"
LIMIT = 4 * 1024 * 1024
FUTURE = ("app.guide", "app.settings")
ORDER = {"order-initial": FUTURE, "order-live": FUTURE+("app.toggle-theme",),
         "order-restart": FUTURE+("app.quit", "app.toggle-theme")}
ROWS = {
    "guide": ("app.guide",),
    "live": ("app.toggle-theme", "app.guide"),
    "restart": ("app.toggle-theme", "app.guide"),
    "settings": ("app.settings", "app.toggle-theme", "app.guide"),
    "empty": (),
    "quit": ("app.quit",),
}


def require(condition):
    if not condition:
        raise ValueError("fixture invariant")


def plain(path, directory=False):
    details = path.lstat()
    require(path.resolve(strict=True) == path)
    require(not getattr(details, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT)
    if directory:
        require(stat.S_ISDIR(details.st_mode))
    else:
        require(stat.S_ISREG(details.st_mode) and details.st_nlink == 1 and details.st_size <= LIMIT)
    return details


def content(path):
    before = plain(path)
    with path.open("rb") as handle:
        require(os.path.samestat(before, os.fstat(handle.fileno())))
        data = handle.read(LIMIT + 1)
        require(len(data) <= LIMIT)
        return data


def scope(identity):
    require(re.fullmatch(r"h(en|zh)(96|120)-[a-f0-9]{32}", identity))
    location = ROOT / identity
    plain(location, True)
    require(content(location / "history-fixture") == b"commands")
    require(content(location / "context") == b"empty")
    require(re.fullmatch(rb"\d{1,10}", content(location / "ready")))
    path = location / "recent.sqlite3"
    plain(path)
    for suffix in ("-journal", "-wal", "-shm"):
        sidecar = location / (path.name + suffix)
        if os.path.lexists(sidecar):
            plain(sidecar)
    return path


def verify_database(db, expected, *, clock=False):
    require(db.execute("PRAGMA integrity_check").fetchall() == [("ok",)])
    require(db.execute("PRAGMA user_version").fetchone() == (1,))
    tables = db.execute("SELECT type, name FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*'").fetchall()
    require(tables == [("table", "recent_commands")])
    columns = db.execute("PRAGMA table_xinfo(recent_commands)").fetchall()
    require(columns == [
        (0, "command_id", "TEXT", 1, None, 1, 0),
        (1, "unix_ms", "INTEGER", 1, None, 0, 0),
    ])
    indices = db.execute("PRAGMA index_list(recent_commands)").fetchall()
    require(len(indices) == 1 and indices[0][2:] == (1, "pk", 0))
    key = db.execute("PRAGMA index_info(sqlite_autoindex_recent_commands_1)").fetchall()
    require(key == [(0, 0, "command_id")])
    records = db.execute(
        "SELECT command_id, unix_ms FROM recent_commands ORDER BY unix_ms DESC, command_id"
    ).fetchall()
    require(tuple(row[0] for row in records) == expected)
    now = time.time_ns() // 1_000_000
    require(all(type(stamp) is int for _, stamp in records))
    if clock:
        require(expected in ORDER.values() and records[0][1] == records[1][1]
                and 82_800_000 < records[0][1] - now <= 86_400_000)
    require(all(0 <= now - stamp < 3_600_000 for _, stamp in (records[2:] if clock else records)))
    return len(records)


def read_database(path, expected, *, clock=False):
    with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True, timeout=0)) as db:
        db.execute("PRAGMA trusted_schema=OFF")
        return verify_database(db, expected, clock=clock)


def reject_content(raw, identity, retired=False):
    needles = ["LX_SYNTHETIC_Q_81C7", "HIST-PREVIEW-4BD8", "命令搜索样本", identity, str(ROOT), str(ROOT).replace("\\", "/")]
    if retired:
        needles += ["app.guide", "app.toggle-theme", "app.settings"]
    for value in needles:
        for encoding in ("utf-8", "utf-16-le", "utf-16-be"):
            require(value.encode(encoding) not in raw)
    require(b"\x89PNG\r\n\x1a\n" not in raw)


def committed_frames(data):
    # The command probe starts with a fresh DB, then holds a reader across
    # exactly the tested operation. No previous checkpoint generations or
    # unfinished tail are expected. This is not a general WAL recovery tool.
    # https://www.sqlite.org/fileformat2.html#walformat
    require(32 < len(data) <= LIMIT)
    magic, version, page = struct.unpack_from(">III", data)
    require(magic in (0x377F0682, 0x377F0683) and version == 3_007_000)
    require(512 <= page <= 65536 and page & (page - 1) == 0)
    count, remainder = divmod(len(data) - 32, 24 + page)
    require(count > 0 and remainder == 0)
    words = struct.Struct("<II" if magic == 0x377F0682 else ">II")

    def update(pair, raw):
        a, b = pair
        for left, right in words.iter_unpack(raw):
            a = (a + left + b) & 0xFFFFFFFF
            b = (b + right + a) & 0xFFFFFFFF
        return a, b

    running = update((0, 0), data[:24])
    require(running == struct.unpack_from(">II", data, 24))
    committed = 0
    has_command = False
    for index in range(count):
        frame = 32 + index * (24 + page)
        number, pages = struct.unpack_from(">II", data, frame)
        require(0 < number <= LIMIT // page and pages <= LIMIT // page)
        require(data[frame + 8:frame + 16] == data[16:24])
        payload = data[frame + 24:frame + 24 + page]
        running = update(update(running, data[frame:frame + 8]), payload)
        require(running == struct.unpack_from(">II", data, frame + 16))
        has_command |= b"app.toggle-theme" in payload
        if pages:
            committed += 1
    require(committed > 0 and pages > 0 and has_command)
    return committed


def preference_failure(name, data):
    # The deliberate read lock causes exactly one settings write failure.
    # Only its typed counter row may accompany the SQLite artifacts.
    require(len(data) <= 16*1024)
    number = rb"(0|[1-9][0-9]{0,9})"
    match = re.fullmatch(rb"LexiftNext/v1 day=" + number + rb"\n" + number
                         + rb" preferences " + number + rb" 1 0\n", data)
    require(match)
    day, uptime, handled = map(int,match.groups())
    require(day < 2**32 and uptime < 3_600_000 and 0 < handled < 2**32)
    require(name == f"diagnostics-{day % 5}.log")


def scan(path, phase):
    # During an active reader, Windows reserves byte ranges inside the
    # shared-memory index. Inspect all sidecars after both owners have exited.
    observed = set()
    committed = 0
    diagnostics = 0
    entries = list(path.parent.iterdir())
    require(len(entries) < 48)
    for item in entries:
        if item.name in {"ready", "config.toml", "context", "history-fixture"}:
            continue
        if item.name in {"preview-ready", "preview-returned", "preview-release"}:
            require(content(item) == (b"go" if item.name == "preview-release" else b""))
            continue
        if item.name == "history":
            plain(item, True)
            require(not any(item.iterdir()))
            continue
        require(item.name.startswith("recent.sqlite3") or item.suffix in {".tmp", ".log", ".part"})
        raw = content(item)
        reject_content(raw, path.parent.name, retired=phase in ("empty", "quit"))
        if item.suffix == ".log":
            preference_failure(item.name, raw)
            diagnostics += 1
            require(diagnostics == 1)
            continue
        require(item.name in {"recent.sqlite3", "recent.sqlite3-wal", "recent.sqlite3-shm"})
        observed.add(item.name)
        if item.name == "recent.sqlite3-wal" and phase == "crash":
            committed = committed_frames(raw)
    if phase == "crash":
        require("recent.sqlite3-wal" in observed and "recent.sqlite3-shm" in observed)
    return dict(files=len(observed), commits=committed, scanned=True, diagnostics=diagnostics)


def reader(path):
    # A passive reader keeps the first snapshot live so that the app's
    # next committed command remains in the WAL when its process is killed.
    with closing(sqlite3.connect(path.as_uri() + "?mode=rw", uri=True, timeout=0)) as db:
        db.execute("PRAGMA trusted_schema=OFF")
        verify_database(db, ROWS["guide"])
        require(db.execute("PRAGMA journal_mode=WAL").fetchone() == ("wal",))
        db.execute("BEGIN")
        verify_database(db, ROWS["guide"])
        print("snapshot-open", flush=True)
        require(sys.stdin.readline(32).strip() == "interrupt")
        verify_database(db, ROWS["guide"])
        require(read_database(path, ROWS["live"]) == 2)
        # Only this disposable helper exits without closing the read
        # transaction. A normal close could checkpoint the untested WAL.
        os._exit(0)


def hold_writer(path):
    # BEGIN IMMEDIATE takes the database writer slot without changing a row.
    # Readers stay independent, including the app's count and this verifier.
    with closing(sqlite3.connect(path.as_uri() + "?mode=rw", uri=True, timeout=0)) as db:
        db.execute("PRAGMA trusted_schema=OFF")
        db.execute("BEGIN IMMEDIATE")
        verify_database(db, ROWS["guide"])
        before = db.execute("SELECT unix_ms FROM recent_commands").fetchone()
        print("writer-open", flush=True)
        require(sys.stdin.readline(32).strip() == "release")
        require(scope(path.parent.name) == path)
        require(read_database(path, ROWS["guide"]) == 1)
        require(db.execute("SELECT unix_ms FROM recent_commands").fetchone() == before)
        db.rollback()
        verify_database(db, ROWS["guide"])


def order_seed():
    # Reuse the installer fixture's exact schema with no profile access.
    import base64
    import importlib.util
    source = Path(__file__).resolve().parents[1]/"installation"/"verify-profile.py"
    spec = importlib.util.spec_from_file_location("installation_fixture", source)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute("PRAGMA user_version=1")
        db.execute(module.TABLE)
        later = time.time_ns() // 1_000_000 + 86_400_000
        db.executemany("INSERT INTO recent_commands VALUES (?,?)", [(k, later) for k in reversed(FUTURE)])
        db.commit()
        verify_database(db, FUTURE, clock=True)
        return base64.b64encode(db.serialize()).decode("ascii")


def self_test():
    require(0 < len(order_seed()) <= 65536)
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute("PRAGMA user_version=1")
        db.execute("CREATE TABLE recent_commands(command_id TEXT PRIMARY KEY NOT NULL,"
                   "unix_ms INTEGER NOT NULL) STRICT, WITHOUT ROWID")
        db.execute("INSERT INTO recent_commands VALUES ('app.guide',?)", (time.time_ns() // 1_000_000,))
        verify_database(db, ROWS["guide"])
        db.execute("CREATE TABLE unexpected(payload TEXT)")
        try:
            verify_database(db, ROWS["guide"])
        except ValueError:
            pass
        else:
            raise ValueError("schema negative control")
    sample = bytearray(32 + 24 + 512)
    struct.pack_into(">II", sample, 32, 2, 2)
    sample[-16:] = b"app.toggle-theme"
    # Two fixed vectors calculated independently of this reader.
    for magic, header, frame in (
        (0x377F0682, "D4CB03138CA4DAB8", "81D930706E6C37BC"),
        (0x377F0683, "1604CAD7BCDDA490", "8B65424318F76194"),
    ):
        struct.pack_into(">III", sample, 0, magic, 3_007_000, 512)
        sample[24:32] = bytes.fromhex(header)
        sample[48:56] = bytes.fromhex(frame)
        require(committed_frames(sample) == 1)
    for invalid in (sample[:32], sample[:-1], bytes(len(sample))):
        try:
            committed_frames(invalid)
        except ValueError:
            continue
        raise ValueError("WAL negative control")
    for value in [b"LX_SYNTHETIC_Q_81C7", "命令搜索样本".encode("utf-16-le"), b"app.guide"]:
        try:
            reject_content(value, "test-profile", True)
        except ValueError:
            continue
        raise ValueError("content negative control")
    report = b"LexiftNext/v1 day=20002\n1300 preferences 6 1 0\n"
    preference_failure("diagnostics-2.log", report)
    for file in ("diagnostics-0.log","stranger.log","diagnostics-02.log"):
        try:
            preference_failure(file, report)
        except ValueError:
            continue
        raise ValueError("unexpected diagnostic file")
    for invalid in (report + b"path", report[:-1], report + report,
                    report.replace(b"preferences",b"dispatch"), report.replace(b"1 0",b"2 0"),
                    report.replace(b"1 0",b"1 1"), report.replace(b"1300",b"01300"),
                    report.replace(b" 6 ",b" 4294967296 "), report.replace(b" 6 ",b" app.guide "),
                    report.replace(b"20002",b"4294967297"), report.replace(b"\n",b"\r\n")):
        try:
            preference_failure("diagnostics-2.log",invalid)
        except ValueError:
            continue
        raise ValueError("unexpected diagnostic contents")
    return dict(checked=True)


def run():
    if sys.argv[1:] == ["--check"]:
        return self_test()
    phase, identity = sys.argv[1:]
    path = scope(identity)
    if phase in ORDER:
        count = read_database(path, ORDER[phase], clock=True)
        return dict(rows=count, **scan(path, phase))
    if phase == "reader":
        return reader(path)
    if phase == "writer":
        return hold_writer(path)
    if phase == "crash":
        # Do not open SQLite before the app has recovered its own database.
        return scan(path, phase)
    records = read_database(path, ROWS[phase])
    return dict(rows=records, **({} if phase == "live" else scan(path, phase)))


if __name__ == "__main__":
    try:
        if sys.argv[1:] == ["--order-seed"]:
            print(order_seed())
        else:
            print(json.dumps(run()))
    except (OSError, KeyError, ValueError, TypeError, sqlite3.Error, struct.error):
        sys.exit("Command history fixture invariant failed")
