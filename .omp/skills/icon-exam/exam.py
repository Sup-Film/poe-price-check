"""ข้อสอบของโหมดจำรูป (F7). ดู SKILL.md. ไม่อยู่ใน test ชุดหลักเพราะต้องใช้เน็ตกับภาพของคนอื่น."""

from __future__ import annotations

import asyncio
import json
import os
import pickle
import random
import sys
import time
import urllib.parse
import urllib.request
from collections import Counter
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[2]))
sys.stdout.reconfigure(encoding="utf-8")

from poe_price import icon_match as M  # noqa: E402
from poe_price.capture import Capture  # noqa: E402
from poe_price.icon_scan import icon_index, scan_icons  # noqa: E402
from poe_price.icons import IconStore, _open  # noqa: E402
from poe_price.repository import PriceRepository  # noqa: E402

CACHE = Path(os.environ["LOCALAPPDATA"]) / "poe-price-check-verify"
CELL = M.CELL


def load(path: str) -> Capture:
    from winrt.windows.graphics.imaging import (BitmapAlphaMode, BitmapPixelFormat, BitmapTransform,
                                                ColorManagementMode, ExifOrientationMode)

    async def run() -> Capture:
        decoder = await _open(Path(path).read_bytes())
        data = await decoder.get_pixel_data_transformed_async(
            BitmapPixelFormat.BGRA8, BitmapAlphaMode.PREMULTIPLIED, BitmapTransform(),
            ExifOrientationMode.IGNORE_EXIF_ORIENTATION, ColorManagementMode.DO_NOT_COLOR_MANAGE)
        return Capture(bytes(data.detach_pixel_data()), decoder.pixel_width, decoder.pixel_height)

    return asyncio.run(run())


def world():
    """(ดัชนีรูป -> ชื่อ, คลังไอคอน). ราคาแช่ไว้ ผลจะได้เทียบข้ามรอบได้ (ลบ exam/prices.pkl เพื่อดึงใหม่)."""
    saved = CACHE / "exam" / "prices.pkl"
    if not saved.exists():
        saved.parent.mkdir(parents=True, exist_ok=True)
        saved.write_bytes(pickle.dumps(PriceRepository().fetch()))
    index = icon_index(pickle.loads(saved.read_bytes()))
    return index, IconStore(str(CACHE / "icons")).load(index, lambda *_: None)


def fetch() -> list[dict]:
    """โหลดภาพที่ยังไม่มีในเครื่อง (จาก repo สาธารณะบน GitHub ตาม commit ที่ระบุ)."""
    folder = CACHE / "exam"
    folder.mkdir(parents=True, exist_ok=True)
    jobs = json.loads((HERE / "images.json").read_text(encoding="utf-8"))
    ready = []
    for n, job in enumerate(jobs):
        path = folder / f"{n:02}{Path(job['path']).suffix}"
        if not path.exists():
            url = f"https://raw.githubusercontent.com/{job['repo']}/{job['commit']}/{urllib.parse.quote(job['path'])}"
            try:
                path.write_bytes(urllib.request.urlopen(url, timeout=30).read())
            except OSError as exc:
                print(f"โหลดไม่ได้: {job['repo']}/{job['path']} ({exc})")
                continue
        ready.append({**job, "file": str(path)})
    return ready


def grade(jobs: list[dict]) -> tuple[Counter, list[str], float]:
    index, library = world()
    tally, notes, spent = Counter(), [], 0.0
    for job in jobs:
        image = load(job["file"])
        started = time.perf_counter()
        _, rows = scan_icons(image, library, index, (0, 0, image.width, job["height"]))
        spent += time.perf_counter() - started
        left = list(rows)
        for x, y, names in job["items"]:
            row = next((r for r in left if abs(r.x - x) < 14 and abs(r.y - y) < 14), None)
            if row is None:
                kind = "หาย"
            else:
                left.remove(row)
                kind = ("ผิด" if not set(row.names) & set(names) else "เหมือนเดิม" if len(row.names) <= len(names)
                        else "แยกไม่ออกเพิ่มขึ้น")
            tally[kind] += 1
            if kind != "เหมือนเดิม":
                notes.append(f"{kind}: {job['repo']} {Path(job['path']).name} ({x},{y}) {names[:3]}"
                             f" -> {row and (row.names[:3], round(row.score, 3))}")
        tally["เกินมา"] += len(left)
        notes += [f"เกินมา: {job['repo']} {Path(job['path']).name} ({r.x:.0f},{r.y:.0f}) {r.names[:3]} {r.score:.3f}"
                  for r in left]
    return tally, notes, spent


