"""จำรูปทั้งหน้าจอ: ภาพ -> ย่อ -> หาตาราง -> จำไอคอน -> ราคา. ใช้กับหน้าต่างที่ไม่มีชื่อ (Ritual ฯลฯ).

แยกจาก scan.py (OCR) โดยสิ้นเชิง — คนละปุ่ม คนละเส้นทาง ไม่กระทบผลของ F9.
"""

from __future__ import annotations

from dataclasses import dataclass, replace

from .capture import Capture
from .icon_match import (CELL, CELL_PER_HEIGHT, CELL_SCALES, NORMAL, SINGLE, SMALL, IconLibrary, find_grids,
                         find_slots, match_grid)
from .models import PriceEntry, PriceSnapshot

STASH_WIDTH = 0.65  # stash อยู่ชิดซ้ายของหน้าต่างเกม กว้างไม่เกินเท่านี้ของความสูง
MIN_SLOTS = 3       # ช่องเดี่ยวน้อยกว่านี้ถือว่าเป็นของอย่างอื่นบนจอ
SAME_PRICE = 1.3    # ราคาต่างกันไม่เกินเท่านี้ ถือว่าโชว์ตัวเดียวแทนกันได้


@dataclass(frozen=True, slots=True)
class IconRow:
    """ของหนึ่งชิ้นที่จำได้ (พิกัดจอจริง). names มีหลายชื่อได้ ถ้ารูปเหมือนกัน/แยกไม่ออก."""

    x: float
    y: float
    w: float
    h: float
    names: tuple[str, ...]
    entries: tuple[PriceEntry, ...]
    score: float
    grid: tuple[float, float]  # มุมซ้ายบนของตารางที่ของชิ้นนี้อยู่

    def price(self, unit: str) -> tuple[float, bool] | None:
        """(ราคาต่ำสุดที่เป็นไปได้, แน่ใจไหม). None = ไม่มีข้อมูลซื้อขาย/ไม่มีอัตราของหน่วยนี้.
        ไม่แน่ใจ = รูปนี้เป็นได้หลายอย่างที่ราคาต่างกันหรือบางอย่างไม่รู้ราคา -> โชว์เป็น "อย่างน้อยเท่านี้"."""
        values = [v for e in self.entries if (v := e.value(unit)) is not None]
        if not values:
            return None
        low = min(values)
        return low, max(values) <= low * SAME_PRICE and len(values) == len(self.entries)


def icon_index(snapshot: PriceSnapshot) -> dict[str, dict[str, PriceEntry]]:
    """ลิงก์รูป -> {ชื่อ: ราคา} ของทุกอย่างที่ใช้รูปนั้น (ยูนีคนับแยกตามฐาน)."""
    index: dict[str, dict[str, PriceEntry]] = {}
    with_bases = {key.split("|", 1)[0] for key in snapshot.variants}
    for key, entry in (*snapshot.variants.items(), *snapshot.prices.items()):
        if entry.icon and not (key in with_bases and entry.icon in index):
            index.setdefault(entry.icon, {})[key] = entry
    return index


def fmt_compact(value: float) -> str:
    """ราคาแบบสั้น ให้พอดีช่องเดียวในตาราง."""
    if value >= 10_000:
        return f"{value / 1000:.0f}k"
    if value >= 100:
        return f"{value:.0f}"
    if value >= 1:
        return f"{value:.3g}"
    return f"{value:.2g}" if value >= 0.01 else "<.01"


def crop(cap: Capture, left: int, top: int, width: int, height: int) -> Capture:
    stride = cap.width * 4
    return Capture(
        b"".join(cap.pixels[(top + j) * stride + left * 4:(top + j) * stride + (left + width) * 4]
                 for j in range(height)),
        width, height)


def pick_grids(found):
    """ตารางเดียวกันอาจเจอทั้งสองขนาดช่อง -> เก็บอันที่ระยะช่องวัดได้พอดีกว่า (ใกล้ CELL)."""

    def misfit(item) -> float:
        grid = item[0]
        return abs(grid.pitch_x - CELL) + abs(grid.pitch_y - CELL)

    def box(item):
        g, _, scale, _ = item
        return (g.x / scale, g.y / scale, (g.x + g.cols * g.pitch_x) / scale, (g.y + g.rows * g.pitch_y) / scale)

    # ความกว้างครบ 12 ช่องก่อน (อันที่ขนาดผิดมักจับได้แค่บางส่วน) แล้วค่อยดูความพอดี
    out = []
    for item in sorted(found, key=lambda f: (-f[0].cols, misfit(f))):
        x0, y0, x1, y1 = box(item)
        if not any(x0 < b[2] and b[0] < x1 and y0 < b[3] and b[1] < y1 for b in map(box, out)):
            out.append(item)
    return out


