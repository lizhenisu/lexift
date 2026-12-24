"""Check a bounded edit sequence against the first independently decoded stroke."""
from pathlib import Path
import hashlib
import importlib.util
import json
from math import hypot
import re
import sys
import struct
import zlib

SPEC = importlib.util.spec_from_file_location("samples", Path(__file__).with_name("pixels.py"))
SAMPLES = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(SAMPLES)
PNG = SAMPLES.PNG
ORDER = (1, 2, 3, 4, 5, 4, 3, 2, 1, 0, 1, 2, 3, 4, 5, 5)
W, H = 400, 240


def rectangle(x, y, margin):
    # Default corners are quarter circles of radius 21. Measure from
    # pixel centers to the 158 x 88 inner rectangle, then offset by 21.
    dx = max(0, abs(x + 0.5 - 200) - 79)
    dy = max(0, abs(y + 0.5 - 120) - 44)
    return abs(hypot(dx, dy) - 21) <= margin


def inspect_stroke(raw):
    # BGRA bytes obtained through GDI+. Require the exact unedited image
    # outside a narrow stroke corridor and solid red along all four edges.
    if len(raw) != 4 * W * H:
        raise ValueError("length")
    frame = bytearray(len(raw))
    red = changed = core = 0
    for y in range(H):
        for x in range(W):
            start = (y * W + x) * 4
            b, g, r, a = raw[start:start + 4]
            rgba = bytes((r, g, b, a))
            frame[start:start + 4] = rgba
            if rgba == SAMPLES.source(x, y):
                continue
            # 6 px on each side plus subpixel placement and antialiasing.
            if a != 255 or not rectangle(x, y, 8):
                raise ValueError("outside")
            changed += 1
            if r > 190 and g < 110 and b < 95:
                red += 1
                if ((y in (55, 185) and 118 <= x <= 282)
                        or (x in (100, 300) and 73 <= y <= 167)):
                    core += 1
    if red < 5400 or changed < 6500 or core != 520:
        raise ValueError("stroke")
    return bytes(frame), changed


