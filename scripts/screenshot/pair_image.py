"""Two distinct owned HWNDs, one physical mask. Validate both exported PNGs byte for byte."""
from functools import lru_cache
from hashlib import sha256
import importlib.util
import json
from pathlib import Path
import re
import struct
import sys
import zlib


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).parent / path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


mask = load("mask", "check-mask.py")
png = load("controlled", "../export/verify.py")
require, same = mask.require, mask.same


def cards(plan):
    a, b = plan["parts"]
    w, h = plan["w"], plan["h"]
    require(type(plan["negative"]) is bool and type(w) is int and type(h) is int
            and 0 < w <= 8192 and 0 < h <= 8192 and w*h <= 16777216, "extent")
    require([a["dpi"], b["dpi"]] == [96,120], "DPI pair")
    require(min(a["x"], b["x"]) == min(a["y"], b["y"]) == 0 and
            max(a["x"]+a["w"], b["x"]+b["w"]) == w and max(a["y"]+a["h"], b["y"]+b["h"]) == h, "union")
    require(a["x"]+a["w"] <= b["x"] or b["x"]+b["w"] <= a["x"] or
            a["y"]+a["h"] <= b["y"] or b["y"]+b["h"] <= a["y"], "overlap")
    data = []
    for part in (a, b):
        require(all(type(part[key]) is int for key in ("x", "y", "w", "h", "dpi"))
                and part["w"] >= 800 and part["h"] >= 600, "window bounds")
        left, top, width, height = (part[key] for key in ("x", "y", "w", "h"))
        dpi = part["dpi"]
        tw, th = 440*dpi//96, (102*dpi + 48)//96
        x, y = (width-tw)//2 - 28, (height-th)//3 - 28
        solid = bytes.fromhex(mask.COLORS[dpi][1:]+"ff")*width
        cut = solid[:x*4] + bytes((tw+56)*4) + solid[(x+tw+56)*4:]
        data.append((left, top, width, height, y, th+56, solid, cut))
    return data


def inflate(data, w, h):
    require(data[:8] == png.SIGNATURE, "signature")
    compressed = bytearray()
    pos = 8
    while True:
        length, kind = struct.unpack_from(">I4s", data, pos)
        stop = pos + 8 + length
        payload = data[pos+8:stop]
        require(zlib.crc32(kind + payload) == struct.unpack_from(">I", data, stop)[0], "CRC")
        if pos == 8:
            require(kind == b"IHDR" and payload == struct.pack(">IIBBBBB",w,h,8,6,0,0,0), "RGBA dimensions")
        elif kind == b"IDAT":
            compressed.extend(payload)
        elif kind == b"IEND":
            require(length == 0 and stop + 4 == len(data), "trailing bytes")
            break
        else:
            require(kind[0] & 32, "unsupported PNG chunk")
        pos = stop + 4
    expected = (4*w+1)*h
    reader = zlib.decompressobj()
    raw = reader.decompress(compressed, expected+1)
    require(len(raw) == expected and reader.eof and not reader.unused_data, "PNG stream")
    return raw


def verify_image(data, plan):
    layers = cards(plan)
    w, h = plan["w"], plan["h"]
    raw = inflate(data, w, h)

    @lru_cache(maxsize=24)
    def unfilter(method, payload, prior):
        require(0 <= method <= 4, "filter")
        if not method:
            return payload
        row = bytearray(payload)
        for i, value in enumerate(row):
            a, c = (row[i-4], prior[i-4]) if i >= 4 else (0, 0)
            row[i] = (value + png.predictor(method, a, prior[i], c)) & 255
        return bytes(row)

    digest = sha256()
    last = bytes(w*4)
    for y in range(h):
        offset = y * (w*4 + 1)
        row = unfilter(raw[offset], raw[offset+1:offset+1+w*4], last)
        expected = bytearray(w*4)
        for left, top, width, height, ty, th, solid, cut in layers:
            if top <= y < top+height:
                expected[left*4:(left+width)*4] = cut if ty <= y-top < ty+th else solid
        require(row == expected, "window color, hole, uncovered gap or alpha")
        digest.update(row)
        last = row
    return digest.hexdigest()


