"""Check the complete bilingual result and pin traces. No desktop input or profile reads."""
import argparse
from hashlib import sha256
from io import BytesIO
import json
import os
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT/"scripts"))
from distribution.source import STAMP, regular
from recognition.audit import digest, rows, same, require

DPI = [96, 120]
LOCALES = ["en", "zh"]
PANELS = ["ready", "long", "failed", "busy"]
PINS = ["ocrView", "ocrLines"]


class Events:
    def __init__(self, checks, screenshot):
        self.checks = iter(checks)
        self.screenshot = screenshot
        self.frames = {}
        self.copied = 0
        self.profiles = 0

    def expect(self, **expected):
        same(next(self.checks, None), expected, "missing or unexpected event")

    def copy(self, key="keyboard"):
        self.expect(case=self.tag, test="copy", action=key, sha256_match=True,
                    fresh=True, localized=True, actual_clipboard=False)
        self.copied += 1

    def frame(self, name, *, picture=False):
        label = self.tag+"-"+name
        source = next(self.checks, {})
        width, height = source["width"], source["height"]
        if name.startswith("tight"):
            logical = (362, 208)
        elif name == "working":
            logical = (244, 58)
        else:
            logical = (572, 720 if name in ("long", "last") else 216)
        require(type(width) is int and type(height) is int and label not in self.frames, "frame identity")
        require(all(abs(value * 96 - expected * self.dpi) <= 96
                    for value, expected in zip((width, height), logical)), "physical size")
        if picture:
            require(source["capture"] == label and source["test"].startswith(self.tag+"/")
                    and set(source) == {"test", "capture", "width", "height", "blue", "green"}
                    and all(type(source[k]) is int and 0 <= source[k] <= width*height for k in ("blue", "green")),
                    "unexpected pin capture")
        else:
            same(source, dict(test=name, case=self.tag, width=width, height=height, dpi=self.dpi),
                 "result capture")
        fingerprint = self.screenshot(label, width, height, self.light)
        require(fingerprint not in self.frames.values(), "replayed image")
        self.frames[label] = fingerprint

    def panel(self, scene):
        self.expect(test="passive", case=self.tag, role="tool", source_preserved=True,
                    automatic_copy=False, automatic_translation=False)
        if scene == "ready":
            self.frame("passive")
            self.copy()
            self.frame("shift-selection")
            self.copy()
            self.copy("enter")
            self.copy("ocr-copy-selection")
            self.frame("selection")
            self.frame("tight")
            self.copy("ocr-copy-selection")
            self.frame("tight-status")
            self.expect(case=self.tag, test="minimum", body_stable=True, actions_stable=True,
                        labels=True, selection_preserved=True)
            self.expect(test="explicit-translate", case=self.tag, missing_key_visible=True)
        elif scene == "long":
            self.frame("long")
            self.copy()
            self.frame("last")
            self.copy()
        elif scene == "failed":
            self.frame("failure")
            self.frame("tight-error")
            self.copy("ocr-copy-all")
            self.frame("tight-retry")
        else:
            self.frame("working")

    def pin(self, scene):
        self.expect(stage=self.tag+"/start", source_before_launch=True, empty_before_launch=False)
        check = next(self.checks, {})
        require(type(check["elapsed_ms"]) is int and 0 <= check["elapsed_ms"] <= 20000, "recognition time")
        same(check, dict(test=self.tag+"/view", attempts=1, copied=False, copies=0, expected=0,
                         width=448, height=256, rgba_equal=True, text_equal=True,
                         elapsed_ms=check["elapsed_ms"], independent="GDI+"), "passive input")
        self.frame("independent", picture=True)
        self.copy()
        if scene == "ocrLines":
            self.copy()
            self.copy()
            self.frame("reverse", picture=True)
            self.copy("ocr-copy-selection")
            self.frame("mouse", picture=True)
            self.expect(test="mixed-lines", case=self.tag, dpi=self.dpi, source_closed=True,
                        whole=True, forward=True, reverse=True, mouse_up=True, actual_clipboard=False)
        self.expect(test=self.tag+"/shutdown", closed=True)

    def run(self, pin):
        for locale in LOCALES:
            for self.dpi in DPI:
                self.light = (locale == "en") == (self.dpi == 96)
                for scene in (PINS if pin else PANELS):
                    self.tag = f"{locale}-{self.dpi}-{scene}"
                    (self.pin if pin else self.panel)(scene)
                    self.profiles += 1
        require(not list(self.checks), "trailing events")
        return dict(profiles=self.profiles, copies=self.copied, frames=len(self.frames))