def by_tier(prices: dict[str, PriceEntry], tier: int) -> dict[str, PriceEntry]:
    """exalted / greater exalted / perfect exalted ใช้รูปเดียวกัน ต่างที่เลข II, III มุมช่อง -> เหลือขั้นที่ตรง."""
    if tier not in (1, 2, 3):
        return prices
    family = {name.removeprefix("greater ").removeprefix("perfect ") for name in prices}
    if len(prices) == 1 or len(family) != 1:
        return prices
    (base,) = family
    if "orb" not in base.split():  # rune มีสามขั้นเหมือนกัน แต่เกมไม่เขียนเลขขั้นให้
        return prices
    name = ("", "greater ", "perfect ")[tier - 1] + base
    return {name: prices[name]} if name in prices else prices


def _find_all(source: Capture, game_height: int) -> list[tuple]:
    """ทุกตารางและช่องเดี่ยวในภาพ: [(ตาราง, ภาพที่ย่อแล้ว, อัตราย่อ, แบบช่อง)]."""
    from .icons import resize_capture

    def look(image: Capture, factor: float, columns: int):
        scale = CELL / (CELL_PER_HEIGHT * game_height * factor)
        small = resize_capture(image, scale)
        return [(g, small, scale) for g in find_grids(small.pixels, small.width, small.height, columns)], small, scale

    found, sizes = [], []
    for factor in CELL_SCALES:
        grids, small, scale = look(source, factor, NORMAL.cols)
        found += [(*item, NORMAL) for item in grids]
        sizes.append((small, scale))
    left = crop(source, 0, 0, min(source.width, round(game_height * STASH_WIDTH)), source.height)
    for factor in CELL_SCALES:
        grids, _, _ = look(left, factor * SMALL.size, SMALL.cols)
        # ตารางจริงกว้าง 24 ช่อง; แคบกว่ามาก = จับลายอื่นบนจอ
        grids = [(*item, SMALL) for item in grids if item[0].cols * 3 >= SMALL.cols * 2]
        if grids:
            found += grids
            break
    picked = pick_grids(found)
    if not any(kind is SMALL for *_, kind in picked):  # เปิด stash แบบตารางอยู่ = ไม่มีแท็บช่องเดี่ยว
        small, scale = sizes[0]
        # ตารางที่เจอตอนย่ออีกขนาด -> พิกัดของภาพนี้
        taken = [replace(g, x=g.x * scale / s, y=g.y * scale / s,
                         pitch_x=g.pitch_x * scale / s, pitch_y=g.pitch_y * scale / s) for g, _, s, _ in picked]
        panel = crop(small, 0, 0, min(small.width, round(game_height * STASH_WIDTH * scale)), small.height)
        slots = find_slots(panel.pixels, panel.width, panel.height, taken)
        if slots is not None and slots.cols >= MIN_SLOTS:
            picked.append((slots, small, scale, SINGLE))
    return picked


def scan_icons(cap: Capture, library: IconLibrary, index: dict[str, dict[str, PriceEntry]],
               window: tuple[int, int, int, int] | None = None) -> tuple[int, list[IconRow]]:
    """คืน (จำนวนตารางที่เจอ, ของที่จำได้). window = พื้นที่หน้าต่างเกม (left, top, w, h) —
    ขนาดช่องขึ้นกับความสูงหน้าต่าง จึงต้องรู้ถ้าเกมไม่ได้เต็มจอ. หาไม่เจอจะลองทั้งจอ."""
    full = (0, 0, cap.width, cap.height)
    areas = [(full, cap.height)]  # (พื้นที่ที่สแกน, ความสูงของเกมในพื้นที่นั้น)
    if window is not None:
        left, top = max(0, window[0]), max(0, window[1])
        right = min(cap.width, window[0] + window[2])
        bottom = min(cap.height, window[1] + window[3])
        if right - left >= 400 and bottom - top >= 300:
            # หน้าต่างล้นออกนอกจอ: ขนาดช่องยังขึ้นกับความสูงจริง ไม่ใช่ส่วนที่เห็น
            areas.insert(0, ((left, top, right - left, bottom - top), window[3]))
    for area, game_height in dict.fromkeys(areas):
        left, top, width, height = area
        source = cap if area == full else crop(cap, *area)
        grids = _find_all(source, game_height)
        if not grids:
            continue
        rows = []
        for grid, small, scale, kind in grids:
            for hit in match_grid(small.pixels, small.width, small.height, grid, library, kind):
                prices = by_tier({name: entry for key in hit.icons
                                  for name, entry in index.get(key, {}).items()}, hit.tier)
                if prices:
                    rows.append(IconRow(left + hit.x / scale, top + hit.y / scale,
                                        hit.w / scale, hit.h / scale,
                                        tuple(prices), tuple(prices.values()), hit.score,
                                        (left + grid.x / scale, top + grid.y / scale)))
        return len(grids), rows
    return 0, []
