"""จำรูปทั้งหน้าจอ: ภาพ -> ย่อ -> หาตาราง -> จำไอคอน -> ราคา. ใช้กับหน้าต่างที่ไม่มีชื่อ (Ritual ฯลฯ).

แยกจาก scan.py (OCR) โดยสิ้นเชิง — คนละปุ่ม คนละเส้นทาง ไม่กระทบผลของ F9.
"""

from __future__ import annotations

from dataclasses import dataclass

from .capture import Capture
from .icon_match import CELL, CELL_PER_HEIGHT, CELL_SCALES, IconLibrary, find_grids, match_grid
from .models import PriceEntry, PriceSnapshot

SAME_PRICE = 1.3  # ราคาต่างกันไม่เกินเท่านี้ ถือว่าโชว์ตัวเดียวแทนกันได้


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
        g, _, scale = item
        return (g.x / scale, g.y / scale, (g.x + g.cols * g.pitch_x) / scale, (g.y + g.rows * g.pitch_y) / scale)

    # ความกว้างครบ 12 ช่องก่อน (อันที่ขนาดผิดมักจับได้แค่บางส่วน) แล้วค่อยดูความพอดี
    out = []
    for item in sorted(found, key=lambda f: (-f[0].cols, misfit(f))):
        x0, y0, x1, y1 = box(item)
        if not any(x0 < b[2] and b[0] < x1 and y0 < b[3] and b[1] < y1 for b in map(box, out)):
            out.append(item)
    return out


def scan_icons(cap: Capture, library: IconLibrary, index: dict[str, dict[str, PriceEntry]],
               window: tuple[int, int, int, int] | None = None) -> tuple[int, list[IconRow]]:
    """คืน (จำนวนตารางที่เจอ, ของที่จำได้). window = พื้นที่หน้าต่างเกม (left, top, w, h) —
    ขนาดช่องขึ้นกับความสูงหน้าต่าง จึงต้องรู้ถ้าเกมไม่ได้เต็มจอ. หาไม่เจอจะลองทั้งจอ."""
    from .icons import resize_capture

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
        found = []  # (ตาราง, ภาพที่ย่อแล้ว, อัตราย่อ)
        for factor in CELL_SCALES:
            scale = CELL / (CELL_PER_HEIGHT * game_height * factor)
            small = resize_capture(source, scale)
            found += [(g, small, scale) for g in find_grids(small.pixels, small.width, small.height)]
        if not found:
            continue
        rows = []
        grids = pick_grids(found)
        for grid, small, scale in grids:
            for hit in match_grid(small.pixels, small.width, small.height, grid, library):
                prices = {name: entry for key in hit.icons for name, entry in index.get(key, {}).items()}
                if prices:
                    rows.append(IconRow(left + hit.x / scale, top + hit.y / scale,
                                        hit.w / scale, hit.h / scale,
                                        tuple(prices), tuple(prices.values()), hit.score))
        return len(grids), rows
    return 0, []