def highlight(label, image):
    # Measure the first synthetic line separately from the unselected blank
    # column. Text ink alone must never count as a painted selection.
    if not label.endswith(("-ready-selection", "-ready-tight", "-ready-tight-status")):
        return
    scale = int(label.split("-")[1])/96
    lookup = image.load()
    x0, x1, neutral = [round(x*scale) for x in (28, 110, 129)]
    y0, y1 = [round(y*scale) for y in (59, 76)]
    tinted = 0
    for y in range(y0, y1):
        background = lookup[neutral, y]
        for x in range(x0, x1):
            color = lookup[x, y]
            if (color[2] - color[1] >= background[2] - background[1] + 12 and
                    max(abs(color[c]-background[c]) for c in range(3)) >= 20):
                tinted += 1
    require(2*tinted > (x1-x0)*(y1-y0), "selected first line lost its highlight")


class Evidence:
    def __init__(self, stamp, binary, pins, examine):
        require(digest(binary) and re.fullmatch(STAMP, stamp), "identity")
        self.home = ROOT/"target"/("m12/ui" if pins else "m9/ocr-result")/stamp
        self.checksums = {}
        self.examine = examine

    def read(self, name, cap=131072):
        path = regular(self.home/name)
        meta = path.stat()
        require(0 < meta.st_size <= cap, "artifact length")
        with path.open("rb") as stream:
            require(os.path.samestat(meta, os.fstat(stream.fileno())), "object replaced")
            data = stream.read(meta.st_size+1)
        require(len(data) == meta.st_size, "incomplete evidence")
        self.checksums[name] = sha256(data).hexdigest()
        return data

    def screenshot(self, label, width, height, light):
        from PIL import Image
        payload = self.read(label+".png", 2 << 20)
        with Image.open(BytesIO(payload), formats=["PNG"]) as image:
            require(image.size == (width, height) and image.mode == "RGBA", "capture dimensions")
            image.load()
            require(image.getextrema()[3] == (255, 255), "transparent screen sample")
            self.examine(label, image)
            gray = image.convert("L")
            values = gray.histogram()
            n = width*height
            background = sum(values[200:]) if light else sum(values[:105])
            require(background > n//2 and sum(values[:120]) >= 100 and sum(values[165:]) >= 100,
                    "blank capture or theme mismatch")
            return sha256(image.tobytes()).hexdigest()

    def fingerprint(self):
        profile = json.dumps(self.checksums, sort_keys=True, separators=(",", ":")).encode()
        return sha256(profile).hexdigest()


def verify(stamp, binary, pins):
    evidence = Evidence(stamp, binary, pins, highlight)
    setup, = rows(evidence.read("session.json"))
    result, = rows(evidence.read("result.json"))
    if pins:
        same(setup, dict(release_sha256=binary, cases=PINS, languages=LOCALES, dpis=DPI,
                         synthetic=True, clipboard=False), "pin setup")
        same(result, dict(status="passed", profiles=8, clipboard=False), "pin completion")
    else:
        same(setup, dict(release_sha256=binary, locales=LOCALES, dpi=DPI, cases=PANELS, isolated=True,
                         source="controlled UI text", copy="profile digest", system_clipboard=False), "panel setup")
        same(result, dict(status="passed", profiles=16, recognizer_tested=False, clipboard="isolated"),
             "panel completion")
    stream = rows(evidence.read("checks.jsonl"))
    require(all(type(item) is dict for item in stream), "invalid event")
    stats = Events(stream, evidence.screenshot).run(pins)
    return dict(**stats, evidence=evidence.fingerprint(), program=binary, stamp=stamp,
                model_used=pins, system_clipboard=False)


if __name__ == "__main__":
    cmd = argparse.ArgumentParser(description=__doc__)
    cmd.add_argument("stamp")
    cmd.add_argument("binary")
    cmd.add_argument("--pins", action="store_true")
    args = cmd.parse_args()
    try:
        print(json.dumps(verify(args.stamp, args.binary, args.pins), separators=(",", ":")))
    except (KeyError, ValueError, TypeError, AttributeError, OSError, RecursionError, ImportError):
        cmd.exit(1, "Rejected OCR window evidence\n")
