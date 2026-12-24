"""วัดความแม่นของตัวอ่านไทย: วาดชื่อไทยทุกชื่อลงภาพแบบป้ายในเกม แล้วให้ตัวอ่านจริงในโปรแกรมอ่าน.

ใช้: py exam.py [ภาพจอพื้นหลัง]    ต้องมี Pillow (py -m pip install pillow) และ cargo
"""
import collections
import random
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

REPO = Path(__file__).resolve().parents[3]
CACHE = Path(tempfile.gettempdir()) / "ppc-thai-exam"
FONTS = {"Kanit": "kanit/Kanit-Regular.ttf", "Prompt": "prompt/Prompt-Regular.ttf", "Sarabun": "sarabun/Sarabun-Regular.ttf"}
SIZES = (16, 20)
PER_PAGE = 80


def font_file(name: str) -> Path:
    path = CACHE / f"{name}.ttf"
    if not path.exists():
        urllib.request.urlretrieve(f"https://github.com/google/fonts/raw/main/ofl/{FONTS[name]}", path)
    return path


def draw(names: list[tuple[str, str]], font: ImageFont.FreeTypeFont, path: Path, backdrop: Image.Image) -> list:
    """คืน (ซ้าย, กึ่งกลางแนวตั้ง, ขวา, key, จำนวน) ของแต่ละป้าย."""
    page = backdrop.copy()
    pen, labels = ImageDraw.Draw(page), []
    for n, (key, name) in enumerate(names):
        x, y, count = 20 + n % 4 * 475, 40 + n // 4 * 50, 1 + (n * 7) % 40
        text = f"{count}x {name}"
        right = x + pen.textlength(text, font=font)
        pen.rectangle((x - 6, y - 2, right + 6, y + font.size * 1.6), fill=(12, 11, 10))
        pen.text((x, y), text, font=font, fill=(200, 184, 150))
        labels.append((x, y + font.size * 0.8, right, key, count))
    page.save(path)
    return labels


def main() -> None:
    sys.stdout.reconfigure(encoding="utf-8")
    CACHE.mkdir(exist_ok=True)
    rows = (REPO / "src/thai_names.tsv").read_text(encoding="utf-8").splitlines()
    names = [tuple(row.split("\t")) for row in rows]
    backdrop = Image.new("RGB", (1920, 1080), (30, 24, 22))
    if len(sys.argv) > 1:
        backdrop = Image.open(sys.argv[1]).convert("RGB").resize((1920, 1080)).point(lambda v: v * 0.35)
    pages = {}
    for font in FONTS:
        for size in SIZES:
            order = random.Random(size).sample(names, len(names))
            for at in range(0, len(order), PER_PAGE):
                path = CACHE / f"{font}{size}-{at:03}.png"
                face = ImageFont.truetype(str(font_file(font)), size)
                pages[str(path)] = f"{font} {size}", draw(order[at:at + PER_PAGE], face, path, backdrop)
    command = ["cargo", "run", "-q", "--release", "--example", "read_text", "--", *pages]
    output = subprocess.run(command, cwd=REPO, check=True, stdout=subprocess.PIPE, encoding="utf-8").stdout
    read, times = collections.defaultdict(list), []
    for line in output.splitlines():
        if line.startswith("# "):
            page, took = line[2:].rsplit(" ", 1)
            times.append(int(took))
        else:
            x, y, _, height, *rest = line.split("\t")
            read[page].append((float(x), float(y) + float(height) / 2, *rest))
    scores = collections.defaultdict(collections.Counter)
    for page, (label, truth) in pages.items():
        for left, middle, right, key, count in truth:
            near = [r for r in read[page] if abs(r[1] - middle) < 14 and left - 12 < r[0] < right]
            keyed = [r for r in near if r[4]]
            if not keyed:
                scores[label]["ไม่ตอบ"] += 1
                continue
            good = all(r[4] == key for r in keyed)
            scores[label]["ถูก" if good else "ผิด"] += 1
            if good and keyed[0][3] == "Unreadable":
                scores[label]["ขึ้น ?x"] += 1
            elif good and keyed[0][3] != f"Count({count})":
                scores[label]["จำนวนผิด"] += 1
                print("จำนวนผิด:", count, keyed[0][2:])
            if not good:
                print("ผิด:", key, [r[2:] for r in keyed])
    for label, score in scores.items():
        print(label, dict(score))
    print(f"มิลลิวินาทีต่อจอ: {min(times)}-{max(times)}")


main()
