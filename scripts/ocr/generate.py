"""Rebuild the fixed synthetic Lexift OCR split. No calibration or inference."""
import json
import os
import sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont, ImageFilter

FONTS = Path(os.environ["WINDIR"]) / "Fonts"

CALIBRATION = [
    ("zh-CN", "让阅读更流畅，让表达更清晰。"), ("zh-TW", "螢幕文字辨識與翻譯"),
    ("en-US", "Read the screen and translate this sentence."),
    ("en-GB", "Choose your favourite colour."), ("ja", "画面の文字を読み取ります。"),
    ("ko", "화면의 글자를 읽고 번역합니다"), ("de", "Größe und schöne Farben"),
    ("fr", "Écran français et caractères accentués"), ("es", "Información y traducción rápida"),
    ("it", "Traduzione dello schermo in italiano"), ("pt-PT", "Reconhecimento de ecrã e tradução"),
    ("pt-BR", "Informação em português brasileiro"),
    ("mixed", "你好世界 안녕하세요 Hello"), ("mixed", "日本語 English 화면"),
    ("short", "123.45%"), ("short", "OK"), ("ko", "한"),
]
VALIDATION = [
    ("zh-CN", "本地识别不需要网络连接"), ("zh-TW", "繁體中文測試與設定"),
    ("en-US", "Clipboard history keeps the complete text."),
    ("en-GB", "Organise the centre of the programme."), ("ja", "日本語の翻訳結果を表示します"),
    ("ko", "클립보드 기록에서 복사하세요"), ("de", "Überprüfung für zwölf Sprachen"),
    ("fr", "Déjà vu, où est la fenêtre ?"), ("es", "El niño escribe una canción"),
    ("it", "La qualità è più importante"), ("pt-PT", "A janela está disponível"),
    ("pt-BR", "Configurações da área de transferência"),
    ("mixed", "屏幕翻译 한국어 번역"), ("mixed", "日本語の文字 English text"),
    ("mixed", "你好안녕하세요世界"), ("mixed", "Hello 안녕하세요 world"),
    ("short", "007"), ("short", "!?"), ("ko", "글"),
]


def generate(root):
    root.mkdir(parents=True, exist_ok=False)
    for split, samples in [("calibration", CALIBRATION), ("validation", VALIDATION)]:
        entries = []
        for n, (language, text) in enumerate(samples):
            for size, blur in [(24, False), (34, False), (22, True)]:
                general = ImageFont.truetype(FONTS / "msyh.ttc", size)
                korean = ImageFont.truetype(FONTS / "malgun.ttf", size)
                fonts = [korean if 0xAC00 <= ord(ch) <= 0xD7AF else general for ch in text]
                width = sum(font.getlength(ch) for ch, font in zip(text, fonts))
                ascent = max(font.getmetrics()[0] for font in fonts)
                descent = max(font.getmetrics()[1] for font in fonts)
                image = Image.new("RGB", (int(width)+40, ascent+descent+24), "white")
                draw = ImageDraw.Draw(image)
                x = 20
                for ch, font in zip(text, fonts):
                    draw.text((x, 12+ascent), ch, font=font, fill="black", anchor="ls")
                    x += font.getlength(ch)
                if blur:
                    image = image.filter(ImageFilter.GaussianBlur(0.6))
                name = f"{split}-{n}-{size}.png"
                image.save(root / name)
                entries.append(dict(file=name, split=split, language=language, text=text))
        (root / (split + ".json")).write_text(json.dumps(entries, ensure_ascii=False), encoding="utf-8")
        print("generated", len(entries), split, "images")


def benchmarks(root):
    font = ImageFont.truetype(FONTS / "msyh.ttc", 32)
    for key, count in [("one",1), ("ten",10), ("twenty-eight",28),
                       ("variable",10), ("tall",46), ("repeated",21)]:
        rows = []
        for n in range(1, count+1):
            if key == "repeated":
                rows.append("Morning light")
            elif key == "variable" and n % 2 == 0:
                rows.append(f"Document {n:02} Morning light")
            else:
                rows.append(f"Page {n:02}")
        canvas = Image.new("RGB", (520, 12+len(rows)*52), "white")
        draw = ImageDraw.Draw(canvas)
        for index, line in enumerate(rows):
            draw.text((18, 2+52*index), line, fill="black", font=font)
        canvas.save(root / (key + ".png"))
        (root / (key + ".txt")).write_text("\n".join(rows), encoding="utf-8", newline="\n")


if __name__ == "__main__":
    root = Path(sys.argv[1]).resolve()
    parent = Path(__file__).resolve().parents[2] / "target" / "m9" / "ocr"
    if root.parent.parent != parent or root.name != "corpus" or root.exists():
        raise ValueError("fresh fixture directory expected")
    generate(root)
    benchmarks(root)