def overlap(i, source, target):
    """Integer length of intersection with each covered source pixel."""
    left, right = i * source, (i + 1) * source
    for j in range(left // target, (right - 1) // target + 1):
        yield j, min(right, (j + 1) * target) - max(left, j * target)


def downscale(image, width, height):
    # The crop excludes the semitransparent strip. Transparent black and
    # opaque RGBA already have the correct premultiplied values.
    w, h = width // 2, (height + 1) // 2
    xs = [tuple(overlap(x, width, w)) for x in range(w)]
    area = width * height
    output = bytearray()
    for y in range(h):
        ys = tuple(overlap(y, height, h))
        for column in xs:
            sums = [0, 0, 0, 0]
            for sx, ax in column:
                for sy, ay in ys:
                    pos = (sy * width + sx) * 4
                    pixel = image[pos:pos + 4]
                    if pixel[3] not in (0, 255):
                        raise ValueError("unexpected alpha")
                    for channel, value in enumerate(pixel):
                        sums[channel] += value * ax * ay
            r, g, b, a = [(total + area // 2) // area for total in sums]
            output += bytes(min(255, (c * 255 + a // 2) // a) if a else 0 for c in (r, g, b))
            output.append(a)
    return w, h, bytes(output)


def sequence(stroke, width):
    if not 318 <= width <= 322:
        raise ValueError("crop")
    source = b"".join(SAMPLES.source(x, y) for y in range(H) for x in range(W))
    cropped = b"".join(stroke[4 * ((y + 1) * W - width):4 * (y + 1) * W] for y in range(H))
    rotated = bytearray()
    inverted = bytearray()
    for y in range(width):
        for x in range(H):
            p = 4 * ((H - x - 1) * width + y)
            pixel = cropped[p:p + 4]
            rotated += pixel
            if pixel[3]:
                inverted.extend(255 - value for value in pixel[:3])
                inverted.append(pixel[3])
            else:
                inverted.extend(bytes(4))
    return [(W, H, source), (W, H, stroke), (width, H, cropped),
            (H, width, bytes(rotated)), (H, width, bytes(inverted)), downscale(inverted, H, width)]


def select_frame(frame):
    width, height, pixels = frame
    if len(pixels) != width * height * 4:
        raise ValueError("dimensions")

    def reference(x, y):
        pos = 4 * (y * width + x)
        return pixels[pos:pos + 4]

    PNG.WIDTH, PNG.HEIGHT, PNG.expected = width, height, reference
    PNG.STRIDE = width * 4
    PNG.IHDR = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)


def pin_steps(stroke, width):
    """A left crop that passes through the ink, with and without marks."""
    if not 278 <= width <= 282:
        raise ValueError("pin crop")
    source = b"".join(SAMPLES.source(x, y) for y in range(H) for x in range(W))

    def right_edge(raw):
        return width, H, b"".join(raw[4 * ((y + 1) * W - width):4 * (y + 1) * W] for y in range(H))

    full, plain = (W, H, stroke), (W, H, source)
    shown, hidden = right_edge(stroke), right_edge(source)
    if shown == hidden or not any(shown[2][4 * y * width:4 * (y * width + 1)] !=
                                   hidden[2][4 * y * width:4 * (y * width + 1)] for y in range(H)):
        raise ValueError("stroke did not cross crop")
    # Visible full and cut, hidden copy/save, show, undo twice,
    # redo twice, close and restore the pin in a new editor.
    return (full, shown, hidden, hidden, shown, full, plain, full, shown, shown)


def verify(identity, width, *, pin=False):
    if not re.fullmatch(r"p(en|zh)(96|120)-[0-9a-f]{32}", identity):
        raise ValueError("identity")
    folder = SAMPLES.ROOT / "target/m3/profiles" / identity
    if folder.resolve(strict=True) != folder or not folder.is_dir():
        raise ValueError("scope")

    def receipt(name):
        path = folder / name
        if path.resolve(strict=True) != path or not path.is_file() or path.stat().st_size > 2_000_000:
            raise ValueError("file")
        return path.read_bytes()

    stroke, changed = inspect_stroke(receipt("sequence-stroke.bgra"))
    if pin:
        outputs = pin_steps(stroke, int(width))
    else:
        frames = sequence(stroke, int(width))
        outputs = [frames[level] for level in ORDER]
    compared = 0
    proofs = []
    for i, frame in enumerate(outputs):
        select_frame(frame)
        digest = PNG.decode(receipt(f"sequence-{i}.png"))
        proofs.append(digest)
        compared += frame[0] * frame[1]
    return dict(frames=len(proofs), pixels=compared, changed=changed, rgba=proofs)


def self_test():
    raw = bytearray()
    for y in range(H):
        for x in range(W):
            r, g, b, a = (230, 48, 68, 255) if rectangle(x, y, 6) else SAMPLES.source(x, y)
            raw.extend((b, g, r, a))
    stroke, _ = inspect_stroke(raw)
    raw[0] ^= 1
    try:
        inspect_stroke(raw)
    except ValueError as problem:
        if problem.args != ("outside",):
            raise
    else:
        raise ValueError("negative control")
    for width in (319, 320):
        chain = sequence(stroke, width)
        final = chain[-1]
        if final[:2] != (120, 160) or final[2][:4] != bytes((196, 148, 39, 255)):
            raise ValueError("corner")
        if final[2][4 * (120 * 60 + 60):4 * (120 * 60 + 61)] != bytes(4):
            raise ValueError("hole")
        select_frame(final)
        image = SAMPLES.fixture()
        if PNG.decode(image) != hashlib.sha256(final[2]).hexdigest():
            raise ValueError("decode")
        # Same dimensions, but an independently transformed reference must
        # still reject a single altered color channel.
        select_frame((120, 160, b"\x00" + final[2][1:]))
        try:
            PNG.decode(image)
        except ValueError as problem:
            if problem.args != ("rgba",):
                raise
        else:
            raise ValueError("color control")
    for width in (278, 280, 282):
        steps = pin_steps(stroke, width)
        visible, hidden = steps[1], steps[2]
        for actual, wrong in ((visible, hidden), (hidden, visible)):
            select_frame(actual)
            image = SAMPLES.fixture()
            if PNG.decode(image) != hashlib.sha256(actual[2]).hexdigest():
                raise ValueError("pin decode")
            select_frame(wrong)
            try:
                PNG.decode(image)
            except ValueError as problem:
                if problem.args != ("rgba",):
                    raise
            else:
                raise ValueError("visibility control")
    return dict(frames=len(ORDER), checks=5, pin_frames=len(steps), pin_controls=6)


if __name__ == "__main__":
    try:
        if sys.argv[1:] == ["--check"]:
            result = self_test()
        elif sys.argv[1:2] == ["--pin"]:
            result = verify(*sys.argv[2:], pin=True)
        else:
            result = verify(*sys.argv[1:])
        print(json.dumps(result))
    except (OSError, ValueError, TypeError, struct.error, zlib.error):
        sys.exit("Controlled edit sequence verification failed")
