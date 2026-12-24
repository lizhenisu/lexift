"""Negative controls for the font document replay. No installed font enumeration."""
import copy
import hashlib
import importlib.util
from pathlib import Path
import struct
import unittest
import zlib

spec = importlib.util.spec_from_file_location("font_docs", Path(__file__).with_name("font_docs.py"))
font = importlib.util.module_from_spec(spec)
spec.loader.exec_module(font)
Invalid = font.mask.Invalid
SHA = "A" * 64


def config(lang="zh", dpi=96):
    return dict(language=lang, dpi=dpi, sha=SHA, crop=[1920,1080,657,743], external=[], required=[32,49,65,83,84,88], theme="light" if lang == "zh" else "dark",
                color=font.mask.COLORS[dpi], source="owned-cards", clipboard="isolated", untouched=False)


def block(dpi=96, shift=0, extra=0):
    pixels = bytearray(bytes.fromhex(font.mask.COLORS[dpi][1:]+"ff") * font.WIDTH * font.HEIGHT)
    for (x, y), rgba in zip(((70, 36), (80, 155), (258+shift, font.HEIGHT+2-16*dpi//96-19-extra)), font.COLORS, strict=True):
        for r in range(y, y+19):
            pos = r * font.STRIDE + x*4
            pixels[pos:pos+360] = rgba * 90
    return bytes(pixels)


def png(pixels):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind+data))
    header = struct.pack(">IIBBBBB", font.WIDTH, font.HEIGHT, 8, 6, 0, 0, 0)
    body = b"".join(b"\0" + pixels[i:i+font.STRIDE] for i in range(0, len(pixels), font.STRIDE))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(body))
            + chunk(b"IEND", b""))


