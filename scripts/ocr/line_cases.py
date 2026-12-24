"""Deterministic, generated single lines, separate from the fixed v1 OCR corpus."""
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import stat
import sys


GROUPS = ("latin_ko", "ko_latin", "han_ko", "no_gap", "control")
# Slots have the same broad script pattern. Neither group is used to
# recompute OCR calibration, and the second group is a separate final check.
DEV = (
    ("Search 한국어 help", "Save 파일 now", "Open 문서 15", "Window 설정 menu"),
    ("화면 OCR 결과", "파일 ZIP 열기", "번역 English", "안내 Help 24"),
    ("保存 한국어 文档", "東京 한글 읽기", "菜单 열기", "画面 내용 복사"),
    ("文件저장完成", "文字변환결과", "中文파일Test", "明日서울駅"),
    ("Save 4 files.", "文字識別 32", "설정을 열어 주세요", "42%"),
)
CHECK = (
    ("Choose 언어 here", "Input 결과 list", "Print 페이지 17", "Clear 기록 daily"),
    ("문서 PDF 출력", "사진 PNG 편집", "음성 Audio", "메뉴 Tools 36"),
    ("窗口 그림 预览", "写真 편집 방법", "历史 기록", "文本 영역 선택"),
    ("字幕자동번역", "图像편집開始", "次页편집Mode", "本日부산港"),
    ("Print 6 pages.", "成功录入 96", "내용을 확인하세요", "85%"),
)
STYLES = ((19, 12, 6, False, 0.45), (27, 29, 17, False, 0), (36, 8, 9, True, 0))
ROOT = Path(__file__).resolve().parents[2] / "target/m9/ocr"


def specification(split):
    if split not in ("dev", "check"):
        raise ValueError("unknown split")
    examples = DEV if split == "dev" else CHECK
    for group, phrases in zip(GROUPS, examples, strict=True):
        for position, text in enumerate(phrases):
            for style, options in enumerate(STYLES):
                key = f"{split}-{group}-{position}-{style}.png"
                yield dict(file=key, language=group, text=text, split=split), options


def generate(case, split):
    from PIL import Image, ImageDraw, ImageFilter, ImageFont
    if not re.fullmatch(r"[a-f0-9]{32}", case):
        raise ValueError("uncontrolled test root")
    for directory in (ROOT.parents[1], ROOT.parent, ROOT, ROOT / case):
        info = directory.lstat()
        if not stat.S_ISDIR(info.st_mode) or info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT:
            raise ValueError("test root must be local")
    folder = ROOT / case / "lines"
    folder.mkdir(exist_ok=False)
    fonts = Path(os.environ["WINDIR"]) / "Fonts"
    result = []
    for item, (size, xpad, ypad, dark, blur) in specification(split):
        regular = ImageFont.truetype(fonts / ("segoeui.ttf" if dark else "msyh.ttc"), size)
        cjk = ImageFont.truetype(fonts / "msyh.ttc", size)
        ko = ImageFont.truetype(fonts / "malgun.ttf", size)
        text = item["text"]
        runs = [ko if 0xAC00 <= ord(c) <= 0xD7A3 else (regular if c.isascii() else cjk) for c in text]
        ascent = max(font.getmetrics()[0] for font in runs)
        descent = max(font.getmetrics()[1] for font in runs)
        w = round(sum(font.getlength(ch) for ch, font in zip(text, runs))) + 2*xpad
        canvas = Image.new("RGB", (w, ascent + descent + 2*ypad), "#20242d" if dark else "white")
        draw = ImageDraw.Draw(canvas)
        x = xpad
        for ch, font in zip(text, runs, strict=True):
            draw.text((x, ypad + ascent), ch, font=font, fill="#f5f6f9" if dark else "#162133", anchor="ls")
            x += font.getlength(ch)
        if blur:
            canvas = canvas.filter(ImageFilter.GaussianBlur(blur))
        with (folder / item["file"]).open("xb") as output:
            canvas.save(output, format="PNG")
        result.append(item)
    content = json.dumps(result, ensure_ascii=False, separators=(",", ":")).encode()
    with (folder / "cases.json").open("xb") as output:
        output.write(content)
    print("generated", len(result), split, sha256(content).hexdigest())


if __name__ == "__main__":
    generate(*sys.argv[1:])
