"""Overlay โปร่งใส คลิกทะลุ วางทับเกม — tkinter (มากับ Python) + win32 ผ่าน ctypes.

วาดราคาแบบ: [ไอคอน currency] [ตัวเลข] บนแถบพื้นหลังทึบบาง ๆ (อ่านง่ายบนพื้นเกม).
ไอคอนโหลดจากโฟลเดอร์ img/ (divine.png / exalt.png / chaos.png).

ความปลอดภัย: overlay นี้ "วาดทับ" หน้าจอเฉย ๆ ไม่ได้ยุ่งกับหน้าต่างเกมหรือ
หน่วยความจำเกมเลย. ตั้ง WS_EX_TRANSPARENT ให้คลิกทะลุทุกจุด และ WS_EX_NOACTIVATE
ให้ไม่แย่งโฟกัสจากเกม.
"""

from __future__ import annotations

import ctypes
import math
import os
import sys
import tkinter as tk
from ctypes import wintypes
from dataclasses import dataclass

_GWL_EXSTYLE = -20
_WS_EX_LAYERED = 0x00080000
_WS_EX_TRANSPARENT = 0x00000020  # คลิกทะลุ (เมาส์ทุกอย่างผ่านไปหาเกม)
_WS_EX_TOOLWINDOW = 0x00000080  # ไม่โผล่ใน Alt-Tab / taskbar
_WS_EX_NOACTIVATE = 0x08000000  # ไม่แย่งโฟกัส

_TRANSPARENT_KEY = "#010101"     # สีคีย์ที่จะถูกทำให้โปร่งใส (พื้นที่ว่าง = คลิกทะลุ)
_TRANSPARENT_KEY_REF = 0x010101  # COLORREF ของสีคีย์ (0x00BBGGRR)

# ความโปร่งแสงของ"ทุกอย่างที่วาด" (พื้นหลัง+ไอคอน+ตัวเลข) 0-255; 255=ทึบสุด.
# ใช้ per-window alpha จริงของ Windows (SetLayeredWindowAttributes แบบ COLORKEY+ALPHA)
# จึงโปร่งแสงเนียน เห็นเกมทะลุได้จริง ไม่ใช่ลายจุดแบบ stipple. ปรับได้ที่นี่.
_WINDOW_ALPHA = 190

# ป้ายราคาทรงแคปซูล (ความโปร่งแสงมาจาก _WINDOW_ALPHA ของทั้งหน้าต่าง).
# ป้ายเด่น (strong) กลับสีเป็นพื้นขาวตัวดำ ให้เห็นก่อนป้ายอื่นทั้งจอ
PRICE = "#fdfcfc"
PRICE_UNSURE = "#ffb3a4"
MUTED = "#b3aba3"
_PILL = "#14090d"
_PILL_STRONG = "#fdfcfc"
_INK = _PILL
_CORAL = "#e8664f"
_BG_PAD_X = 9
_BG_PAD_Y = 3

# Leelawadee UI มีตัวไทยในตัว — ถ้าใช้ Segoe UI ตัวไทยจะถูกแทนด้วยฟอนต์อื่นที่บี้จนอ่านไม่ออก
_FONT = ("Leelawadee UI", 12, "bold")
_LABEL_FONT = ("Leelawadee UI", 11)
_COMPACT_FONT = ("Segoe UI", 9, "bold")
_TINY_FONT = ("Segoe UI", 7, "bold")
_COMPACT_ICON = 13  # px ความสูงไอคอนในป้ายเล็ก
_ICON_TARGET = 22  # px ความสูงไอคอนที่ต้องการ (รูปต้นฉบับ 64px -> subsample)

# ---- panel ข่าวลือ Expedition (ตาราง Rumour | Map | Mods | Rating) ----
_PANEL_FONT = ("Leelawadee UI", 11)
_PANEL_HEAD_FONT = ("Leelawadee UI", 10)
_STATUS_FONT = ("Leelawadee UI", 10)
_PANEL_ROW_H = 24
_PANEL_PAD = 16
# ตำแหน่ง x ของแต่ละคอลัมน์ (อิงมุมซ้ายบนของ panel) + ความกว้างรวม
_PANEL_COLS = ((0, "Rumour"), (175, "Map"), (330, "Mods"), (510, "Rating"))
_PANEL_W = 572
# สีตามเทียร์ — ยิ่งดียิ่งสว่าง/เขียว, แย่ -> ส้ม/แดง, ไม่รู้จัก -> เทา
_RATING_COLORS = {
    "S+": "#ffd24a", "S": "#ffd24a",
    "A+": "#7BE06B", "A": "#7BE06B",
    "B+": "#5aa9ff", "B": "#5aa9ff",
    "C": "#e6c84a", "D": "#e69a4a", "F": "#e0564a",
}


