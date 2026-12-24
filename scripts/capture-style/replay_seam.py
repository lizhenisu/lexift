"""Independent checks for the physical seam in one H-15/H-16 process."""
from hashlib import sha256
import re
import struct
import zlib


def require(value):
    if not value:
        raise ValueError("invalid cross-display replay")


def card(dpi, palette):
    return bytes.fromhex({96: ("24465B", "C27334"), 120: ("584676", "57724F")}[dpi][palette]) + b"\xff"


def trace(dpi):
    other = 216 - dpi
    # Start host, output host, physical width, height, palette, actions.
    return {
        "original": (dpi, other, 452, 204, 0, f"start-{dpi}-0 release-peer"),
        "peer": (other, other, 312, 163, 1, f"start-{other}-1 select-peer"),
        "ink": (dpi, dpi, 452, 204, 1,
                f"start-{dpi}-1 older-peer older-seam drawn newer-peer drawn undone older-seam undone drawn keep drawn"),
        "remote": (dpi, dpi, 312, 163, 0,
                   f"start-{dpi}-1 drawn discard blank previous-peer previous-seam older-seam older-peer"),
        "clean": (other, other, 452, 204, 1,
                  f"start-{other}-0 previous-peer previous-seam blank older-peer older-seam newer-peer older-seam"),
        "resume": (other, other, 452, 204, 0,
                   f"start-{other}-0 underlay-changed previous-seam previous-peer next-seam next-live older-seam blank"),
    }


def verify(dpi, rows, load, decode, stroke):
    plan = trace(dpi)
    prefix = f"{dpi}-cross-"
    require([r["test"] for r in rows] == [f"{dpi}-shaped-source"] + [prefix + k for k in plan])
    source = rows[0]
    require(source["displays"] == 2 and re.fullmatch("[0-9A-F]{64}", source["sha256"]))
    left, right = rows[1]["left"], rows[1]["right"]
    require({left, right} == {96, 120} and dpi in (96, 120))
    total = ink = 0
    hashes = {}
    for (name, (start, finish, width, height, palette, events)), row in zip(plan.items(), rows[1:], strict=True):
        require(row["same_session"] is True and row["both_retired"] is True and row["focus_restored"] is True)
        require((row["left"], row["right"], row["start"], row["finish"]) == (left, right, start, finish))
        require(row["events"] == events.split() and (row["width"], row["height"]) == (width, height))
        require(re.fullmatch("[0-9A-F]{64}", row["source_png"]))
        raw = load(prefix + name + "-source")
        gdi = load(prefix + name)
        require(sha256(raw).hexdigest().upper() == row["source_png"])
        require(sha256(gdi).hexdigest().upper() == row["evidence_png"])
        w, h, pixels = decode(raw)
        require((w, h, pixels) == decode(gdi))
        require((w, h, len(pixels)) == (width, height, width * height * 4))
        if name in ("peer", "remote"):
            # The second output uses the same monitor as the first peer
            # crop, even though the opposite HWND still owns the keyboard.
            require(pixels == card(216 - dpi, palette) * (w * h))
        elif name != "ink":
            require(pixels == (card(left, palette) * 208 + card(right, palette) * 244) * h)
        else:
            # The clean pane and both sides of the physical join must be
            # exact. The other pane contains one undoable rounded stroke.
            drawn = bytearray()
            for y in range(h):
                line = pixels[y*w*4:(y+1)*w*4]
                a, b = line[:208*4], line[208*4:]
                if dpi == left:
                    require(b == card(right, 1) * 244)
                    drawn.extend(a)
                else:
                    require(a == card(left, 1) * 208)
                    drawn.extend(b)
            ink = stroke(drawn, 208 if dpi == left else 244, h, card(dpi, 1),
                         (56, 58, 152, 142), 900, 2500)
            red = bytes((217, 71, 43, 255))
            require(sum(drawn[i:i+4] == red for i in range(0, len(drawn), 4)) >= 510)
        total += w*h
        hashes[name] = (row["source_png"], sha256(pixels).hexdigest())
    require(hashes["original"] == hashes["resume"])
    for i in (0, 1):
        require(len({v[i] for v in hashes.values()}) == 5)
    return dict(outputs=len(plan), pixels=total, ink=ink, source=source["sha256"],
                same_frozen_pixels=True, physical_split=[208, 244], left_dpi=left)


def encoded(width, height, rgba, level):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    rows = b"".join(b"\0" + rgba[i:i+width*4] for i in range(0, len(rgba), width*4))
    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) +
            chunk(b"IDAT", zlib.compress(rows, level)) + chunk(b"IEND", b""))


def controls(stroke, decode):
    # Encode the same pixels independently at two levels. Bind each mutated
    # image to its new digest so pixel checks must detect the actual change.
    rejected = 0
    for dpi in (96, 120):
        images = {}
        records = [{"test": f"{dpi}-shaped-source", "displays": 2, "sha256": "B"*64}]
        for name, (start, finish, w, h, palette, events) in trace(dpi).items():
            if w == 312:
                data = bytearray(card(216-dpi, palette) * (w*h))
            else:
                data = bytearray((card(96, palette)*208 + card(120, palette)*244) * h)
            if name == "ink":
                dx = 0 if dpi == 96 else 208
                for y in range(56, 144):
                    for x in range(54, 154):
                        if x < 58 or x >= 150 or y < 60 or y >= 140:
                            i = 4*(w*y + x + dx)
                            data[i:i+4] = bytes((217, 71, 43, 255))
            key = f"{dpi}-cross-{name}"
            images[key] = encoded(w, h, data, 6)
            images[key+"-source"] = encoded(w, h, data, 1)
            records.append(dict(test=key, left=96, right=120, start=start, finish=finish, width=w,
                                height=h, events=events.split(), same_session=True, both_retired=True,
                                focus_restored=True, source_png=sha256(images[key+"-source"]).hexdigest().upper(),
                                evidence_png=sha256(images[key]).hexdigest().upper()))

        def inspect(rows):
            return verify(dpi, rows, images.__getitem__, decode, stroke)

        inspect(records)
        for index, field, wrong in [
            (1, "finish", dpi), (2, "both_retired", False), (3, "events", records[3]["events"][:-1]),
            (4, "focus_restored", False), (5, "same_session", False), (6, "source_png", "E"*64),
            (1, "pixel", 207*4), (3, "pixel", 208*4+3), (4, "pixel", 99),
            (5, "pixel", 208*4), (6, "pixel", 207*4+3),
            (2, "gdi", 5), (4, "events", records[4]["events"][1:]),
        ]:
            rows = list(records)
            row = rows[index] = records[index].copy()
            key = row["test"]
            old, old_source = images[key], images[key+"-source"]
            if field in ("pixel", "gdi"):
                w, h, data = decode(old)
                pixels = bytearray(data)
                pixels[wrong] ^= 1
                images[key] = encoded(w, h, pixels, 6)
                row["evidence_png"] = sha256(images[key]).hexdigest().upper()
                if field == "pixel":
                    images[key+"-source"] = encoded(w, h, pixels, 1)
                    row["source_png"] = sha256(images[key+"-source"]).hexdigest().upper()
            else:
                row[field] = wrong
            try:
                inspect(rows)
            except ValueError:
                rejected += 1
            else:
                raise ValueError("invalid seam replay accepted")
            finally:
                images[key], images[key+"-source"] = old, old_source
    return rejected
