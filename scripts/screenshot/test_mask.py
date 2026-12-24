"""Small in-memory controls for check-mask.py. No profile, detector or OS input."""
from hashlib import sha256
import json


def encode(*values):
    return b"".join(json.dumps(row).encode() + b"\r\n" for row in values)


def materialize(dpi, kind, hole):
    label_w, label_h = (440, 102) if dpi == 96 else (550, 128)
    tx, ty = (1000 - label_w) // 2, (700 - label_h) // 3
    x, y, w, h = (0, 0, 1000, 700) if kind == "windows" else (tx-56, ty-66, label_w+112, label_h+132)
    tx, ty = tx-x, ty-y
    plane = bytearray([255]) * (w*h)
    for margin in (28,) if hole else (28, 15):
        for row in range(ty-margin, ty+label_h+margin):
            start = row*w + tx-margin
            length = label_w + 2*margin
            plane[start:start+length] = bytes([0 if margin == 28 else 255]) * length
    if kind == "polygon":
        for row in range(31):
            end = (31-row)*47//31
            plane[row*w:row*w+end] = bytes(end)
            plane[row*w+end] = 127
        plane[15*w+23] = 128
    if kind == "freehand":
        plane[:256] = bytes(range(256))
    # Complement form used at the detector, calculated independently of
    # the checker's premultiplied source-over-paper reference.
    rgb = bytearray(w*h*3)
    color = (36,70,91) if dpi == 96 else (88,70,118)
    for i, channel in enumerate(color):
        lut = bytes(255 - ((255-channel)*a + 127)//255 for a in range(256))
        rgb[i::3] = plane.translate(lut)
    if not hole:
        at = (ty*w+tx)*3
        rgb[at:at+3] = bytes(3)
    return bytes(plane), dict(width=w, height=h, x=x, y=y, strips=[[0,h]],
                              alpha=sha256(plane).hexdigest(), detector=sha256(rgb).hexdigest())


def samples(mode):
    order = [120,96] if mode == "audit" else [120]
    docs = {
        "setup.json": encode(dict(sha="A"*64, locale="en", suite="OcrMask", clipboard="isolated",
                                  source="generated HWND", ambient_conflict=False)),
        "mask-run.json": encode(dict(mode=mode, reverse=False, fixture="B"*64, cards=[
            dict(dpi=96, width=1000, height=700, color="#24465B"),
            dict(dpi=120, width=1000, height=700, color="#584676")])),
        "outputs.jsonl": encode(dict(stage="mask-history-seed", width=245, height=117, transparent=0, changed=0, source=28665)),
        "mask-history.jsonl": encode(dict(recall=True, dpi=120, seed="C"*64), dict(images=1, original=True)),
        "result.json": encode(dict(status="passed", suite="OcrMask", outputs=1, dpi=order)),
    }
    records, receipts = [], []
    for dpi in order:
        for kind in ("polygon", "freehand", "windows") if mode == "audit" else ("polygon",):
            visible, normal = materialize(dpi, kind, False)
            hidden, empty = materialize(dpi, kind, True)
            if mode == "audit":
                docs[f"{dpi}-{kind}-hole-coverage.bin"] = hidden
                docs[f"{dpi}-{kind}-bare-coverage.bin"] = visible
            for step in ("hole", "bare", "cancel", "blocked", "copy", "view", "undo") if mode == "audit" else ("retire",):
                obs = dict(empty if step == "hole" else normal, dpi=dpi, shape=kind, case=step, history=[1]*5,
                           correct_text=True, annotation_count=int(step not in {"hole", "bare", "undo"}))
                docs[f"{dpi}-{kind}-{step}-observation.json"] = encode(obs)
                markers = ["started"]
                if step in {"cancel", "retire"}:
                    markers += ["held", "cancelled", "release", "returning"]
                records.append(dict(dpi=dpi, shape=kind, step=step, markers=markers, width=obs["width"],
                                    height=obs["height"], retained=mode != "close"))
                tag = f"{dpi}-ocr-{kind}-" + ("result" if step == "view" else step)
                if step in {"bare", "copy", "view", "undo"}:
                    receipts += [dict(stage=tag, copied_to_fixture=True, fresh=True, digest_match=True,
                                      system_clipboard=False)] * (3 if step == "view" else 1)
                if step == "view":
                    receipts.append(dict(stage=tag, passive_no_copy=True, focus_restored=True, pin_closed=False))
                if step == "undo":
                    receipts.append(dict(stage=tag, mask=kind, hole_rejected=True, preserved=True))
    docs["mask-events.jsonl"] = encode(*records)
    docs["ocr.jsonl"] = encode(*receipts)
    if mode != "audit":
        docs["mask-idle.json"] = encode(dict(seconds=120.25, same_process=True, closed=mode == "close"))
    return docs


def check(code):
    positive = negative = 0
    for mode in ("escape", "close", "audit"):
        docs = samples(mode)

        def run(files, final=True):
            return code.replay(files.__getitem__, "A"*64, final)

        def reject(changes):
            nonlocal negative
            try:
                run(docs | changes)
            except (code.Invalid, ValueError, StopIteration):
                negative += 1
                return
            raise AssertionError("invalid witness accepted")

        docs["mask-verified.json"] = encode(run(docs, False))
        run(docs)
        positive += 1
        records = code.rows(docs["mask-events.jsonl"])
        reject({"mask-events.jsonl": encode(*records, records[0])})
        reject({"mask-events.jsonl": encode(*[dict(r, markers=["started"]) if r["step"] in {"retire", "cancel"} else r
                                                for r in records])})
        reject({"mask-history.jsonl": encode(dict(recall=True, dpi=120, seed="C"*64), dict(images=2, original=True))})
        reject({"ocr.jsonl": docs["ocr.jsonl"] + encode({"copied_to_fixture": True})})
        if mode != "audit":
            for altered in ({"seconds": 119.9}, {"seconds": 136}, {"same_process": False}, {"closed": mode != "close"}):
                reject({"mask-idle.json": encode(dict(code.one(docs["mask-idle.json"]), **altered))})
            continue
        for step, fields in (("hole", {"detector": "0"*64}), ("bare", {"correct_text": False}),
                             ("cancel", {"history": [2,1,1,1,1]}), ("view", {"annotation_count": 0}),
                             ("blocked", {"alpha": "f"*64}), ("undo", {"detector": "1"*64}),
                             ("copy", {"strips": [[0, 1]]})):
            key = f"120-polygon-{step}-observation.json"
            reject({key: encode(dict(code.one(docs[key]), **fields))})
        key = "120-polygon-hole-coverage.bin"
        obs = "120-polygon-hole-observation.json"
        for at in (47, 56+66*662, 3*662+3):
            altered = bytearray(docs[key])
            altered[at] ^= 1
            reject({key: bytes(altered), obs: encode(dict(code.one(docs[obs]), alpha=sha256(altered).hexdigest()))})
        for shape, offset in (("polygon", 15*662+23), ("windows", 99)):
            key = f"120-{shape}-hole-coverage.bin"
            obs = f"120-{shape}-hole-observation.json"
            altered = bytearray(docs[key])
            altered[offset] = 26
            info = code.one(docs[obs])
            info.update(alpha=sha256(altered).hexdigest(),
                        detector=code.white_digest(altered, info["width"], info["strips"], "#584676"))
            reject({key: bytes(altered), obs: encode(info)})
        reject({"mask-events.jsonl": encode(*records[:2], *records[3:])})
        reject({"ocr.jsonl": encode(*code.rows(docs["ocr.jsonl"])[1:])})
    portrait = dict(width=900, height=1800, strips=[[0,960],[768,1728],[1536,1800],[111,1071]])
    code.strips(portrait)
    positive += 1
    try:
        code.strips(dict(portrait, strips=[[0,960],[790,1728],[1536,1800]]))
    except code.Invalid:
        negative += 1
    else:
        raise AssertionError("missing strip accepted")
    return {"memory_only": True, "accepted": positive, "rejected": negative}
