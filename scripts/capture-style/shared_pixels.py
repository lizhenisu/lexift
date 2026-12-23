"""Check one new same-session quick-save output against the controlled screen."""

import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import stat
import struct
import sys
import zlib


ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("document", ROOT / "scripts/scrolling/check.py")
DOCUMENT = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(DOCUMENT)


def verify(profile, folder, leaf, axis, start, end, checksum):
    if not re.fullmatch(r"o(?:en|zh)(?:96|120)-[0-9a-f]{32}", profile):
        raise ValueError("profile")
    if folder not in ("exports", "exports 2") or not re.fullmatch(
        r"文档 2\.0-[0-9]{8}-[0-9]{6}-[0-9]{3}(?:-[2-9])?\.png", leaf
    ):
        raise ValueError("name")
    path = ROOT
    for part in ("target", "m3", "profiles", profile, folder, leaf):
        path /= part
        meta = path.lstat()
        if stat.S_ISLNK(meta.st_mode) or getattr(meta, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT:
            raise ValueError("link")
        if part != leaf and not stat.S_ISDIR(meta.st_mode):
            raise ValueError("directory")
    if not stat.S_ISREG(meta.st_mode) or meta.st_nlink != 1 or not 0 < meta.st_size <= 12_000_000:
        raise ValueError("unexpected output")
    with path.open("rb") as stream:
        if not os.path.samestat(os.fstat(stream.fileno()), meta):
            raise ValueError("changed output")
        packed = stream.read(meta.st_size + 1)
    if len(packed) != meta.st_size or hashlib.sha256(packed).hexdigest() != checksum.lower():
        raise ValueError("wrong digest")
    DOCUMENT.configure(axis, int(start), int(end))
    png = DOCUMENT.PNG
    return {"rgba": png.decode(packed), "width": png.WIDTH, "height": png.HEIGHT, "pixels": png.WIDTH * png.HEIGHT}


def controls():
    results = []
    for axis in ("Vertical", "Horizontal"):
        for start, end in ((97, 97), (240, 361)):
            DOCUMENT.configure(axis, start, end)
            results.append(DOCUMENT.PNG.self_test())
    if len(set(results)) != 4:
        raise ValueError("ambiguous references")
    return {"observations": len(results)}


if __name__ == "__main__":
    try:
        print(json.dumps(controls() if sys.argv[1:] == ["--check"] else verify(*sys.argv[1:])))
    except (ValueError, OSError, TypeError, zlib.error, struct.error):
        sys.exit("shared quick-save output mismatch")