def _rating_color(rating: str) -> str:
    return _RATING_COLORS.get(rating.strip(), MUTED)

_LWA_COLORKEY = 0x1
_LWA_ALPHA = 0x2

# ชื่อไอคอน -> ไฟล์ใน img/. divine/exalted/chaos = หน่วยเงินปกติ,
# mageblood/mirror = ของพิเศษ (ดู specials.py). เพิ่มไอคอนใหม่เติมที่นี่.
_ICON_FILES = {
    "divine": "divine.png",
    "exalted": "exalt.png",
    "chaos": "chaos.png",
    "mageblood": "Mageblood.png",
    "mirror": "Mirror.png",
}

_user32 = ctypes.windll.user32
_user32.GetWindowLongW.restype = wintypes.LONG
_user32.GetWindowLongW.argtypes = [wintypes.HWND, ctypes.c_int]
_user32.SetWindowLongW.restype = wintypes.LONG
_user32.SetWindowLongW.argtypes = [wintypes.HWND, ctypes.c_int, wintypes.LONG]
_user32.GetParent.restype = wintypes.HWND
_user32.GetParent.argtypes = [wintypes.HWND]
_user32.SetLayeredWindowAttributes.argtypes = [
    wintypes.HWND, wintypes.COLORREF, ctypes.c_ubyte, wintypes.DWORD
]


def _img_dir() -> str:
    """โฟลเดอร์รูป — รองรับทั้งรันจากซอร์สและ freeze เป็น .exe (PyInstaller)."""
    if getattr(sys, "frozen", False):
        base = sys._MEIPASS  # type: ignore[attr-defined]
    else:
        base = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))  # project root
    return os.path.join(base, "img")


@dataclass(frozen=True, slots=True)
class OverlayItem:
    """ป้ายราคาหนึ่งอัน. text = ตัวเลข (เช่น "25.3" หรือ "2x 2.8" หรือ "?").
    unit = หน่วยเงิน (divine/exalted/chaos) ไว้เลือกไอคอน; None = ไม่มีไอคอน."""

    x: float
    y: float
    text: str
    unit: str | None = None
    color: str = PRICE
    strong: bool = False      # ของแพง: พื้นขาวตัวดำ (color ไม่มีผล)
    label: str | None = None  # ข้อความนำหน้าไอคอน (ป้ายโหมด Ctrl+C เช่น "Mageblood")
    compact: bool = False     # ตัวเล็ก ให้พอดีช่องในตาราง (โหมดจำรูป)
    tiny: bool = False        # ช่องของ stash แบบ 24x24: เล็กกว่านั้นอีก มีแต่ตัวเลข


