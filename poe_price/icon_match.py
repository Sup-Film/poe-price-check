"""จำไอเทมจาก "รูปไอคอน" ในตาราง (Ritual, กระเป๋า, stash) — Python ล้วน ไม่แตะจอ/เน็ต.

ใช้กับหน้าต่างที่ไม่มีชื่อให้ OCR อ่าน. ทำงานบนภาพที่ย่อให้ 1 ช่อง = CELL พิกเซลแล้ว:
  1. find_grids   หาตารางช่อง จากเส้นคั่นที่ห่างเท่ากันทุก CELL พิกเซล
  2. find_slots   หาช่องเดี่ยวที่ไม่เป็นตาราง (แท็บเงิน, essence ฯลฯ) จากพื้นน้ำเงินที่มีขอบครบ
  3. match_grid   ช่องที่มีของ (พื้นหลังสี) -> เทียบกับรูปทุกตัวที่ขนาดช่องเท่ากัน

การเทียบทำสองชั้นให้เร็วพอโดยไม่ต้องพึ่ง numpy: ชั้นหยาบ 8x8 ต่อช่องคัดเหลือไม่กี่ตัว
แล้วชั้นละเอียด 16x16 ตัดสิน. คะแนน = normalized correlation รวมทุกช่องสี (1.0 = เหมือนเป๊ะ)
จึงทนความสว่างต่างกัน แต่ยังแยก omen ที่รูปทรงเดียวกันคนละสีได้.

งานหนักทั้งหมดใช้เลขจำนวนเต็มยาวของ Python แทน SIMD: หนึ่งเลขแบ่งเป็นช่องละ 16/32/64 บิต
ช่องละหนึ่งค่า การบวก/คูณครั้งเดียวจึงทำทุกช่องพร้อมกันใน C. ขนาดช่องเผื่อผลรวมสูงสุดไว้แล้วเสมอ
"""

from __future__ import annotations

import re
from array import array
from dataclasses import dataclass, replace
from itertools import repeat
from math import sqrt, sumprod
from operator import itemgetter
from struct import unpack

CELL = 32               # พิกเซลต่อช่อง หลังย่อภาพแล้ว
COARSE = 8              # พิกเซลต่อช่อง ของชั้นหยาบ (คัดตัวเลือก)
FINE = 16               # พิกเซลต่อช่อง ของชั้นละเอียด (ตัดสิน) — ละเอียดกว่านี้กลับแย่ลง เพราะ
                        # ตำแหน่งที่เหลื่อมกันแค่เศษพิกเซลก็ทำให้ลายเล็ก ๆ ไม่ตรงกันแล้ว

# ขนาดช่องต่อความสูงหน้าต่างเกม (1080p = 52.67px) — UI ของ PoE ยืดตามความสูงจออย่างเดียว
CELL_PER_HEIGHT = 52.67 / 1080
# โหมดจอย (controller UI) วาดกระเป๋าใหญ่กว่าตาราง Ritual ที่เปิดคู่กันเล็กน้อย -> ต้องลองทั้งสองขนาด
CELL_SCALES = (1.0, 54.0 / 52.67)

TIE_MARGIN = 0.04       # ตัวรองห่างไม่ถึงเท่านี้ = แยกไม่ออก
# ชิ้นที่เริ่มจากช่องที่ดูว่างต้องมั่นใจกว่าปกติ: ในจอสังเคราะห์ ส่วนหนึ่งของของชิ้นใหญ่ที่ไม่รู้จัก
# หลุดมาเป็นของชิ้นเล็กได้คะแนนถึง 0.91 (ของจริงบนภาพจริงได้ 0.89-0.99)
HIDDEN_MIN_SCORE = 0.93
_CERTAIN = 0.93         # เชื่อได้เลย: ไม่ต้องลองขนาดอื่น และใช้วัดระยะเหลื่อมของตารางได้
_SETTLE_ON = 9          # จำได้ชัดกี่ชิ้นถึงพอวัดระยะเหลื่อมของตาราง
_VISIBLE = 1.0          # ส่วนต่างของรูปคล้ายกันต้องแรงกว่าความคลาดเคลื่อนของภาพกี่เท่า (_closer)
_SAME_FIT = 0.03        # เว้นที่ตัวเลขสองแบบ คะแนนต่างกันไม่ถึงเท่านี้ = เข้ากันดีเท่ากัน
_LEAST = 0.05           # เหลือพิกเซลให้เทียบน้อยกว่าเท่านี้ของช่อง = เทียบไม่ได้
_THIN = 0.10            # ชั้นคัด: เหลือน้อยกว่าเท่านี้ของช่อง คะแนนเชื่อไม่ได้ (_Sheet.thin)
_SCANT = 0.13           # เหลือพิกเซลให้เทียบน้อยกว่าเท่านี้ของช่อง ต้องได้คะแนนถึง _SCANT_SCORE
_SCANT_SCORE = 0.90
_COARSE_START = 0.45    # ชั้นหยาบก่อนเลื่อน: ต่ำกว่านี้ไม่มีทางใช่
_COARSE_MIN = 0.6       # ชั้นหยาบหลังเลื่อน: ต่ำกว่านี้ไม่ส่งไปชั้นละเอียด
_ALPHA_MIN = 76         # พิกเซลไอคอนที่ใสกว่านี้ไม่เอามาเทียบ
_NAVY = (50, 5, 5)      # พื้นหลังช่องที่มีของ (B, G, R) — ใช้ในชั้นหยาบ

_LINE_CONTRAST = 20     # เส้นตารางต้องสว่างกว่าพิกเซลข้าง ๆ เท่านี้ (รวมสองข้าง)
_MAX_ROWS = 24          # สูงสุดคือ stash แบบช่องเล็ก
_MIN_GRID_CELLS = 12    # เล็กกว่านี้ถือว่าเป็นลายพื้นหลัง ไม่ใช่ตารางจริง


# ส่วนของช่องที่ตัวเลขทับ ไม่เอามาเทียบ: (ซ้าย, บน, ขวา, ล่าง) หน่วย 1/32 ช่อง
_Marks = tuple[tuple[int, int, int, int], ...]
_CORNER = (15, 18, 32, 32)  # ขวาล่าง: เลข level / ขั้นของ currency (II, III) / ตรา "จองไว้" ของ Ritual


@dataclass(frozen=True, slots=True)
class CellKind:
    """ช่องแบบหนึ่งของเกม. marks = ตำแหน่งตัวเลขที่เป็นไปได้ (ลองทุกแบบ เอาแบบที่เข้ากันสุด);
    ว่าง = ตัวเลขทับกลางรูป จึงหาตำแหน่งจริงจากภาพ (_digits)."""

    size: float                  # ขนาดช่อง เทียบกับช่องปกติ
    cols: int                    # ตารางกว้างกี่ช่อง
    marks: tuple[_Marks, ...] = ()
    look: int = COARSE           # ชั้นคัดตัวเลือก: พิกเซลต่อช่อง
    tries: int = 32              # ชั้นละเอียดลองกี่ตัวต่อช่อง
    # มั่นใจพอเมื่อคะแนนถึง sure หรือถึง clear และทิ้งห่างที่สอง gap
    # (ภาพจริงราว 40 ภาพ: ของที่ถูกส่วนใหญ่ได้ 0.89-0.99)
    sure: float = 0.84
    clear: float = 0.80
    gap: float = 0.10
    faded: float = 0.0           # รูปจางกว่าไอคอนจริงต่ำกว่าเท่านี้ = เกมวาดไว้บอกว่าช่องนี้ของอะไร ไม่มีของ


