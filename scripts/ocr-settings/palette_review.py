"""Replay the bilingual OCR result palette matrix offline, from synthetic evidence only."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from result_review import DPI, LOCALES, Events, Evidence, require, rows, same

THEMES = ["light", "dark", "system"]
ACCENTS = ["lavender", "lake", "teal", "amber", "rose", "graphite"]
# Reviewed display sRGB values. Text selection is primary at 25% over the client.
PALETTES = {
    "light": ("FCFCFE", "252431", ["7154BF", "1668AC", "00796B", "AE5612", "B53B6B", "555965"]),
    "dark": ("1C1C25", "F1F0F7", ["BCA6FF", "82C3FF", "59D4BE", "FFB26C", "FF96BA", "BFC3D0"]),
}


def colors(theme, accent):
    bg, fg, table = PALETTES[theme]
    base, ink, primary = map(bytes.fromhex, (bg, fg, table[ACCENTS.index(accent)]))
    selected = bytes((3*b+p+2)//4 for b, p in zip(base, primary))
    return base, ink, primary, selected


def measure(image, dpi, theme, accent, state):
    """Require the intended swatch, a painted range and an unpainted continuation."""
    base, ink, primary, selected = colors(theme, accent)

    def region(bounds):
        return image.crop(tuple(round(value*dpi/96) for value in bounds)).convert("RGB")

    def coverage(bounds, color, tolerance=4):
        patch = region(bounds)
        counts = patch.getcolors(maxcolors=65536)
        require(counts, "invalid patch")
        hits = sum(n for n, sample in counts if all(abs(a-b) <= tolerance for a, b in zip(sample, color)))
        return hits/(patch.width*patch.height)

    h = 208 if state.startswith("tight") else 216
    title = (45, 10, 178, 40)
    first = (28, 59, 110, 76)
    require(coverage(title, ink, 24) > .01 and coverage(first, ink, 24) > .01, "missing ink")
    require(coverage((125, 59, 225, 76), base) > .97, "selected trailing space")
    require(coverage(first, selected) > .5, "incorrect selection fill")
    require(coverage((22, h-41, 76, h-18), primary) > .52, "incorrect primary action")
    receipt = coverage((16, h-80, 95, h-60), primary, 14)
    require((receipt > .005) if state == "tight-status" else receipt == 0, "unexpected copy feedback")
    return region((12, h-52, 122, h-8))


class PaletteFrames:
    def __init__(self, system):
        require(system in PALETTES, "system mode")
        self.system = system
        self.focus_before = None
        self.direct = {}
        self.equal = 0

    def __call__(self, label, image):
        locale, dpi, scene, theme, accent, state = label.split("-", 5)
        require(scene == "ready" and theme in THEMES and accent in ACCENTS, "case labels")
        mode = self.system if theme == "system" else theme
        button = measure(image, int(dpi), mode, accent, state)
        if state == "shift-selection":
            require(self.focus_before is None, "missing Tab")
            self.focus_before = button
        elif state == "tab":
            from PIL import ImageChops
            require(self.focus_before is not None, "missing first frame")
            change = ImageChops.difference(self.focus_before, button).convert("L")
            require(sum(change.histogram()[12:]) > 60, "invisible keyboard focus")
            self.focus_before = None
        key = (locale, dpi, accent, state)
        pixel_digest = sha256(image.tobytes()).digest()
        if theme == self.system:
            self.direct[key] = pixel_digest
        elif theme == "system":
            self.equal += int(self.direct[key] == pixel_digest)


class Grid(Events):
    def sample(self):
        self.expect(test="passive", case=self.tag, role="tool", source_preserved=True,
                    automatic_copy=False, automatic_translation=False)
        self.frame("shift-selection")
        self.expect(test="tab", case=self.tag, labels=7, focused="ocr-copy-all")
        self.frame("tab")
        self.frame("tight")
        self.copy("ocr-copy-selection")
        self.frame("tight-status")
        self.expect(case=self.tag, test="minimum", body_stable=True, actions_stable=True,
                    labels=True, selection_preserved=True)
        self.expect(test="retired", case=self.tag, hotkey_free=True)

    def run_grid(self, system, profiles):
        identities = set()
        profile_rows = iter(profiles)
        for locale in LOCALES:
            for self.dpi in DPI:
                for theme in THEMES:
                    self.light = (system if theme == "system" else theme) == "light"
                    for accent in ACCENTS:
                        self.tag = f"{locale}-{self.dpi}-ready-{theme}-{accent}"
                        profile = next(profile_rows, {})
                        name = f"r{locale}{self.dpi}"
                        require(set(profile) == {"name", "id"} and profile["name"] == name and
                                re.fullmatch(name+r"-[a-f0-9]{32}", profile["id"]) and
                                profile["id"] not in identities, "reused or mismatched profile")
                        identities.add(profile["id"])
                        self.sample()
        require(not list(self.checks) and not list(profile_rows), "trailing evidence")
        return dict(profiles=len(identities), copies=self.copied, frames=len(self.frames))


def verify(stamp, binary):
    evidence = Evidence(stamp, binary, False, None)
    setup, = rows(evidence.read("session.json"))
    system = setup["palette"]["system"]
    inspect = PaletteFrames(system)
    evidence.examine = inspect
    same(setup, dict(release_sha256=binary, locales=LOCALES, dpi=DPI, cases=["ready"], isolated=True,
                     source="controlled UI text", copy="profile digest", system_clipboard=False,
                     palette=dict(themes=THEMES, accents=ACCENTS, system=system)), "palette inputs")
    result, = rows(evidence.read("result.json"))
    same(result, dict(status="passed", profiles=72, recognizer_tested=False, clipboard="isolated"),
         "incomplete palette test")

    def screenshot(label, width, height, light):
        # System is allowed to reproduce the corresponding explicit mode.
        return ("-system-" in label, evidence.screenshot(label, width, height, light))

    stats = Grid(rows(evidence.read("checks.jsonl")), screenshot).run_grid(system, rows(evidence.read("profiles.jsonl")))
    same(stats, dict(profiles=72, copies=72, frames=288), "palette coverage")
    require(inspect.focus_before is None and len(inspect.direct) == 96, "missing comparisons")
    return dict(**stats, evidence=evidence.fingerprint(), program=binary, stamp=stamp, model_used=False,
                system_clipboard=False, system=system, system_identical=inspect.equal)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stamp")
    parser.add_argument("binary")
    args = parser.parse_args()
    try:
        print(json.dumps(verify(args.stamp, args.binary), separators=(",", ":")))
    except (KeyError, ValueError, TypeError, AttributeError, OSError, RecursionError, ImportError):
        parser.exit(1, "Rejected OCR palette evidence\n")