class Overlay:
    def __init__(self, alpha: int = _WINDOW_ALPHA) -> None:
        self._alpha = max(20, min(255, int(alpha)))
        self.root = tk.Tk()
        self.root.overrideredirect(True)
        self.root.attributes("-topmost", True)
        self.root.attributes("-transparentcolor", _TRANSPARENT_KEY)
        self.root.configure(bg=_TRANSPARENT_KEY)

        self.canvas = tk.Canvas(self.root, bg=_TRANSPARENT_KEY, highlightthickness=0, bd=0)
        self.canvas.pack(fill="both", expand=True)
        self._rect: tuple[int, int, int, int] | None = None
        self.move_to((0, 0, self.root.winfo_screenwidth(), self.root.winfo_screenheight()))
        self.root.update_idletasks()
        self._apply_click_through()
        self._icons = self._load_icons(_ICON_TARGET)
        self._small_icons = self._load_icons(_COMPACT_ICON)

    @property
    def width(self) -> int:
        return self._rect[2]

    @property
    def height(self) -> int:
        return self._rect[3]

    def move_to(self, rect: tuple[int, int, int, int]) -> None:
        """คลุมจอที่ rect (left, top, width, height) ในพิกัดจอรวม. พิกัดที่วาดหลังจากนี้
        อิงมุมซ้ายบนของจอนั้น. จอด้านซ้าย/บนของจอหลักมี left/top ติดลบได้."""
        if rect == self._rect:
            return
        self._rect = rect
        left, top, width, height = rect
        self.root.geometry(f"{width}x{height}+{left}+{top}")
        self.canvas.configure(width=width, height=height)

    def _load_icons(self, target: int) -> dict[str, tk.PhotoImage]:
        """โหลดไอคอน currency แล้วย่อให้สูง ~target. ถ้าหาไฟล์ไม่เจอก็คืน dict ว่าง
        (render จะ fallback ไปโชว์ชื่อหน่วยเป็นตัวอักษรแทน)."""
        icons: dict[str, tk.PhotoImage] = {}
        for unit, filename in _ICON_FILES.items():
            path = os.path.join(_img_dir(), filename)
            if not os.path.exists(path):
                continue
            try:
                img = tk.PhotoImage(file=path, master=self.root)
                factor = max(1, round(img.height() / target))
                icons[unit] = img.subsample(factor, factor) if factor > 1 else img
            except tk.TclError as exc:
                print(f"[overlay] โหลดไอคอน {filename} ไม่ได้: {exc}")
        return icons

    def _hwnd(self) -> int:
        wid = self.root.winfo_id()
        parent = _user32.GetParent(wid)
        return parent or wid

    def _apply_click_through(self) -> None:
        hwnd = self._hwnd()
        style = _user32.GetWindowLongW(hwnd, _GWL_EXSTYLE)
        style |= _WS_EX_LAYERED | _WS_EX_TRANSPARENT | _WS_EX_TOOLWINDOW | _WS_EX_NOACTIVATE
        _user32.SetWindowLongW(hwnd, _GWL_EXSTYLE, style)
        # COLORKEY = พื้นที่ว่างโปร่งใส 100% (คลิกทะลุ), ALPHA = ของที่วาดโปร่งแสงเนียน
        _user32.SetLayeredWindowAttributes(
            hwnd, _TRANSPARENT_KEY_REF, self._alpha, _LWA_COLORKEY | _LWA_ALPHA
        )

    def set_alpha(self, alpha: int) -> None:
        """ปรับความโปร่งแสงของ overlay ตอนรันไทม์ (0-255)."""
        self._alpha = max(20, min(255, int(alpha)))
        _user32.SetLayeredWindowAttributes(
            self._hwnd(), _TRANSPARENT_KEY_REF, self._alpha, _LWA_COLORKEY | _LWA_ALPHA
        )

    def render(self, items: list[OverlayItem]) -> None:
        """ลบของเก่าแล้ววาดใหม่ทั้งหมด. เรียกจาก Tk thread เท่านั้น."""
        self.canvas.delete("all")
        for i, it in enumerate(items):
            self._draw_item(i, it)

    def _draw_item(self, index: int, it: OverlayItem) -> None:
        tag = f"it{index}"
        icons = self._small_icons if it.compact else self._icons
        icon = icons.get(it.unit) if it.unit else None
        font = _TINY_FONT if it.tiny else _COMPACT_FONT if it.compact else _FONT
        pad_x, pad_y = (2, -1) if it.tiny else (4, 0) if it.compact else (_BG_PAD_X, _BG_PAD_Y)
        x = it.x
        if it.label:
            label_id = self.canvas.create_text(x, it.y, text=it.label, anchor="w",
                                               fill=_INK if it.strong else PRICE, font=_LABEL_FONT, tags=tag)
            x = self.canvas.bbox(label_id)[2] + 8
        text_x = x
        if icon is not None:
            self.canvas.create_image(x, it.y, image=icon, anchor="w", tags=tag)
            text_x = x + icon.width() + (1 if it.compact else 5)
            label = it.text
        else:
            # ไม่มีไอคอน -> เติมชื่อหน่วยเป็นตัวอักษร (ยกเว้น "?" ที่ unit เป็น None)
            label = f"{it.text} {it.unit}" if it.unit else it.text
        self.canvas.create_text(text_x, it.y, text=label, anchor="w",
                                fill=_INK if it.strong else it.color, font=font, tags=tag)
        self._pill_behind(tag, pad_x, pad_y, _PILL_STRONG if it.strong else _PILL)

    def _pill_behind(self, tag: str, pad_x: int, pad_y: int, fill: str) -> None:
        """แคปซูลครอบทุกอย่างที่ติด tag แล้วดันไปอยู่ข้างหลัง."""
        x0, y0, x1, y1 = self.canvas.bbox(tag)
        pill = self._round_rect(x0 - pad_x, y0 - pad_y, x1 + pad_x, y1 + pad_y, 14, fill, f"{tag}bg")
        self.canvas.tag_lower(pill, tag)

    def _round_rect(self, x0: float, y0: float, x1: float, y1: float, radius: float, fill: str, tag: str) -> int:
        r = min(radius, (y1 - y0) / 2, (x1 - x0) / 2)
        points = []
        for cx, cy, start in ((x1 - r, y0 + r, 270), (x1 - r, y1 - r, 0), (x0 + r, y1 - r, 90), (x0 + r, y0 + r, 180)):
            for step in range(7):
                angle = math.radians(start + 15 * step)
                points += (cx + r * math.cos(angle), cy + r * math.sin(angle))
        return self.canvas.create_polygon(points, fill=fill, outline="", tags=tag)

    def show_status(self, text: str, warning: str = "") -> None:
        """บรรทัดสถานะมุมซ้ายบน. ส่วนหลัง " — " เป็นคำใบ้ปุ่มลัด จึงสีจางกว่า."""
        c = self.canvas
        c.delete("status", "statusbg")
        message, dash, hint = text.partition(" — ")
        x = 34
        for part, color in (("PoE Price Check", PRICE), (message, PRICE), (hint if dash else "", MUTED)):
            if part:
                item = c.create_text(x, 14, text=part, anchor="nw", fill=color, font=_STATUS_FONT, tags="status")
                x = c.bbox(item)[2] + 12
        middle = sum(c.bbox("status")[1::2]) / 2
        c.create_oval(20, middle - 3, 26, middle + 3, fill=_CORAL, outline="", tags="status")
        if warning:
            c.create_text(34, c.bbox("status")[3] + 2, text=warning, anchor="nw", fill=PRICE_UNSURE,
                          font=_STATUS_FONT, tags="status")
        self._pill_behind("status", 10, 5, _PILL)

    def draw_rumour_panel(self, rumours: list, x: float, y: float) -> None:
        """วาดตารางข่าวลือ Expedition (Rumour | Map | Mods | Rating) ที่พิกัด (x,y).
        rumours = list ของ Rumour (มี .name/.map/.mods/.rating). วาดทับของเดิม
        (ไม่ล้าง canvas) — เรียกหลัง render() แล้ว. ดันให้อยู่ในจอถ้าล้นขวา/ล่าง."""
        if not rumours:
            return
        c = self.canvas
        height = _PANEL_PAD * 2 + _PANEL_ROW_H * (len(rumours) + 1)
        # กันล้นจอ
        x = max(8, min(int(x), self.width - _PANEL_W - 8))
        y = max(8, min(int(y), self.height - height - 8))

        self._round_rect(x, y, x + _PANEL_W, y + height, 16, _PILL, "rumour")
        cx = x + _PANEL_PAD
        cy = y + _PANEL_PAD
        # หัวตาราง
        for col_x, title in _PANEL_COLS:
            c.create_text(cx + col_x, cy, text=title, anchor="nw",
                          fill=MUTED, font=_PANEL_HEAD_FONT, tags="rumour")
        cy += _PANEL_ROW_H
        # แถวข้อมูล
        for r in rumours:
            cells = (r.name, r.map, r.mods)
            for (col_x, _), value in zip(_PANEL_COLS, cells):
                c.create_text(cx + col_x, cy, text=value, anchor="nw",
                              fill=PRICE, font=_PANEL_FONT, tags="rumour")
            c.create_text(cx + _PANEL_COLS[3][0], cy, text=r.rating, anchor="nw",
                          fill=_rating_color(r.rating), font=_FONT, tags="rumour")
            cy += _PANEL_ROW_H

    def clear(self) -> None:
        self.canvas.delete("all")

    def destroy(self) -> None:
        try:
            self.root.destroy()
        except tk.TclError:
            pass
