"""Independent check of the Unicode and atomic publication variants."""
import hashlib
import json
import re
import sys

from verify import BASE, inspect, require


def review(stamp):
    require(re.fullmatch(r"\d{8}T\d{6}\.\d{7}Z", stamp), "run ID")
    folder = BASE / stamp
    native = (folder / "native.log").read_text(encoding="utf8").splitlines()
    require(native[-1] == "passed release", "incomplete release")
    require("passed publication extension=6 locked=1 identity=1 retry=1" in native,
            "missing fault injection")
    root = folder / "publication"
    mp4 = root / ("录制片段" * 18 + " 中文 和 空格.Mp4")
    gif = root / "录制-GIF-导出.GiF"
    sentinel = root / "prior-target"
    require(set(root.iterdir()) == {mp4, gif, sentinel}, "unpublished residue")
    require(sentinel.read_bytes() == b"AAAA", "previous target lost")
    digest = None
    for path in (folder / "media" / "source-30.mp4", mp4):
        with path.open("rb") as stream:
            current = hashlib.file_digest(stream, "sha256").digest()
        require(digest is None or current == digest, "published MP4 mismatch")
        digest = current
    output = [inspect(mp4, "copy", 30, False), inspect(gif, "crop", 30, True)]
    for row in output:
        del row["name"]
    with (folder / "publication.json").open("x", encoding="utf8") as stream:
        json.dump({"file_checks": 2, "exact_copy": True, "products": output}, stream)
    print("publication verification passed 2 products and Unicode paths")


if __name__ == "__main__":
    review(sys.argv[1])