def replay(fetch, binary, final):
    require(re.fullmatch("[A-F0-9]{64}", binary), "binary")
    setup = mask.one(fetch("setup.json"))
    require(setup["locale"] in ("zh", "en") and type(setup["ambient_conflict"]) is bool, "launch")
    same(setup, {"sha": binary, "locale": setup["locale"], "suite": "OcrMask",
                 "source": "generated HWND", "clipboard": "isolated", "ambient_conflict": setup["ambient_conflict"]}, "isolation")
    runs = mask.rows(fetch("mask-pair.jsonl"))
    order = [run["first"] for run in runs]
    require(order in ([96,120], [120,96]), "two directions")
    plan = runs[0]["plan"]
    checks, receipts, hashes = [], [], []
    for scale, row in zip(order, runs):
        image = fetch(f"pair-{scale}.png")
        same(row, {"first": scale, "second": 216-scale, "plan": plan, "fresh": True,
                   "hash": sha256(image).hexdigest().upper()}, "second window, direction or fresh export")
        hashes.append(verify_image(image, plan))
        checks.extend({"stage": f"{scale}-pair-{phase}", "empty": True, "no_copy": True}
                      for phase in ("first-hole", "both-holes"))
        receipts.append({"stage": f"{scale}-pair-add-second", "copied_to_fixture": True,
                         "fresh": True, "digest_match": True, "system_clipboard": False})
    same(mask.rows(fetch("mask-pair-events.jsonl")), checks, "missing blank result")
    same(mask.rows(fetch("ocr.jsonl")), receipts, "copy identity")
    require(hashes[0] == hashes[1], "direction changed image")
    result = {"binary": binary, "locale": setup["locale"], "order": order, "rgba": hashes[0],
              "pixels_per_image": plan["w"] * plan["h"], "negative": plan["negative"],
              "gap": plan["w"]*plan["h"] - sum(p["w"]*p["h"] for p in plan["parts"])}
    if final:
        same(mask.one(fetch("result.json")), {"status": "passed", "suite": "OcrMask", "outputs": 2, "dpi": order}, "final state")
        same(mask.one(fetch("pair-verified.json")), result, "summary")
    return result


def check():
    plan = dict(w=1700, h=640, negative=True, parts=[
        dict(dpi=96,x=0,y=20,w=800,h=620), dict(dpi=120,x=800,y=0,w=900,h=640)])
    raw = bytearray()
    for y in range(640):
        left = bytearray(bytes.fromhex("24465bff")*800 if y >= 20 else bytes(3200))
        right = bytearray(bytes.fromhex("584676ff")*900)
        if 164 <= y < 322:
            left[152*4:648*4] = bytes(496*4)
        if 142 <= y < 326:
            right[147*4:753*4] = bytes(606*4)
        raw.extend(b"\0" + left + right)

    def chunk(kind, data):
        return struct.pack(">I",len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind+data))

    def wrap(pixels):
        return (png.SIGNATURE + chunk(b"IHDR", struct.pack(">IIBBBBB",1700,640,8,6,0,0,0))
                + chunk(b"IDAT",zlib.compress(pixels, 1)) + chunk(b"IEND",b""))

    digest = verify_image(wrap(raw), plan)
    # Reverse real PNG filters across two row transitions and two uniform
    # runs. Work from original pixels so sub/upper predictors stay independent.
    trial = raw.copy()
    for method, y in enumerate((1,20,142,164), 1):
        start = y*6801
        trial[start] = method
        for i in range(6800):
            offset = start+1+i
            a = raw[offset-4] if i >= 4 else 0
            b = raw[offset-6801]
            c = raw[offset-6805] if i >= 4 else 0
            d = min((a,b,c), key=lambda n: abs(a+b-c-n))
            trial[offset] = (raw[offset] - (a,b,(a+b)//2,d)[method-1]) % 256
    require(verify_image(wrap(trial), plan) == digest, "filter controls")
    rejected = 0
    for x, y, component in ((1,1,3), (800,100,1), (151,164,0), (152,164,3), (1552,325,0), (1553,325,3)):
        index = y*6801 + 1 + 4*x + component
        raw[index] ^= 1
        try:
            verify_image(wrap(raw), plan)
        except mask.Invalid:
            rejected += 1
        else:
            raise AssertionError("changed RGBA accepted")
        raw[index] ^= 1
    return {"memory_only": True, "accepted": 2, "rejected": rejected}


if __name__ == "__main__":
    try:
        if sys.argv[1:] == ["--check"]:
            print(json.dumps(check()))
        else:
            operation, stamp, binary = sys.argv[1:]
            require(operation in ("--verify", "--measure"), "operation")
            print(json.dumps(replay(lambda name: mask.read(stamp, name), binary, operation == "--verify")))
    except mask.Invalid as error:
        sys.exit(f"invalid paired mask ({error})")
    except (OSError, ValueError, KeyError, TypeError, IndexError, struct.error, zlib.error, RecursionError, OverflowError):
        sys.exit("missing or malformed paired evidence")
