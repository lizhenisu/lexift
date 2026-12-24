"""In-memory positive and negative controls. No windows, profiles or persistent files."""
from hashlib import sha256
import json
import struct
import zlib


def encode(*values):
    return b"".join(json.dumps(value).encode() + b"\r\n" for value in values)


def png(width, height, pixels):
    def chunk(kind, content):
        return struct.pack(">I", len(content)) + kind + content + struct.pack(">I", zlib.crc32(kind + content))

    image = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    data = b"".join(b"\0" + pixels[i:i+width*4] for i in range(0, len(pixels), width*4))
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", image) + chunk(b"IDAT", zlib.compress(data)) + chunk(b"IEND", b"")


def check(audit):
    binary = "F" * 64
    docs = {}
    positive = negative = 0

    def begin(mode, scales):
        docs.clear()
        late = mode == "late"
        docs["setup.json"] = encode({"language": "zh", "cycles": 0, "owner": "controlled", "physical_source": "fixture HWND",
                                     "hash": binary, "fixture": "C" * 64, "audit": mode, "dpi": scales[0] if late else 0})
        phase = "recognize" if late else "freeze"
        docs["timing.jsonl"] = encode(*({"stage": f"audit-{i}-{phase}", "visible_ms": 40.5, "dpi": scale}
                                        for i, scale in enumerate(scales, 1)))
        docs["result.json"] = encode({"status": "passed", "requests": int(late), "user_desktop": False, "idle": False})
        docs["requests.jsonl"] = b""
        docs["slots.jsonl"] = encode(*({"id": i, "files": ["input.png"]} for i in (2, 1)))

    def passes():
        nonlocal positive
        result = audit.replay(docs.__getitem__, binary, False)
        docs["verified.json"] = encode(result)
        audit.replay(docs.__getitem__, binary, True)
        positive += 1

    def rejects(**changes):
        nonlocal negative
        try:
            audit.replay((docs | changes).__getitem__, binary, True)
        except ValueError:
            negative += 1
            return
        raise AssertionError("damaged evidence accepted")

    for axis in ("x", "y"):
        for corner in ("none", "low-start", "high-start", "low-end", "high-end"):
            gap = corner != "none"
            begin("gap" if gap else "seam", [120, 96])
            u, v = (160, 112) if gap else (379, 113)
            w, h = (u, v) if axis == "x" else (v, u)
            cut = 80 if gap else 160
            clips = []
            for side, start, end, dpi in (("low", 0, cut, 120), ("high", cut, u, 96)):
                first = 40 if side + "-start" == corner else 0
                last = v - 40 if side + "-end" == corner else v
                a, b = (start, first) if axis == "x" else (first, start)
                c, d = (end, last) if axis == "x" else (last, end)
                clips.append({"dpi": dpi, "x": a, "y": b, "w": c-a, "h": d-b})
            area = {"width": w, "height": h, "negative": True, "axis": axis, "missing": corner, "clips": clips}
            events = []
            for i, tones in enumerate((("584676", "24465B"), ("57724F", "C27334"))):
                colors = [bytes.fromhex(s + "FF") for s in tones]
                pixels = bytearray()
                white = None
                for y in range(h):
                    for x in range(w):
                        a, b = (x, y) if axis == "x" else (y, x)
                        high = a >= cut
                        absent = (corner.startswith("high" if high else "low") and
                                  ((corner.endswith("start") and b < 40) or (corner.endswith("end") and b >= v-40)))
                        if absent:
                            white = len(pixels)
                        pixels.extend(b"\xff" * 4 if absent else colors[high])
                raw = png(w, h, pixels)
                docs[f"input-{i+1}.png"] = raw
                events.append({"id": i+1, "from": (120, 96)[i], "to": (96, 120)[i], "area": area,
                               "before": i, "after": 1-i, "empty": True, "requests": 0, "hash": sha256(raw).hexdigest().upper()})
            docs["region.jsonl"] = encode(*events)
            passes()

            def damage(raw):
                # Rehash the altered PNG. A hash-only checker would miss it.
                changed = dict(events[1], hash=sha256(raw).hexdigest().upper())
                rejects(**{"region.jsonl": encode(events[0], changed), "input-2.png": raw})

            edge = 4 * (cut if axis == "x" else cut * w)
            for offset in (edge, edge + 3, white if gap else len(pixels)-4):
                altered = pixels.copy()
                altered[offset] ^= 1
                damage(png(w, h, altered))
            damage(docs["input-1.png"])
            rejects(**{"region.jsonl": encode(events[0], dict(events[1], after=1))})
    begin("late", [96, 96, 96])
    cancelled = ["cancelled", "held", "release", "stale-return"]
    docs["slots.jsonl"] = encode({"id": 3, "files": ["current-return", "held", "release"]},
                                 {"id": 2, "files": cancelled}, {"id": 1, "files": cancelled})
    events = []
    for i, phase, active in [(1, "held", 1), (1, "hotkey", 0), (1, "stale-return", 0), (2, "held", 2),
                             (2, "close", 0), (3, "held", 3), (2, "stale-return", 3)]:
        events.append({"id": i, "phase": phase, "active": active, "foreground": True, "requests": 0})
    events.extend([{"id": 3, "phase": "current-return"},
                   {"id": 3, "phase": "translated", "active": 0, "foreground": True, "requests": 1}])
    docs["region.jsonl"] = encode(*events)
    request = dict(source="AUTO", target="ZH-HANS", status=200, input=sha256(b"Morning light").hexdigest())
    docs["requests.jsonl"] = encode(request)
    passes()
    for altered in (dict(request, input="0" * 64), dict(request, status=408), dict(request, target="EN-US")):
        rejects(**{"requests.jsonl": encode(altered)})
    for altered in (b"", encode(request, request)):
        rejects(**{"requests.jsonl": altered})
    rejects(**{"region.jsonl": encode(*events[:5], events[6], events[5], *events[7:])})
    for fields in ({"active": 0}, {"foreground": False}, {"requests": 1}, {"id": 3}):
        rejects(**{"region.jsonl": encode(*events[:6], dict(events[6], **fields), *events[7:])})
    rejects(**{"slots.jsonl": encode({"id": 1, "files": cancelled})})
    rejects(**{"result.json": encode({"status": "failed"})})
    rejects(**{"verified.json": encode({"status": "passed"})})
    return {"memory_only": True, "accepted": positive, "rejected": negative}
