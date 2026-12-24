"""Independently compare bounded outputs of the private legacy image adapter."""
import argparse
from hashlib import sha256
import importlib.util
import json
from pathlib import Path
import re
import stat
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from archive import BASE, confined, require

SPEC = importlib.util.spec_from_file_location("samples", HERE.parent / "picture-ui/pixels.py")
SAMPLES = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(SAMPLES)
SOURCE = b"".join(SAMPLES.source(x, y) for y in range(240) for x in range(400))
require(sha256(SOURCE).hexdigest() == "6546da50d44be2566dd44bbd57f7de0dab710973b6d13fe98ed3c750c095f943",
        "fixture identity")


def associated(raw):
    pixels = bytearray(raw)
    for i in range(0, len(pixels), 4):
        alpha = pixels[i+3]
        for j in range(i, i+3):
            pixels[j] = (pixels[j]*alpha+127)//255
    return bytes(pixels)


def validate(raw, expected):
    require(raw == expected, "pixel mismatch")
    return dict(pixels=len(raw)//4, premultiplied_sha256=sha256(raw).hexdigest())


def exact(path, length):
    confined(path)
    entry = path.lstat()
    require(stat.S_ISREG(entry.st_mode) and entry.st_nlink == 1 and entry.st_size == length, "file identity")
    with path.open("rb") as stream:
        data = stream.read(length + 1)
    require(len(data) == length, "changed length")
    return data


def raster(operation):
    if operation == "source":
        return 400, 240, SOURCE
    require(operation == "rotate", "unknown operation")
    # Forward map the independent source, separate from the inverse lookup
    # used by the Next PNG checker. Zoom only affects the client area.
    turned = bytearray(len(SOURCE))
    for y in range(240):
        for x in range(400):
            source = (y * 400 + x) * 4
            dest = (x * 240 + 239 - y) * 4
            turned[dest:dest+4] = SOURCE[source:source+4]
    return 240, 400, bytes(turned)


def verify(identity, channel, operation="source"):
    require(re.fullmatch(r"[0-9a-f]{32}", identity), "bad identity")
    root = confined(BASE / "runs" / identity)
    require(exact(root / "permit", 32) == identity.encode("ascii"), "not armed")
    items = list(confined(root / "pixels").iterdir())
    w, h, expected = raster(operation)
    require(len(items) == 1 and items[0].name == f"00-{channel}-{w}-{h}.rgba", "unexpected output")
    return validate(exact(items[0], len(expected)), associated(expected))


def checks():
    expected = associated(SOURCE)
    require(expected[:4] == bytes((128, 0, 128, 128)), "alpha")
    validate(expected, expected)
    width, height, turned = raster("rotate")
    require((width, height) == (240, 400) and turned[956:960] == SOURCE[:4], "turn geometry")
    for raw in (SOURCE, expected[4:], expected + bytes(4), expected[:4]+bytes(4)+expected[8:],
                expected[:-1] + bytes(1), associated(turned)):
        try:
            validate(raw, expected)
        except RuntimeError as issue:
            if str(issue) != 'pixel mismatch':
                raise
            continue
        raise ValueError("negative control")
    return dict(negative=6, source=sha256(SOURCE).hexdigest())


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--session")
    parser.add_argument("--channel", choices=["copy", "save"], default="copy")
    parser.add_argument("--operation", choices=["source", "rotate"], default="source")
    args = parser.parse_args()
    try:
        print(json.dumps(checks() if args.check else verify(args.session, args.channel, args.operation)))
    except (OSError, ValueError, TypeError, RuntimeError):
        sys.exit("Image comparison rejected")
