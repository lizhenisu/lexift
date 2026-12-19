"""Verify same-session recovery after real Windows file conflicts."""
import hashlib
import json
import re
import sys

from verify import BASE, inspect, require


def review(stamp):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "run ID")
    folder = BASE / stamp
    log = (folder / "native.log").read_text(encoding="utf8").splitlines()
    require(log == [
        "passed source mp4",
        "passed late-lock copy",
        "passed late-lock clip",
        "passed late-lock share",
        "passed missing-directory retry",
        "passed protected-output direct",
        "passed protected-output converted",
        "passed protected-output animated",
        "passed changed-target same-file retry",
        "passed immutable-source and retirement",
        "passed release",
    ], "incomplete storage probe")
    root = folder / "media"
    staged = {"direct": "asset.mp4", "converted": "asset.mp4", "animated": "asset.gif",
              "changed": "asset.mp4"}
    names = {"source.mp4", "copy.mp4", "clip.mp4", "share.gif", "retry", "scratch", *staged}
    require({p.name for p in root.iterdir()} == names, "main directory leak")
    require(not any((root / "scratch").iterdir()), "private artifact retained")
    require({p.name for p in (root / "retry").iterdir()} == {"late.mp4"}, "retry leak")
    for directory, asset in staged.items():
        require({p.name for p in (root / directory).iterdir()} == {asset}, "staging leak")
    for phase in ("writing", "sealed"):
        interrupted = json.loads((folder / f"exit-{phase}.json").read_text(encoding="utf8"))
        require(interrupted["phase"] == phase and interrupted["private_files"] == 1 and
                interrupted["bytes_before"] >= (4096 if phase == "writing" else 100) and
                interrupted["abnormal"] and interrupted["remaining"] == 0 and
                not any((folder / f"hold-{phase}").iterdir()), "abnormal process retirement")
    rows = []
    identical = set()
    for name, tag in (("source.mp4", "source"), ("copy.mp4", "copy"), ("clip.mp4", "crop"),
                      ("share.gif", "crop"), ("retry/late.mp4", "copy"),
                      ("direct/asset.mp4", "copy"), ("converted/asset.mp4", "crop"),
                      ("animated/asset.gif", "crop"), ("changed/asset.mp4", "copy")):
        path = root / name
        require(0 < path.stat().st_size <= 16*1024*1024, "implausible size")
        row = inspect(path, tag, 30, path.suffix == ".gif")
        if tag in ("source", "copy"):
            with path.open("rb") as src:
                row["sha256"] = hashlib.file_digest(src, "sha256").hexdigest()
            identical.add(row["sha256"])
        rows.append(row)
    require(len(identical) == 1, "non-identical direct copy")
    with (folder / "storage.json").open("x", encoding="utf8") as output:
        json.dump(rows, output)
    print(json.dumps(dict(decoded=len(rows), frames=sum(r["frames"] for r in rows),
                          identity_matches=4, late_locks=3, forced_exits=2, protected_outputs=3,
                          changed_target_retry=1)))


if __name__ == "__main__":
    review(sys.argv[1])
