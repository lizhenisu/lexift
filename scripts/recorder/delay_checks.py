"""Independent recording timeout receipts, localized UIA hashes and client pixels."""
from hashlib import sha256
import re
import stat

import numpy as np

from verify import ROOT, require

LABELS = {
    "zh": ("预览尚未就绪，可以直接保存", "关闭录制提示"),
    "en": ("Preview isn’t ready. You can still save.", "Dismiss recording notification"),
}
ORDER = ["delayed-timeout", "delayed-discard", "delayed-timeout", "delayed-release",
         "delayed-playback", "delayed-complete"]
WITHDRAWAL = [ORDER[0], "delayed-manual", *ORDER[1:]]


def withdrawal(first, manual, second, release):
    require(first.get("toolbar_alive") is True and second.get("toolbar_alive") is True,
            "timeout retired the owner")
    require(manual.get("phase") == "discard" and manual.get("moved") is first["toolbar_intersects"]
            and all(manual.get(k) is True for k in
                    ("toolbar_separate", "held", "dismissed", "foreground", "save_enabled")),
            "unverified manual dismissal")
    require(release.get("phase") == "resume" and release.get("manual_close") is False and
            all(release.get(k) is True for k in
                ("auto_withdrawn", "toolbar_held", "close_focused", "save_enabled")),
            "preview never withdrew the focused notice")
    require(type(release.get("retired_ms")) is int and 0 <= release["retired_ms"] <= 2700,
            "late toolbar retirement")
    for row in (manual, release):
        require(type(row.get("clear_ms")) is int and type(row.get("notice_ms")) is int
                and 0 <= row["clear_ms"] <= 1500 and row["clear_ms"] <= row["notice_ms"] < 4500,
                "notice timed out instead of closing")
        require(row["message"] == first["message"] and row["dismiss"] == first["dismiss"] and
                (row["width"], row["height"]) == (manual["width"], manual["height"]) and
                set(row["boxes"]) == {"body", "close"}, "different timeout clients")
    for item in ("body", "close"):
        for key in ("x", "y", "width", "height"):
            a, b = (entry["boxes"][item][key] for entry in (manual, release))
            require(type(a) is int and type(b) is int and abs(a-b) <= 2, "notice geometry drift")


def receipts(setup, events):
    rows = [item for item in events if item["step"].startswith("delayed-")]
    if not setup.get("slow_preview"):
        require(not rows and "preview_notice_revision" not in setup, "unexpected delayed preview")
        return None
    # Earlier runs measured manual dismissal in the resumed window. Keep
    # those receipts verifiable without crediting them for auto-withdrawal.
    current = "preview_notice_revision" in setup
    if current:
        require(type(setup["preview_notice_revision"]) is int and setup["preview_notice_revision"] == 2,
                "unknown preview proof")
    expected = WITHDRAWAL if current else ORDER
    require(setup["slow_preview"] is True and setup["fixture_version"] == 2 and
            setup["source"] == "guarded synthetic rear HWND" and setup["language"] in LABELS
            and setup["dpi"] in (96,120) and setup["preview_lock"] == "None" and
            not any(setup[key] for key in ("audio","edited","gif","drawing","cycles","export_lock"))
            and [r["step"] for r in rows] == expected, "wrong preview route")
    first, discard, second, release, playback, complete = rows[:1]+rows[2:] if current else rows
    digest, dismiss = [sha256(value.encode()).hexdigest().upper() for value in LABELS[setup["language"]]]
    for row,phase in ((first,"discard"),(second,"resume")):
        require(row["phase"] == phase and row["dpi"] == setup["dpi"] and
                row["message"] == digest and row["dismiss"] == dismiss and row["foreground"] is True
                and row["save_enabled"] is True and row["decoder_error"] is False
                and row["notice_focused"] is False and type(row["toolbar_intersects"]) is bool,
                "wrong timeout text, focus or action")
        held,visible = row["held_ms"],row["visible_ms"]
        require(type(held) is int and type(visible) is int and 0 < held < visible
                and 8000 <= visible <= 16000, "not the real timeout")
    require(discard == dict(step="delayed-discard",retired=True,cancelled=True,published=False)
            and playback == dict(step="delayed-playback",keyboard=True,advanced=True,feedback=False)
            and complete == dict(step="delayed-complete",retired=True,stale_release=False,remaining=0),
            "preview did not retire or recover")
    require(release["message"] == digest and release["dismiss"] == dismiss and
            all(release[k] is True for k in ("released", "dismissed", "foreground", "stale_rejected")),
            "stale release or wrong owner")
    if current:
        withdrawal(first, rows[1], second, release)
    else:
        require("toolbar_alive" not in first and "toolbar_alive" not in second
                and "auto_withdrawn" not in release, "missing withdrawal version")
    route = [r["step"] for r in events if r["step"] in expected + ["ready","preview","saved"]]
    require(route == ["ready", *expected[:-4], "ready", *expected[-4:-2], "preview", ORDER[4], "saved", ORDER[5]],
            "wrong session order")
    return rows