def synthetic(small: bool, part: int, parts: int) -> tuple[Counter, list[str]]:
    """วางไอคอนช่องเดียวทุกตัวในคลังลงตาราง: เหลื่อมเศษพิกเซล สว่างเพี้ยน มี noise และเลขจำนวน 0-3 หลัก."""
    index, library = world()
    rnd = random.Random(5 + part)
    kind = M.SMALL if small else M.NORMAL
    width, height, navy = 40 + 12 * CELL, 40 + 8 * CELL, (50, 5, 5)
    font = {"0": "111101101101111", "1": "010110010010111", "2": "111001111100111", "5": "111100111001111",
            "7": "111001010010010"}
    tally, notes = Counter(), []
    icons = library.by_shape[1, 1][part::parts]
    for start in range(0, len(icons), 96):
        batch = icons[start:start + 96]
        px = bytearray(bytes((9, 9, 10, 255)) * (width * height))
        fx, fy, gain = rnd.random(), rnd.random(), rnd.uniform(0.85, 1.1)
        numbers = []

        def put(x: int, y: int, colour) -> None:
            at = (y * width + x) * 4
            px[at:at + 3] = bytes(colour)

        for n, icon in enumerate(batch):
            left, top, src = 20 + n % 12 * CELL, 20 + n // 12 * CELL, icon.pixels

            def seen(x: int, y: int, c: int) -> float:
                if x >= CELL or y >= CELL:
                    return navy[c]
                at = (y * CELL + x) * 4
                return min(255, src[at + c] + navy[c] * (255 - src[at + 3]) / 255)

            for y in range(CELL):
                for x in range(CELL):
                    put(left + x, top + y, [max(0, min(255, int(gain * (
                        (1 - fx) * (1 - fy) * seen(x, y, c) + fx * (1 - fy) * seen(x + 1, y, c)
                        + (1 - fx) * fy * seen(x, y + 1, c) + fx * fy * seen(x + 1, y + 1, c))
                        + rnd.gauss(0, 5)))) for c in range(3)])
            number = rnd.choice(("", "1", "2", "7", "10", "25", "75") + (() if small else ("210",)))
            numbers.append(number)
            x0, y0, w, h = (left + 7, top + 10, 2, 2.2) if small else (left + 2, top + 2, 1.4, 1.6)
            white = {(x0 + int(k * (3 * w + 0.9)) + a, y0 + b) for k, digit in enumerate(number)
                     for b in range(int(5 * h)) for a in range(int(3 * w))
                     if font[digit][int(b / h) * 3 + int(a / w)] == "1"}
            for x, y in {(x + a, y + b) for x, y in white for a in (-1, 0, 1) for b in (-1, 0, 1)}:
                put(x, y, (0, 0, 0))
            for x, y in white:
                put(x, y, (250, 250, 250))
        hits = {((h.x - 12) // CELL, (h.y - 12) // CELL): h
                for h in M.match_grid(bytes(px), width, height, M.Grid(20, 20, 12, 8), library, kind)}
        for n, (icon, number) in enumerate(zip(batch, numbers)):
            hit, same = hits.get((n % 12, n // 12)), set(library.same[icon.key])
            result = ("เว้นว่าง" if hit is None else "ถูก" if set(hit.icons) <= same
                      else "แยกไม่ออก" if same & set(hit.icons) else "ผิด")
            tally[result] += 1
            if result == "ผิด":
                notes.append(f"ผิด: {sorted(index[icon.key])[0]} (เลข {number or '-'}) -> "
                             f"{sorted(index[hit.icons[0]])[0]} {hit.score:.3f}")
    return tally, notes


def main() -> int:
    what = sys.argv[1] if len(sys.argv) > 1 else "all"
    if what not in ("all", "real", "synth"):
        print("ใช้: py exam.py [all|real|synth]")
        return 2
    world()  # โหลดราคา/ไอคอนให้เสร็จก่อนแตก process
    parts = 4
    with ProcessPoolExecutor(parts) as pool:
        if what != "synth":
            jobs = fetch()
            done = list(pool.map(grade, [jobs[k::parts] for k in range(parts)]))
            print("ภาพจริง", len(jobs), "ภาพ", dict(sum((d[0] for d in done), Counter())),
                  f"เฉลี่ย {sum(d[2] for d in done) / max(1, len(jobs)):.2f} วินาทีต่อภาพ")
            print("\n".join("  " + note for d in done for note in d[1]))
        if what != "real":
            for small in (False, True):
                done = list(pool.map(synthetic, [small] * parts, range(parts), [parts] * parts))
                print("ภาพสังเคราะห์", "ช่องเล็ก" if small else "ช่องปกติ", dict(sum((d[0] for d in done), Counter())))
                print("\n".join("  " + note for d in done for note in d[1]))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