NORMAL = CellKind(1.0, 12, tuple(((0, 0, wide, 11), _CORNER) for wide in (9, 18, 25)))
# แท็บเงิน ฯลฯ: เกมวาดรูปจาง ๆ ไว้ในช่องที่ยังไม่มีของ
SINGLE = replace(NORMAL, faded=0.5)
# stash แบบช่องเล็ก (24x24): ตัวเลขใหญ่เท่าเดิมในช่องที่เล็กลงครึ่งหนึ่ง จึงเหลือรูปให้เทียบน้อย
SMALL = CellKind(0.5, 24, look=FINE, tries=12, sure=0.90, clear=0.87, gap=0.04)
_ONE_DIGIT = ((6, 8, 20, 24),)


@dataclass(frozen=True, slots=True)
class Grid:
    """ตารางที่เจอ: มุมซ้ายบน (พิกเซลของภาพที่ย่อแล้ว) + จำนวนช่อง + ระยะห่างช่องที่วัดได้จริง
    (ใกล้ CELL แต่ไม่เป๊ะ — ถ้าไม่วัด ความคลาดเคลื่อนจะสะสมจนช่องท้าย ๆ เหลื่อมไปหลายพิกเซล)."""

    x: float
    y: float
    cols: int
    rows: int
    pitch_x: float = CELL
    pitch_y: float = CELL

    def cell(self, i: int, j: int) -> tuple[int, int]:
        """มุมซ้ายบนของช่อง (คอลัมน์ i, แถว j)."""
        return round(self.x + i * self.pitch_x), round(self.y + j * self.pitch_y)

    def settled(self, found: list[tuple[int, int, int, int]]) -> Grid:
        """ตารางที่ช่อง (i, j) ใน found = (i, j, dx, dy) เลื่อนไปตามที่วัดได้ (ลากเส้นตรงผ่านทุกจุด)."""
        x, pitch_x = _line([(i, i * self.pitch_x + dx) for i, _, dx, _ in found], self.pitch_x)
        y, pitch_y = _line([(j, j * self.pitch_y + dy) for _, j, _, dy in found], self.pitch_y)
        return replace(self, x=self.x + x, y=self.y + y, pitch_x=pitch_x, pitch_y=pitch_y)