class Evidence(unittest.TestCase):
    def test_only_exact_two_language_source_and_digest(self):
        for lang in ("en", "zh"):
            for dpi in (96, 120):
                label = "o" + lang + "96"
                profile = dict(name=label, id=label + "-" + "d"*32)
                setup = config(lang, dpi)
                self.assertEqual(font.setup_checks(setup, SHA, profile), (lang, dpi, False))
                alternate = setup | dict(external=[65], required=[32, 49, 83, 84, 88, 118])
                self.assertEqual(font.setup_checks(alternate, SHA, profile), (lang, dpi, False))
                for change in (dict(crop=[1920,1080,80,240]), dict(external=[65]), dict(required=[32]), dict(sha="b"*64), dict(untouched=0), dict(source="other"),
                               dict(language="ja"), dict(clipboard="system"), dict(color="#FFFFFE")):
                    with self.assertRaises(Invalid):
                        font.setup_checks(setup | change, SHA, profile)
                with self.assertRaises(Invalid):
                    font.setup_checks(setup, SHA, profile | dict(id="bad"))

    def test_partial_or_incorrect_navigation(self):
        languages = ["en", "zh"]
        defaults = [dict(language=lang, role=role, visible=True, unchanged=True)
                    for lang in languages for role in font.ROLES]
        keys = [dict(language=lang, arrows=True, edges=True, page=True, cancel=True, empty_rejected=True,
                     empty_status=True)
                for lang in languages]
        switches = [dict(before=a, after=b, same_window=True, persisted=True)
                    for a, b in [["en", "zh"], ["zh", "en"]]]
        self.assertEqual(font.inputs("en", True, defaults[:1], [], []), "zh")
        self.assertEqual(font.inputs("en", False, defaults, switches, keys), "zh")
        for index, field in ((0, "unchanged"), (0, "visible"), (1, "persisted"),
                             (1, "same_window"), (2, "page"), (2, "empty_rejected"), (2, "empty_status")):
            data = copy.deepcopy([defaults, switches, keys])
            data[index][0][field] = False
            with self.assertRaises(Invalid):
                font.inputs("en", False, *data)
            data[index].pop()
            with self.assertRaises(Invalid):
                font.inputs("en", False, *data)

    def test_size_control_exposed_without_covering_the_crop_or_search(self):
        rects = {"capture-size": [545, 751, 104, 28], "annotation-toolbar": [294, 510, 956, 184],
                 "single": True, "previous": False, "next": False,
                 "anno-value": [312, 606, 390, 28]}
        rows = [dict(language=lang, role=role, **rects) for lang in ["zh", "en"] for role in font.ROLES]
        crop = config()["crop"]
        font.check_layout(rows, "zh", "en", crop, 96)
        with self.assertRaises(Invalid):
            font.check_layout([rows[0] | dict(previous=True, next=True), *rows[1:]], "zh", "en", crop, 96)
        for name, box in [("capture-size", [660, 692, 104, 28]), ("capture-size", [660, 732, 104, 28]),
                          ("capture-size", [650, 705, 104, 0]), ("capture-size", [513, 751, 91, 28]),
                          ("anno-value", [280, 606, 390, 28]),
                          ("annotation-toolbar", [-1, 510, 956, 184]), ("role", "unknown")]:
            with self.assertRaises(Invalid):
                font.check_layout([rows[0] | {name: box}, *rows[1:]], "zh", "en", crop, 96)

    def test_origin_is_bound_to_original_digest_and_other_screen(self):
        expected = next(row for row in font.STEPS if row[0] == "history")
        digest = hashlib.sha256(png(block())).hexdigest().upper()
        row = dict(phase="history", language="en", hash=digest, row=1, fresh=True, editor_dpi=120)
        font.check_step(row, expected, digest, "en", "zh", 96)
        for change in (dict(row=3), dict(editor_dpi=96), dict(hash=SHA), dict(fresh=False)):
            with self.assertRaises(Invalid):
                font.check_step(row | change, expected, digest, "en", "zh", 96)

    def test_no_truncated_transparent_displaced_or_mixed_ink(self):
        for dpi in (96, 120):
            source = block(dpi)
            encoded = png(source)
            font.pairs.inflate(encoded, font.WIDTH, font.HEIGHT)
            self.assertEqual(font.ink.decode(encoded), source)
            self.assertEqual(len(font.bands(source, dpi)), 3)
            for shifted in (block(dpi, -25), block(dpi, 0, 4), block(dpi, 2)):
                with self.assertRaises(Invalid):
                    font.bands(shifted, dpi)
            for bad in (encoded + b"!", encoded[:-1]+b"O"):
                with self.assertRaises(Invalid):
                    font.pairs.inflate(bad, font.WIDTH, font.HEIGHT)
            for bad in (source[:-1], source[:3]+b"\0"+source[4:],
                        source.replace(font.COLORS[1], font.COLORS[2]),
                        source.replace(font.COLORS[2], source[:4]),
                        source[4*88:] + source[:4*88]):
                with self.assertRaises(Invalid):
                    font.bands(bad, dpi)

    def test_wrong_font_isolated_replay_alias_and_order(self):
        base = [bytes([n])*400 for n in (1, 2, 3)]
        a, b, c = (bytes([n])*400 for n in (4, 5, 6))
        docs = {phase: base[:] for phase, _, _ in font.STEPS}
        docs["text"][0] = a
        docs["number"] = [a, b, base[2]]
        docs["mark"] = [a, b, c]
        for key in ("alias-zh", "alias-en"):
            docs[key][0] = c
        self.assertEqual(sum(font.compare(docs).values()), 400)
        for key, band in (("text", 2), ("mark", 1), ("history", 1), ("reset", 0), ("alias-en", 0)):
            altered = copy.deepcopy(docs)
            altered[key][band] = bytes(400)
            with self.assertRaises(Invalid):
                font.compare(altered)
        with self.assertRaises(Invalid):
            font.compare(docs | {"number": docs["text"]})
        with self.assertRaises(Invalid):
            font.compare(dict(reversed(list(docs.items()))))

    def test_unscoped_inputs_rejected_before_read(self):
        for stamp, leaf in (("../", "base.png"), ("20261224T035500.0000000Z", "../base.png")):
            with self.assertRaises(Invalid):
                font.read(stamp, leaf)
        with self.assertRaises(Invalid):
            font.mask.one(b'{"dpi":96,"dpi":120}')


if __name__ == "__main__":
    unittest.main()