def markers(setup):
    identity = setup["profile"]
    require(re.fullmatch("[a-f0-9]{32}",identity), "invalid profile")
    home = ROOT.parent / "m3/profiles" / identity
    for phase, last in (("discard","cancelled"),("resume","released")):
        gate = home / ("preview-delay-" + phase)
        for path in (ROOT.parent,home.parent.parent,home.parent,home,gate):
            info = path.lstat()
            require(stat.S_ISDIR(info.st_mode) and
                    not getattr(info,"st_file_attributes",0) & stat.FILE_ATTRIBUTE_REPARSE_POINT,
                    "unsafe marker path")
        expected = {"preview-delay-" + part for part in ("arm","held","release",last)}
        require({f.name for f in gate.iterdir()} == expected, "missing or foreign marker")
        for name in expected:
            meta = (gate / name).lstat()
            require(stat.S_ISREG(meta.st_mode) and meta.st_nlink == 1 and meta.st_size == 0 and
                    not getattr(meta,"st_file_attributes",0) & stat.FILE_ATTRIBUTE_REPARSE_POINT,
                    "invalid marker")


def appearance(shown, visible, cleared, dpi):
    w,h = shown["width"],shown["height"]
    require(visible.shape == cleared.shape == (h,w,3) and w>300 and h>250, "client bounds")
    # Both clients show one unchanged underlying state (held, or for the
    # original proof only, the first paused frame).
    region = np.s_[h//3:h*2//3,w//3:w*2//3]
    stable = np.max(np.abs(visible[region].astype(np.int16)-cleared[region]),axis=2)
    require(np.count_nonzero(stable > 8) <= stable.size//100, "different preview frames")
    boxes = shown["boxes"]
    require(set(boxes) == {"body","close"}, "missing rectangles")
    body,button = boxes["body"],boxes["close"]
    results = {}
    for name,rect in boxes.items():
        x,y,width,height = [rect[k] for k in ("x","y","width","height")]
        require(all(type(v) is int for v in (x,y,width,height)) and
                w//3 <= x and y >= 0 and width >= 12*dpi//96 and height >= 12*dpi//96
                and x+width <= w and y+height <= h//3, "clipped or misplaced alert")
        tile = np.s_[y:y+height,x:x+width]
        a = visible[tile].astype(np.int16)
        b = cleared[tile].astype(np.int16)
        diff = np.max(np.abs(a-b),axis=2)
        changed = int(np.count_nonzero(diff >= 14))
        # An empty card or a duplicate capture does not prove a visible label.
        contrast = np.max(np.abs(a - np.median(a,axis=(0,1))),axis=2)
        require(changed >= (90 if name=="body" else 10) and
                np.count_nonzero(contrast >= 32) >= (60 if name=="body" else 8),
                "blank or unchanged notification")
        results[name+"_changed_px"] = changed
    require(body["x"]+body["width"] <= button["x"]+1 and
            abs(body["y"]+body["height"]/2 - button["y"]-button["height"]/2) <= 5*dpi/96,
            "misaligned dismiss control")
    return results


def recovered(release, visible, resumed, first):
    """Verify the alert is gone on recovery and remains gone while paused."""
    h,w = release["height"],release["width"]
    require(visible.shape == resumed.shape == first.shape == (h,w,3), "recovery bounds")
    result = {}
    for name, rect in release["boxes"].items():
        x,y,width,height = [rect[k] for k in ("x","y","width","height")]
        require(x >= 0 and y >= 0 and x+width <= w and y+height <= h, "invalid recovery rectangle")
        tile = np.s_[y:y+height,x:x+width]
        loaded = resumed[tile].astype(np.int16)
        removed = np.max(np.abs(loaded-visible[tile]), axis=2)
        stable = np.max(np.abs(loaded-first[tile]), axis=2)
        require(np.count_nonzero(removed >= 14) >= (90 if name == "body" else 10)
                and np.count_nonzero(stable > 8) <= stable.size//100,
                "notification still visible or changed after recovery")
        result["resumed_"+name+"_changed_px"] = int(np.count_nonzero(removed >= 14))
    return result