def _line(points: list[tuple[int, float]], pitch: float) -> tuple[float, float]:
    """(จุดเริ่ม, ระยะช่อง) ของเส้นตรงที่ผ่าน (ลำดับช่อง, ตำแหน่ง). จุดกระจุกกันเกินไป = ใช้ pitch เดิม."""
    n = len(points)
    middle = sorted(at - k * pitch for k, at in points)[n // 2]
    points = [(k, at) for k, at in points if abs(at - k * pitch - middle) <= 2]
    n = len(points)
    mean_k, mean_at = sum(k for k, _ in points) / n, sum(at for _, at in points) / n
    spread = sum((k - mean_k) ** 2 for k, _ in points)
    if max(k for k, _ in points) - min(k for k, _ in points) >= 4 and n >= 4:
        pitch = sum((k - mean_k) * (at - mean_at) for k, at in points) / spread
    return mean_at - mean_k * pitch, pitch


@dataclass(frozen=True, slots=True)
class Slots:
    """ช่องเดี่ยวที่วางกระจาย ไม่เป็นตาราง (แท็บเงิน ฯลฯ) ใช้แทน Grid ได้: คอลัมน์ i = ช่องที่ i."""

    corners: tuple[tuple[int, int], ...]
    rows: int = 1

    @property
    def cols(self) -> int:
        return len(self.corners)

    @property
    def x(self) -> int:
        return min(x for x, _ in self.corners)

    @property
    def y(self) -> int:
        return min(y for _, y in self.corners)

    def cell(self, i: int, j: int) -> tuple[int, int]:
        return self.corners[i]


@dataclass(frozen=True, slots=True)
class IconHit:
    """ของหนึ่งชิ้นที่จำได้. x,y,w,h เป็นพิกเซลของภาพที่ย่อแล้ว.
    icons = ไอคอนที่คะแนนใกล้กันจนแยกไม่ออก (ตัวแรก = คะแนนสูงสุด).
    tier = ขั้นของ currency ตามเลขโรมันมุมขวาล่าง (1 = ไม่มีเลข, 2 = II, 3 = III); 0 = ช่องเล็กไป อ่านไม่ได้."""

    x: int
    y: int
    w: int
    h: int
    icons: tuple[str, ...]
    score: float
    tier: int = 0


# ---- ไอคอนต้นแบบ -----------------------------------------------------------


class IconTemplate:
    """ไอคอนหนึ่งรูป: BGRA premultiplied ขนาด (w*CELL) x (h*CELL)."""

    __slots__ = ("key", "w", "h", "pixels", "coarse", "_arts")

    def __init__(self, key: str, w: int, h: int, pixels: bytes, coarse: bytes | None = None) -> None:
        if len(pixels) != w * h * CELL * CELL * 4:
            raise ValueError(f"ขนาดไอคอนไม่ตรง: {key}")
        self.key, self.w, self.h, self.pixels = key, w, h, pixels
        self.coarse = coarse if coarse is not None else shrink(pixels, w * CELL, h * CELL, CELL // COARSE)
        self._arts: dict[tuple[int, _Marks], _Art] = {}

    def small(self, cell: int) -> bytes:
        """รูปที่ย่อเหลือช่องละ cell พิกเซล."""
        return self.coarse if cell == COARSE else shrink(self.pixels, self.w * CELL, self.h * CELL, CELL // cell)

    def art(self, cell: int, marks: _Marks) -> _Art:
        """รูปที่ย่อแล้ว โดยเว้นส่วนที่ตัวเลขทับ (สร้างครั้งแรกที่ใช้)."""
        art = self._arts.get((cell, marks))
        if art is None:
            art = self._arts[cell, marks] = _Art(self.small(cell), self.w, self.h, cell, marks)
        return art


class IconLibrary:
    """ไอคอนทั้งหมด จัดกลุ่มตามขนาดช่อง. รูปที่พิกเซลเหมือนกันเป๊ะเทียบครั้งเดียว
    ไม่งั้นรูปฝาแฝดจะแย่งที่กันใน รายชื่อที่คัดไว้ แล้วตัวที่ราคาถูกสุดอาจหลุดไป."""

    def __init__(self, icons=()) -> None:
        self.by_shape: dict[tuple[int, int], list[IconTemplate]] = {}
        self.same: dict[str, list[str]] = {}  # key ของตัวแทน -> ทุก key ที่ใช้รูปเดียวกัน
        groups: dict[tuple[int, int, bytes], list[str]] = {}
        for icon in icons:
            picture = icon.w, icon.h, icon.pixels
            keys = groups.get(picture)
            if keys is None:
                keys = groups[picture] = self.same[icon.key] = []
                self.by_shape.setdefault((icon.w, icon.h), []).append(icon)
            keys.append(icon.key)
        self._sheets: dict[tuple[tuple[int, int], int], _Sheet] = {}

    def sheet(self, shape: tuple[int, int], cell: int) -> _Sheet:
        sheet = self._sheets.get((shape, cell))
        if sheet is None:
            sheet = self._sheets[shape, cell] = _Sheet(self.by_shape[shape], cell)
        return sheet

    def __len__(self) -> int:
        return sum(map(len, self.same.values()))


def shrink(pixels: bytes, w: int, h: int, step: int) -> bytes:
    """ย่อภาพ 4 channel ลง step เท่า (เฉลี่ยทั้งบล็อก ปัดลง). step = 2 หรือ 4; w, h หาร step ลงตัว."""
    # หนึ่งช่องสี = 16 บิต (พอสำหรับ 16 x 255) แล้วเลื่อนบิตแทนการหาร
    px = memoryview(pixels).cast("I")  # 1 ตัว = 1 พิกเซล
    size = w * h * 4 // (step * step)
    wide = bytearray(size * 2)
    total = 0
    for dy in range(step):
        for dx in range(step):
            wide[::2] = b"".join([px[y * w + dx:(y + 1) * w:step].tobytes() for y in range(dy, h, step)])
            total += int.from_bytes(wide, "little")
    return (total >> (step * step).bit_length() - 1).to_bytes(size * 2, "little")[::2]


# ภาพที่เอามาเทียบเรียงแบบแยกสี: B ทุกพิกเซล, G ทุกพิกเซล, R ทุกพิกเซล.
# "ตำแหน่ง" ในส่วนนี้ = ลำดับในการเรียงแบบนั้น


def _boxes(marks: _Marks, cell: int) -> list[tuple[int, int, int, int]]:
    """กรอบใน marks เป็นพิกเซลของช่องขนาด cell (ปัดออก)."""
    return [(x0 * cell // 32, y0 * cell // 32, -(-x1 * cell // 32), -(-y1 * cell // 32))
            for x0, y0, x1, y1 in marks]


def _hidden(marks: _Marks) -> int:
    return sum((x1 - x0) * (y1 - y0) for x0, y0, x1, y1 in marks)


def _inside(boxes, x: int, y: int) -> bool:
    return any(x0 <= x < x1 and y0 <= y < y1 for x0, y0, x1, y1 in boxes)


class _Art:
    """รูปไอคอนย่อแล้ว เก็บเฉพาะพิกเซลที่ใช้เทียบ (ทึบพอ และไม่ถูกตัวเลขบัง).
    usable = เหลือพิกเซลพอจะเทียบไหม."""

    __slots__ = ("where", "usable", "pick", "pick_pixels", "_colours", "_clear", "_navy")

    def __init__(self, small: bytes, w: int, h: int, cell: int, marks: _Marks) -> None:
        width, count = w * cell, w * h * cell * cell
        self._navy: _Template | bool | None = None
        hidden = _boxes(marks, cell)
        alpha = small[3::4]
        pixels = []
        for p, a in enumerate(alpha):
            if a > _ALPHA_MIN:
                y, x = divmod(p, width)
                if not _inside(hidden, x, y):
                    pixels.append(p)
        self.where = tuple(p + c * count for c in range(3) for p in pixels)
        self.usable = len(pixels) >= max(2, cell * cell * _LEAST)
        if self.usable:
            self.pick, self.pick_pixels = itemgetter(*self.where), itemgetter(*pixels)
            self._colours = [[small[p * 4 + c] * 255 for p in pixels] for c in range(3)]
            self._clear = [255 - alpha[p] for p in pixels]

    def on_navy(self) -> _Template | None:
        """on(_NAVY) ที่จำผลไว้ (ชั้นคัดใช้ซ้ำทุกช่อง)."""
        if self._navy is None:
            self._navy = self.on(_NAVY) or False
        return self._navy or None

    def on(self, bg) -> _Template | None:
        """แม่แบบของรูปนี้เมื่อวางบนพื้นหลังสี bg. None = รูปใส/เรียบเกินจะเทียบ."""
        if not self.usable:
            return None
        values = [v + b * k for colour, b in zip(self._colours, bg) for v, k in zip(colour, self._clear)]
        template = _Template(self, values)
        return template if template.var > 0.5 else None


class _Template:
    """สีของรูปบนพื้นหลังหนึ่งสี (x255 จึงเป็นจำนวนเต็มเป๊ะ) + ค่าสถิติที่ใช้คิดคะแนน."""

    __slots__ = ("art", "values", "total", "var")

    def __init__(self, art: _Art, values: list[int]) -> None:
        self.art, self.values, self.total = art, values, sum(values)
        self.var = sumprod(values, values) - self.total * self.total / len(values)


class _Sheet:
    """ไอคอนทุกตัวของขนาดหนึ่ง มัดรวมกันเพื่อเทียบกับภาพเดียวพร้อมกันหมด:
    เลขตัวที่ k = ค่าที่ตำแหน่ง k ของทุกไอคอน ไอคอนละ 32 บิต. สีปัดเหลือ 8 บิตให้พอช่อง
    (ใช้คัดตัวเลือกเท่านั้น คะแนนจริงคิดใหม่จาก _Strip). cell = พิกเซลต่อช่อง."""

    def __init__(self, icons: list[IconTemplate], cell: int) -> None:
        self.cell, self._shape = cell, (icons[0].w, icons[0].h)
        self._least = max(2, cell * cell * _LEAST)
        self.icons: list[IconTemplate] = []
        colours, squares, masks = [], [], []
        for icon in icons:
            template = _Art(icon.small(cell), icon.w, icon.h, cell, ()).on(_NAVY)
            if template is None:
                continue
            count = icon.w * icon.h * cell * cell
            row, square, mask = [0] * (count * 3), [0] * count, bytearray(count)
            for p, v in zip(template.art.where, template.values):
                v = (v + 127) // 255
                row[p] = v
                square[p % count] += v * v
                mask[p % count] = 1
            self.icons.append(icon)
            colours.append(row)
            squares.append(square)
            masks.append(mask)
        self._colours, self._squares, self._masks = (
            [int.from_bytes(array("I", column).tobytes(), "little") for column in zip(*rows)]
            for rows in (colours, squares, masks))
        self._views: dict[_Marks, tuple] = {}

    def _view(self, marks: _Marks) -> tuple:
        """(ตัวหยิบสี, ตัวหยิบพิกเซล, สีที่เทียบ, พิกเซลที่เทียบ, ค่าสถิติของทุกไอคอน) เมื่อเว้นส่วนที่ตัวเลขทับ."""
        view = self._views.get(marks)
        if view is None:
            w, h, cell = *self._shape, self.cell
            count, hidden = w * h * cell * cell, _boxes(marks, cell)
            seen = [p for p in range(count) if not _inside(hidden, p % (w * cell), p // (w * cell))]
            colours = [self._colours[p + c * count] for c in range(3) for p in seen]
            masks = [self._masks[p] for p in seen]
            stats = []
            for n, total, square in zip(self._unpack(sum(masks)), self._unpack(sum(colours)),
                                        self._unpack(sum(self._squares[p] for p in seen))):
                var = square - total * total / (3 * n) if n else 0.0
                stats.append((3 * n, total / (3 * n), var) if n >= self._least and var > 1.0 else None)
            view = self._views[marks] = (itemgetter(*(p + c * count for c in range(3) for p in seen)),
                                         itemgetter(*seen), colours, masks, stats)
        return view

    def _unpack(self, lanes: int) -> tuple[int, ...]:
        count = len(self.icons)
        return unpack(f"<{count}I", lanes.to_bytes(count * 4, "little"))

    def thin(self, marks: _Marks) -> list[IconTemplate]:
        """ไอคอนผอมที่พอเว้นส่วนตัวเลขแล้วแทบไม่เหลือให้เทียบในขนาดนี้."""
        least = 3 * self.cell * self.cell * _THIN
        return [icon for icon, stat in zip(self.icons, self._view(marks)[4]) if stat is None or stat[0] < least]

    def scores(self, patch: bytes, marks: _Marks) -> list[float]:
        """คะแนนของภาพนี้กับไอคอนทุกตัว (ลำดับเดียวกับ self.icons). เทียบไม่ได้ = 0."""
        if not self.icons:
            return []
        pick, pick_pixels, colours, masks, stats = self._view(marks)
        third = len(patch) // 3
        bgr = pick_pixels(list(zip(patch[:third], patch[third:2 * third], patch[2 * third:])))
        dots = self._unpack(sumprod(colours, pick(patch)))
        totals = self._unpack(sumprod(masks, [b + g + r for b, g, r in bgr]))
        squares = self._unpack(sumprod(masks, [b * b + g * g + r * r for b, g, r in bgr]))
        return [(d - t * stat[1]) / sqrt(v * stat[2])
                if stat is not None and (v := q - t * t / stat[0]) > 1.0 else 0.0
                for d, t, q, stat in zip(dots, totals, squares, stats)]


_SQUARE_LOW = bytes(v * v & 255 for v in range(256))
_SQUARE_HIGH = bytes(v * v >> 8 for v in range(256))


class _Strip:
    """ภาพจุดเดียวกันที่เลื่อนไปหลายระยะ มัดรวมกันเพื่อเทียบกับแม่แบบเดียวพร้อมกันหมด:
    เลขตัวที่ k = ค่าที่ตำแหน่ง k ของทุกระยะ ระยะละ 64 บิต."""

    def __init__(self, patches: list[bytes]) -> None:
        self._count = len(patches)
        stride = 8 * self._count
        size = len(patches[0]) * stride
        wide = bytearray(size)
        both = bytearray(size)  # 32 บิตล่าง = ค่า, 32 บิตบน = ค่ายกกำลังสอง
        for k, patch in enumerate(patches):
            wide[k * 8::stride] = patch
            both[k * 8::stride] = patch
            both[k * 8 + 4::stride] = patch.translate(_SQUARE_LOW)
            both[k * 8 + 5::stride] = patch.translate(_SQUARE_HIGH)
        third = size // 3
        summed = sum(int.from_bytes(both[i:i + third], "little") for i in range(0, size, third))
        little = repeat("little")
        self._colours = list(map(int.from_bytes, unpack(f"{stride}s" * (size // stride), wide), little))
        self._pixels = list(map(int.from_bytes, unpack(f"{stride}s" * (third // stride),
                                                       summed.to_bytes(third, "little")), little))

    def scores(self, template: _Template) -> list[float]:
        """คะแนนของแม่แบบนี้ที่แต่ละระยะ (ลำดับเดียวกับ patches)."""
        art, k = template.art, self._count
        dots = unpack(f"<{k}Q", sumprod(art.pick(self._colours), template.values).to_bytes(8 * k, "little"))
        sums = unpack(f"<{2 * k}I", sum(art.pick_pixels(self._pixels)).to_bytes(8 * k, "little"))
        n, var = len(template.values), template.var
        mean = template.total / n
        return [(d - t * mean) / sqrt(v * var) if (v := q - t * t / n) > 1.0 else 0.0
                for d, t, q in zip(dots, sums[::2], sums[1::2])]


class _View:
    """ภาพหน้าจอแถว top..bottom ที่ย่อไว้ทุกจุดเริ่มแล้ว — หยิบภาพย่อที่ตำแหน่งไหนก็ได้โดยไม่ต้องคำนวณซ้ำ."""

    def __init__(self, pixels: bytes, width: int, top: int, bottom: int) -> None:
        self._width, self._top, self._bottom = width, top, bottom
        area = pixels[top * width * 4:bottom * width * 4]
        count = width * (bottom - top)
        low = int.from_bytes(b"\xff\0" * count, "little")
        self._planes: dict[int, list[bytes]] = {2: [], 4: []}
        for c in range(3):
            wide = bytearray(count * 2)
            wide[::2] = area[c::4]
            v = int.from_bytes(wide, "little")
            for step in (2, 4):  # ผลรวม 2x2 ต่อกันสี่บล็อก = ผลรวม 4x4
                v += v >> 8 * step
                v += v >> 8 * step * width
                self._planes[step].append(((v >> step) & low).to_bytes(count * 2, "little")[::2])

    def patch(self, step: int, x: int, y: int, w: int, h: int) -> bytes | None:
        """พื้นที่ (x, y, w, h) ย่อลง step เท่า เรียงแบบแยกสี. None = เลยขอบภาพ."""
        if x < 0 or y < self._top or x + w > self._width or y + h > self._bottom:
            return None
        first = (y - self._top) * self._width + x
        starts = range(first, first + h * self._width, step * self._width)
        return b"".join([plane[s:s + w:step] for plane in self._planes[step] for s in starts])


# ---- หาตาราง ---------------------------------------------------------------


def _line_bits(rows: list[bytes], length: int) -> list[int]:
    """rows = แถวพิกเซลที่สุ่มมา. คืน bits[x] = จำนวนเต็มที่ byte ที่ i เป็น 1 ถ้าแถว i
    มีเส้นสว่างบาง ๆ ที่ตำแหน่ง x (±1 พิกเซล)."""
    # ช่องละ 16 บิต: บิตบนสุดติดเมื่อ 2a - b - c > _LINE_CONTRAST (a = พิกเซลกลาง ห่าง b, c ข้างละ 2)
    count = length * len(rows)
    wide = bytearray(count * 2)
    wide[::2] = b"".join(rows)
    v = int.from_bytes(wide, "little")
    bias = int.from_bytes((0x7FFF - _LINE_CONTRAST).to_bytes(2, "little") * count, "little")
    ones = int.from_bytes(b"\1\0" * count, "little")
    over = (((v >> 32 << 1) + bias - v - (v >> 64)) >> 15) & ones
    flags = b"\0\0" + over.to_bytes(count * 2, "little")[::2]
    # สองพิกเซลริมแต่ละข้างไม่มีเพื่อนบ้านครบ -> ไม่นับเป็นเส้น
    raw = [int.from_bytes(flags[x:count:length], "little") if 2 <= x < length - 2 else 0
           for x in range(length)]
    return [(raw[x - 1] if x else 0) | raw[x] | (raw[x + 1] if x + 1 < length else 0)
            for x in range(length)]


_SAMPLE = 2             # สุ่มทุกกี่แถว ตอนหาเส้น
_SEG = CELL // _SAMPLE  # จำนวนแถวที่สุ่มต่อหนึ่งช่อง
_SEG_MASK = (1 << (8 * _SEG)) - 1


def _phases(bits: list[int], limit: int = 6) -> list[int]:
    """ตำแหน่งเริ่ม (mod CELL) ที่มีเส้นห่างกัน CELL พอดีมากที่สุด."""
    votes = [0] * CELL
    for x in range(len(bits) - CELL):
        votes[x % CELL] += (bits[x] & bits[x + CELL]).bit_count()
    out: list[int] = []
    for p in sorted(range(CELL), key=votes.__getitem__, reverse=True):
        if all(min(abs(p - q), CELL - abs(p - q)) > 2 for q in out):
            out.append(p)
        if len(out) == limit:
            break
    return out


def _trim(part: set[tuple[int, int]], px: int, py: int) -> Grid | None:
    """กลุ่มช่อง -> ตารางสี่เหลี่ยม: ตัดแถว/คอลัมน์ริมที่เต็มไม่ถึงครึ่งทิ้ง (ฉากหลังที่บังเอิญ
    มีเส้นต่อออกไปจากตารางจริง). คืน None ถ้าเหลือเล็กเกินจะเป็นตาราง."""
    i0, i1 = min(i for i, _ in part), max(i for i, _ in part)
    j0, j1 = min(j for _, j in part), max(j for _, j in part)
    while i0 <= i1 and j0 <= j1:
        cols, rows = i1 - i0 + 1, j1 - j0 + 1
        if sum((i0, j) in part for j in range(j0, j1 + 1)) * 2 < rows:
            i0 += 1
        elif sum((i1, j) in part for j in range(j0, j1 + 1)) * 2 < rows:
            i1 -= 1
        elif sum((i, j0) in part for i in range(i0, i1 + 1)) * 2 < cols:
            j0 += 1
        elif sum((i, j1) in part for i in range(i0, i1 + 1)) * 2 < cols:
            j1 -= 1
        elif cols * rows < _MIN_GRID_CELLS or min(cols, rows) < 2:
            return None
        else:
            return Grid(px + i0 * CELL, py + j0 * CELL, cols, rows)
    return None


def _take_connected(cells: set[tuple[int, int]]) -> set[tuple[int, int]]:
    """ดึงกลุ่มช่องที่ติดกันออกมาหนึ่งกลุ่ม (ลบออกจาก cells)."""
    stack = [cells.pop()]
    part = set(stack)
    while stack:
        i, j = stack.pop()
        for nb in ((i + 1, j), (i - 1, j), (i, j + 1), (i, j - 1)):
            if nb in cells:
                cells.remove(nb)
                part.add(nb)
                stack.append(nb)
    return part


def _grow(grid: Grid, pixels: bytes, width: int, height: int, edges, max_cols: int) -> Grid:
    """ขยายตารางให้ครบ. แกนที่หาได้ตอนแรกมาจาก "ช่องว่าง" ที่เห็นเส้นชัด — ช่องที่มีของ
    เส้นจะจางจนหลุดไป จึงต่อออกไปทีละแถว/คอลัมน์ ตราบที่ครึ่งหนึ่งยังดูเป็นช่อง."""

    def looks_like_cells(cells) -> float:
        cells = list(cells)
        if any(x < 0 or y < 0 or x + CELL >= width or y + CELL >= height for x, y in cells):
            return 0.0
        return sum(edges(x, y) >= 2 or _background(pixels, width, x, y) is not None
                   for x, y in cells) / len(cells)

    x0, y0, cols, rows = grid.x, grid.y, grid.cols, grid.rows
    while True:
        ys = [y0 + j * CELL for j in range(rows)]
        xs = [x0 + i * CELL for i in range(cols)]
        sides = [(0.0, "")]
        if rows < _MAX_ROWS:
            sides += [
                (looks_like_cells((x, y0 - CELL) for x in xs), "up"),
                (looks_like_cells((x, y0 + rows * CELL) for x in xs), "down"),
            ]
        if cols < max_cols:
            sides += [
                (looks_like_cells((x0 - CELL, y) for y in ys), "left"),
                (looks_like_cells((x0 + cols * CELL, y) for y in ys), "right"),
            ]
        best, side = max(sides)
        if best < 0.5:
            return Grid(x0, y0, cols, rows)
        if side == "up":
            y0, rows = y0 - CELL, rows + 1
        elif side == "down":
            rows += 1
        elif side == "left":
            x0, cols = x0 - CELL, cols + 1
        else:
            cols += 1


def find_grids(pixels: bytes, width: int, height: int, max_cols: int = NORMAL.cols) -> list[Grid]:
    """หาตารางช่องของทั้งหมดในภาพ (ใหญ่สุดก่อน, ไม่ทับกัน)."""
    green = pixels[1::4]
    vert = _line_bits([green[y * width:(y + 1) * width] for y in range(0, height, _SAMPLE)], width)
    horz = _line_bits([green[x::width] for x in range(0, width, _SAMPLE)], height)
    need = _SEG * 0.6

    def edge(bits: int, start: int) -> bool:
        return ((bits >> (8 * (start // _SAMPLE))) & _SEG_MASK).bit_count() >= need

    def edges(x: int, y: int) -> int:
        """จำนวนด้านของช่องที่เห็นเส้นตาราง (0-4)."""
        return (edge(vert[x], y) + edge(vert[x + CELL], y)
                + edge(horz[y], x) + edge(horz[y + CELL], x))

    found: list[tuple[int, Grid]] = []
    for px in _phases(vert):
        for py in _phases(horz):
            cells = {(i, j)
                     for i, x in enumerate(range(px, width - CELL, CELL))
                     for j, y in enumerate(range(py, height - CELL, CELL))
                     # ต้องเห็นเส้นครบสี่ด้าน และกลางช่องต้องไม่มีเส้น — ไม่งั้นคือลายรก ๆ
                     # ที่มีเส้นเต็มไปหมด ไม่ใช่ตาราง
                     if edge(vert[x], y) and edge(horz[y], x)
                     and edge(vert[x + CELL], y) and edge(horz[y + CELL], x)
                     and not edge(vert[x + CELL // 2], y) and not edge(horz[y + CELL // 2], x)}
            while cells:
                part = _take_connected(cells)
                grid = _trim(part, px, py)
                if grid is not None:
                    found.append((len(part), _grow(grid, pixels, width, height, edges, max_cols)))

    found.sort(key=lambda f: f[0], reverse=True)
    grids: list[Grid] = []
    for _, g in found:
        if not any(g.x < o.x + o.cols * CELL and o.x < g.x + g.cols * CELL
                   and g.y < o.y + o.rows * CELL and o.y < g.y + g.rows * CELL for o in grids):
            grids.append(g)
    return [_refine(g, green, width, height) for g in grids]


_SLOT_EDGES = 2.2       # ขอบในของช่องเดี่ยวต้องเห็นพื้นน้ำเงินรวมกี่ด้าน (เต็ม 4)
_NAVY_BLUE = bytes(22 <= v <= 75 for v in range(256))
_NAVY_REST = bytes(v <= 30 for v in range(256))
_NAVY_RUN = re.compile(rb"\x01{20,36}")


def find_slots(pixels: bytes, width: int, height: int, grids) -> Slots | None:
    """หาช่องเดี่ยวที่มีของ (พื้นน้ำเงิน ขอบครบ) นอกตารางที่เจอแล้ว. ช่องว่างไม่มีพื้นน้ำเงิน จึงไม่ถูกนับ
    ถึงเกมจะวาดรูปจาง ๆ ของสิ่งที่ควรอยู่ช่องนั้นไว้ก็ตาม."""
    count = width * height
    blue, green, red = (int.from_bytes(pixels[c::4].translate(table), "little")
                        for c, table in enumerate((_NAVY_BLUE, _NAVY_REST, _NAVY_REST)))
    navy = (blue & green & red).to_bytes(count, "little")
    inner = CELL - 2
    corners: list[tuple[int, int]] = []

    def edges(x: int, y: int) -> float:
        """ขอบในทั้งสี่ด้านเป็นสีน้ำเงินแค่ไหน (0-4)."""
        start = y * width + x
        last = start + (inner - 1) * width
        return (navy.count(1, start, start + inner) + navy.count(1, last, last + inner)
                + navy[start:last + inner:width].count(1)
                + navy[start + inner - 1:last + inner:width].count(1)) / inner

    # เส้นที่เจออาจเป็นขอบบนหรือล่าง และโดนรูปบังจนขาดซ้ายหรือขวาได้ -> ลองทุกแบบ เอาแบบที่ขอบครบสุด
    found = set()
    for run in _NAVY_RUN.finditer(navy):
        y, x = divmod(run.start(), width)
        for left in {x, x + run.end() - run.start() - inner}:
            for top in (y - 1, y, y - inner, y - inner + 1, y - inner + 2):
                if left > 0 and top > 0 and left + CELL < width and top + CELL < height:
                    score = edges(left, top)
                    if score >= _SLOT_EDGES:
                        found.add((score, left - 1, top - 1))
    for _, x, y in sorted(found, reverse=True):
        if (not any(abs(x - a) < CELL and abs(y - b) < CELL for a, b in corners)
                and not any(g.x - CELL < x < g.x + g.cols * g.pitch_x
                            and g.y - CELL < y < g.y + g.rows * g.pitch_y for g in grids)):
            corners.append((x, y))
    # ช่องจริงเรียงแถวหรือคอลัมน์เดียวกับช่องอื่นเสมอ ส่วนฉากในเกมที่บังเอิญเป็นสีน้ำเงินจะอยู่โดด ๆ
    lined = tuple(c for c in corners
                  if any(o is not c and (abs(o[0] - c[0]) <= 2 or abs(o[1] - c[1]) <= 2) for o in corners))
    return Slots(lined) if lined else None


def _refine(grid: Grid, green: bytes, width: int, height: int) -> Grid:
    """วัดตำแหน่งเส้นแต่ละเส้นละเอียดระดับเศษพิกเซล แล้วลากเส้นตรงผ่าน -> จุดเริ่ม + ระยะช่องจริง.
    การเทียบรูปไวต่อการเหลื่อม 2-3 พิกเซลมาก ขั้นตอนนี้จึงสำคัญต่อจำนวนของที่จำได้."""

    def fit(start: float, count: int, length: int, sample) -> tuple[float, float]:
        lines = []  # (ลำดับเส้น, ความแรงของเส้นที่แต่ละตำแหน่งรอบ ๆ จุดที่คาด)
        for k in range(count + 1):
            at = round(start) + k * CELL
            if at - 6 < 0 or at + 6 >= length:
                continue
            lanes = [sample(at + d) for d in range(-6, 7)]
            lines.append((k, [sum(max(0, min(40, a + a - b - c))
                                  for b, a, c in zip(lanes[d - 2], lanes[d], lanes[d + 2]))
                              for d in range(2, 11)]))
        if len(lines) < 3:
            return start, CELL
        # ทุกเส้นต้องเหลื่อมไปทางเดียวกัน -> หาระยะเหลื่อมร่วมก่อน กันไปจับกรอบหน้าต่างแทนเส้นตาราง
        shared = [sum(p[d] for _, p in lines) for d in range(9)]
        common = max(range(9), key=shared.__getitem__)
        points = []
        for k, power in lines:
            span = range(max(0, common - 2), min(9, common + 3))
            peak = max(span, key=power.__getitem__)
            near = range(max(0, peak - 1), min(9, peak + 2))
            total = sum(power[d] for d in near)
            if total:
                points.append((k, round(start) + k * CELL - 4 + sum(d * power[d] for d in near) / total, total))
        weight = sum(w for *_, w in points)
        if len(points) < 3:
            return start, CELL
        mk = sum(k * w for k, _, w in points) / weight
        mp = sum(p * w for _, p, w in points) / weight
        var = sum(w * (k - mk) ** 2 for k, _, w in points)
        pitch = sum(w * (k - mk) * (p - mp) for k, p, w in points) / var
        if abs(pitch - CELL) > 0.7:
            return start, CELL  # เส้นที่จับได้ไม่น่าเชื่อ
        return mp - mk * pitch, pitch

    top, bottom = int(grid.y), min(height, int(grid.y) + grid.rows * CELL)
    left, right = int(grid.x), min(width, int(grid.x) + grid.cols * CELL)
    x, px = fit(grid.x, grid.cols, width, lambda at: green[top * width + at:bottom * width:width * _SAMPLE])
    y, py = fit(grid.y, grid.rows, height, lambda at: green[at * width + left:at * width + right:_SAMPLE])
    return Grid(x, y, grid.cols, grid.rows, px, py)


# ---- เทียบรูป --------------------------------------------------------------


def _background(pixels: bytes, width: int, x: int, y: int) -> tuple[int, int, int] | None:
    """สีพื้นหลังของช่อง ถ้าช่องนั้นมีของ (พื้นน้ำเงิน/เขียว/แดง); None = ช่องว่าง.
    วัดจากขอบในของช่อง ซึ่งไอคอนมักไม่บัง. สีพื้นหลังจริงมีช่องสีเด่นช่องเดียว —
    กรอบทองของชิ้นที่จองไว้ใน Ritual (แดง+เขียว) จึงไม่ถูกนับเป็นพื้นหลัง."""
    ring = []
    for inset in (3, 5):
        for k in range(inset, CELL - 2, 3):
            for px, py in ((k, inset), (k, CELL - 1 - inset), (inset, k), (CELL - 1 - inset, k)):
                i = ((y + py) * width + x + px) * 4
                ring.append((pixels[i], pixels[i + 1], pixels[i + 2]))

    def is_tint(c) -> bool:
        low, mid, top = sorted(c)
        return top - mid >= 14 and mid - low <= 12 and top < 110

    tinted = [c for c in ring if is_tint(c)]
    if len(tinted) < len(ring) * 0.15:  # ไอคอนใหญ่บังพื้นหลังได้เกือบหมด
        return None
    mid = len(tinted) // 2
    return tuple(sorted(c[k] for c in tinted)[mid] for k in range(3))  # type: ignore[return-value]


def _strength(patch: bytes, template: _Template) -> float:
    """ความเข้มของรูปบนจอเทียบกับไอคอนจริง (1 = เท่ากัน, ใกล้ 0 = จางจนแทบไม่เห็น)."""
    seen = template.art.pick(patch)
    return (sumprod(seen, template.values) - sum(seen) * template.total / len(seen)) / template.var * 255


def _closer(patch: bytes, a: _Template, b: _Template) -> bool:
    """ภาพเหมือนแม่แบบ a มากกว่า b "ชัดเจน" ไหม — ดูเฉพาะจุดที่สองรูปนี้ต่างกัน.
    rune/essence หลายตัวต่างกันแค่ลายเล็ก ๆ ตรงกลาง คะแนนรวมทั้งรูปจึงแทบเท่ากัน."""
    ua, ub = ({p: v / sqrt(t.var) for p, v in zip(t.art.where, t.values)} for t in (a, b))
    both = [i for i in ua if i in ub]
    if len(both) < 60:
        return False
    x = [patch[i] for i in both]
    n = len(both)

    def fitted(unit):
        # แม่แบบที่ปรับความสว่าง/contrast ให้เข้ากับภาพแล้ว
        t = [unit[i] for i in both]
        mt, mx = sum(t) / n, sum(x) / n
        var = sumprod(t, t) - n * mt * mt
        gain = (sumprod(t, x) - n * mt * mx) / var if var > 1e-9 else 0.0
        return [mx + gain * (u - mt) for u in t]

    shift = (a.total / len(a.values)) / sqrt(a.var) - (b.total / len(b.values)) / sqrt(b.var)
    diff = [abs(ua[i] - ub[i] - shift) for i in both]
    cut = sorted(diff)[-max(30, n // 12)]
    fa, fb = fitted(ua), fitted(ub)
    noise = sum((v - a) ** 2 for v, a in zip(x, fa)) / n
    pick = [k for k, d in enumerate(diff) if d >= cut]
    # จุดที่ต่างกันต้องเด่นกว่าความคลาดเคลื่อนของภาพ ไม่งั้น (เช่นตัวเลขทับลายที่ต่างพอดี) คือเดา
    return (sum((fa[k] - fb[k]) ** 2 for k in pick) >= _VISIBLE * noise * len(pick)
            and sum((x[k] - fa[k]) ** 2 for k in pick) < 0.6 * sum((x[k] - fb[k]) ** 2 for k in pick))


def _digits(pixels: bytes, width: int, x: int, y: int) -> _Marks:
    """ส่วนของช่องที่มีตัวเลขทับ (ขาวล้วน ตัดขอบดำ). ไม่มีตัวเลข = ()."""
    white = [(px, py) for py in range(3, 26) for px in range(CELL)
             if min(pixels[(i := ((y + py) * width + x + px) * 4):i + 3]) >= 205]
    count = [sum(px == k for px, _ in white) for k in range(CELL)]
    # คอลัมน์ขาวสูง ๆ = เส้นของตัวเลข; คอลัมน์ขาวเตี้ย ๆ นับเฉพาะที่ติดกัน (ที่เหลือคือแสงในรูปไอเทม)
    columns = [k for k in range(CELL) if count[k] >= 2 and max(count[max(0, k - 3):k + 4]) >= 5]
    if not columns:
        return ()
    rows = [py for px, py in white if px in columns]
    # เผื่อขอบดำรอบตัวเลข แล้วปัดเป็นเลขคู่ให้ลงพิกเซลของชั้นละเอียด
    return ((max(0, columns[0] - 4) & ~1, max(0, min(rows) - 2) & ~1,
             min(CELL, columns[-1] + 6) & ~1, min(CELL, max(rows) + 5) & ~1),)


def _match_at(view: _View, x: int, y: int, sheet: _Sheet, bg, choices: tuple[_Marks, ...],
              kind: CellKind, exact: bool = False) -> tuple[float, tuple[str, ...], tuple[int, int]] | None:
    """(คะแนน, ไอคอนที่น่าจะใช่, ระยะเลื่อน) ในตำแหน่งนี้; ได้หลายตัว = แยกไม่ออก. None = ไม่มีตัวไหนใช่.
    ลองเลื่อน ±2 พิกเซล เพราะขอบตารางหลังย่อภาพไม่ลงพิกเซลพอดี (exact = รู้ตำแหน่งแล้ว เลื่อนแค่ ±1)."""
    w, h = sheet.icons[0].w * CELL, sheet.icons[0].h * CELL

    def patches(step: int, offsets) -> dict[tuple[int, int], bytes]:
        """{ระยะเลื่อน: ภาพย่อ} เฉพาะระยะที่ไม่เลยขอบภาพ."""
        return {(dx, dy): patch for dx, dy in offsets
                if (patch := view.patch(step, x + dx, y + dy, w, h)) is not None}

    tries = kind.tries if not exact else min(kind.tries, 12)  # รู้ตำแหน่งแล้ว ชั้นคัดแม่นขึ้น
    # ชั้นคัด: ลองตรงกลางก่อนทั้งชุด แล้วเลื่อนเฉพาะตัวที่พอมีแวว
    near = patches(CELL // sheet.cell, ((0, 0),) if exact else ((0, 0), (-2, 0), (2, 0), (0, -2), (0, 2)))
    if not near:
        return None
    offsets = list(near)
    strip = _Strip(list(near.values())) if len(offsets) > 1 else None
    centre = next(iter(near.values()))
    best: dict[str, tuple] = {}  # key -> (คะแนน, ระยะเลื่อน, ไอคอน)
    for marks in choices:
        rough = sheet.scores(centre, marks)
        for i in sorted((i for i, s in enumerate(rough) if s >= _COARSE_START),
                        key=rough.__getitem__, reverse=True)[:tries * 3]:
            icon, s, at = sheet.icons[i], rough[i], offsets[0]
            if len(offsets) > 1 and (template := icon.art(sheet.cell, marks).on_navy()) is not None:
                scores = strip.scores(template)
                s = max(scores)
                at = offsets[scores.index(s)]
            if icon.key not in best or s > best[icon.key][0]:
                best[icon.key] = s, at, icon

    # ตัวเลขบังไปมาก = เหลือหลักฐานน้อย รูปที่ไม่ใช่ก็ได้คะแนนสูงได้ ต้องถึง sure เท่านั้น
    crowded = not kind.marks and _hidden(choices[0]) > CELL * CELL * 0.3
    tried = sorted((b for b in best.values() if b[0] >= _COARSE_MIN), key=lambda b: b[0], reverse=True)[:tries]
    # ของผอม ๆ วัดในชั้นคัดไม่ได้ (เช่นขวดเลือด, lesser essence ที่มีเลขสองหลัก) -> ลองทุกตัวเลย
    tried += [(0.0, at, icon) for icon in sheet.thin(choices[-1]) for at in offsets]
    strips: dict[tuple[int, int], tuple[_Strip, list[tuple[int, int]]]] = {}
    # ส่วนที่เว้น -> {key: (คะแนน, key, แม่แบบ, ตำแหน่งที่เข้ากันที่สุด)}
    drawn: dict[_Marks, dict] = {marks: {} for marks in choices}
    for _, (cx, cy), icon in tried:
        if (cx, cy) not in strips:
            around = patches(CELL // FINE, [(cx + a, cy + b) for a in (-1, 0, 1) for b in (-1, 0, 1)])
            strips[cx, cy] = _Strip(list(around.values())), list(around)
        strip, offsets = strips[cx, cy]
        for marks in choices:
            template = icon.art(FINE, marks).on(bg)
            if template is not None:
                scores = strip.scores(template)
                s = max(scores)
                if icon.key not in drawn[marks] or s > drawn[marks][icon.key][0]:
                    drawn[marks][icon.key] = s, icon.key, template, offsets[scores.index(s)]
    # ทุกตัวต้องเทียบโดยเว้นส่วนเดียวกัน ไม่งั้นตัวที่ถูกบังมากกว่าได้เปรียบ:
    # ใช้แบบที่บังน้อยสุดซึ่งยังเข้ากันดีพอ ๆ กับแบบที่ดีที่สุด
    peak = {marks: max((o[0] for o in found.values()), default=0.0) for marks, found in drawn.items()}
    fair = min((marks for marks in choices if peak[marks] >= max(peak.values()) - _SAME_FIT), key=_hidden)
    out = sorted(drawn[fair].values(), key=lambda o: o[0], reverse=True)
    if not out:
        return None
    top, key, template, at = out[0]
    second = out[1][0] if len(out) > 1 else 0.0
    if top < kind.sure and (top < kind.clear or top - second < kind.gap or crowded):
        return None
    # รูปเล็กมาก (เช่น splinter เหลือให้เทียบไม่ถึง 10% ของช่อง) บังเอิญเข้ากับอะไรก็ได้
    if top < _SCANT_SCORE and len(template.values) < FINE * FINE * 3 * _SCANT:
        return None
    patch = patches(CELL // FINE, [at])[at]
    if kind.faded and _strength(patch, template) < kind.faded:
        return None
    rivals = [o for o in out[1:] if o[0] >= top - TIE_MARGIN]
    if not rivals:
        return top, (key,), at
    return top, (key, *(o[1] for o in rivals if not _closer(patch, template, o[2]))), at


def _tier(pixels: bytes, width: int, x: int, y: int) -> int:
    """นับขีดตั้งสีขาวมุมขวาล่างของช่อง: II = 2, III = 3 (เกมไม่เขียน I ให้ขั้นแรก)."""
    lines, lit = 0, False
    for px in range(18, CELL):
        column = [min(pixels[(i := ((y + py) * width + x + px) * 4):i + 3]) >= 105 for py in range(14, 30)]
        # ขีดขาวต่อกันยาว ต่างจากแสงในรูปที่ติดเป็นจุด ๆ
        now = any(all(column[k:k + 6]) for k in range(len(column) - 5))
        lines += now and not lit
        lit = now
    return lines if lines in (2, 3) else 1


def _choices(pixels: bytes, width: int, x: int, y: int, kind: CellKind) -> tuple[_Marks, ...]:
    """ส่วนที่ตัวเลขอาจทับ ของช่องนี้ (ลองทุกแบบ)."""
    if kind.marks:
        # ไม่ลองแบบที่กว้างกว่าตัวเลขที่เห็น เพราะบังส่วนที่ใช้แยกรูปคล้ายกัน (เช่นฝาขวดของ bloodvial)
        right = max((px for px in range(CELL) if sum(
            min(pixels[(i := ((y + py) * width + x + px) * 4):i + 3]) >= 170 for py in range(1, 12)) >= 3), default=0)
        fits = [marks for marks in kind.marks if marks[0][2] <= right]
        return kind.marks[:len(fits) + 1]
    # แสงขาวในรูปอาจปนกับตัวเลข หรือเลขอาจจางไปจนไม่เห็น -> ลองแบบเลขหลักเดียวด้วยเสมอ
    digits = _digits(pixels, width, x, y)
    return (_ONE_DIGIT,) if digits == _ONE_DIGIT else (digits, _ONE_DIGIT)


def _settle(view: _View, pixels: bytes, width: int, grid: Grid, cells: list, library: IconLibrary,
            kind: CellKind) -> Grid | None:
    """เลื่อนตารางให้ตรงกับรูปไอเทม. เกมวางรูปเหลื่อมจากเส้นเท่ากันทุกช่อง จึงวัดจากไม่กี่ช่องที่จำได้ชัด
    แล้วใช้กับทุกช่อง — รูปที่ไม่ใช่มักเข้ากันได้เฉพาะตอนเลื่อนไปที่อื่น. None = วัดไม่ได้."""
    if (1, 1) not in library.by_shape:
        return None
    found = []
    # หยิบแบบกระโดด ให้ได้ช่องที่กระจายทั่วตาราง
    for start in range(5):
        for (i, j), bg in cells[start::5]:
            x, y = grid.cell(i, j)
            match = _match_at(view, x, y, library.sheet((1, 1), kind.look), bg,
                              _choices(pixels, width, x, y, kind), kind)
            if match is not None and match[0] >= _CERTAIN:
                found.append((i, j, *match[2]))
                if len(found) == _SETTLE_ON:
                    return grid.settled(found)
    return grid.settled(found) if len(found) >= 3 else None


def match_grid(pixels: bytes, width: int, height: int, grid: Grid | Slots, library: IconLibrary,
               kind: CellKind = NORMAL) -> list[IconHit]:
    """จำของทุกชิ้นในตาราง. ช่องที่ไม่มั่นใจจะไม่อยู่ในผล (ไม่เดา)."""
    todo: dict[tuple[int, int], tuple[int, int, int]] = {}
    for j in range(grid.rows):
        for i in range(grid.cols):
            x, y = grid.cell(i, j)
            if x < 0 or y < 0 or x + CELL > width or y + CELL > height:
                continue
            bg = _background(pixels, width, x, y)
            if bg is not None:
                todo[i, j] = bg

    if not todo:
        return []

    # เผื่อขอบบนล่าง: ชั้นละเอียดเลื่อนได้ 3 พิกเซล + ระยะช่องที่วัดได้ไม่เป๊ะ CELL
    margin = 8
    bottom = max(grid.cell(i, grid.rows - 1)[1] for i in range(grid.cols)) + CELL
    view = _View(pixels, width, max(0, round(grid.y) - margin), min(height, bottom + margin))
    settled = _settle(view, pixels, width, grid, list(todo.items()), library, kind) if isinstance(grid, Grid) else None
    exact = settled is not None
    grid = settled or grid
    hits: list[IconHit] = []
    taken: set[tuple[int, int]] = set()

    # ช่องเดียวก่อน เพราะเจอบ่อยสุด; ช่องที่ไม่ติดกันไม่มีทางมีของชิ้นใหญ่
    shapes = [shape for shape in sorted(library.by_shape) if shape == (1, 1) or isinstance(grid, Grid)]

    def best_at(i: int, j: int) -> tuple[float, tuple[int, int], tuple[str, ...]] | None:
        """(คะแนน, ขนาดช่อง, keys) ของชิ้นที่เข้ากันที่สุด โดยมีช่อง (i, j) เป็นมุมซ้ายบน."""
        x, y = grid.cell(i, j)
        single = _choices(pixels, width, x, y, kind)
        best = None
        for shape in shapes:
            if i + shape[0] > grid.cols or j + shape[1] > grid.rows:
                continue
            covered = [(i + a, j + b) for a in range(shape[0]) for b in range(shape[1])]
            # ของชิ้นใหญ่อาจบังพื้นหลังจนบางช่องดูว่าง — ขอแค่ครึ่งหนึ่งที่เห็นพื้นหลัง
            tinted = [todo[c] for c in covered if c in todo]
            if len(tinted) * 2 < len(covered) or any(c in taken for c in covered):
                continue
            # ของช่องเดียวเท่านั้นที่ซ้อนได้ (มีตัวเลข)
            sheet, marks = ((library.sheet(shape, kind.look), single) if shape == (1, 1)
                            else (library.sheet(shape, COARSE), ((),)))
            match = _match_at(view, x, y, sheet, tinted[0], marks, kind, exact)
            if match is not None and (best is None or match[0] > best[0]):
                best = (match[0], shape, match[1])
                if best[0] >= _CERTAIN:
                    break
        return best

    def take(i: int, j: int, found) -> None:
        score, (sw, sh), keys = found
        for a in range(sw):
            for b in range(sh):
                todo.pop((i + a, j + b), None)
                taken.add((i + a, j + b))
        keys = tuple(k for key in keys for k in library.same[key])
        at = grid.cell(i, j)
        tier = _tier(pixels, width, *at) if kind.size == 1 and (sw, sh) == (1, 1) else 0
        hits.append(IconHit(*at, sw * CELL, sh * CELL, keys, score, tier))

    for i, j in list(todo):
        if (i, j) in todo and (found := best_at(i, j)) is not None:  # ไม่อยู่ = ชิ้นก่อนครอบไปแล้ว
            take(i, j, found)

    # ของชิ้นใหญ่ที่รูปบังพื้นหลังช่องซ้ายบนมิด: ช่องนั้นดูว่าง จึงยังไม่เคยเป็นจุดเริ่ม.
    # ทำหลังรอบแรก จะได้ไม่แย่งช่องจากของที่จำได้แล้ว
    if todo:
        hidden = [(found, i, j) for j in range(grid.rows) for i in range(grid.cols)
                  if (i, j) not in todo and (i, j) not in taken
                  and (found := best_at(i, j)) is not None and found[0] >= HIDDEN_MIN_SCORE]
        for found, i, j in sorted(hidden, key=lambda h: h[0][0], reverse=True):
            _, (sw, sh), _ = found
            if not any((i + a, j + b) in taken for a in range(sw) for b in range(sh)):
                take(i, j, found)
    return hits
