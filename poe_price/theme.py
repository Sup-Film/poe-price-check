"""หน้าตาของหน้าต่างตั้งค่า / วิธีใช้งาน: พื้นขาวอุ่น การ์ดมุมโค้ง ปุ่มทรงแคปซูล.

ใช้ widget ของ ttk ตามเดิม (Tab / Space / ลูกศรยังใช้ได้) แค่เปลี่ยนภาพพื้นหลัง —
Tk วาดมุมโค้งเรียบไม่ได้ จึงคำนวณภาพเองด้วย stdlib แล้วให้ ttk ยืดเฉพาะส่วนกลาง.
"""

from __future__ import annotations

import ctypes
import os
import struct
import time
import tkinter as tk
import zlib
from tkinter import font as tkfont
from tkinter import ttk

from .overlay import _img_dir

BG = "#fdfcfc"
CARD = "#ffffff"
INK = "#000000"
MUTED = "#777169"
SOFT = "#f5f3f1"      # พื้นตอนเมาส์ชี้ / รายการที่เลือก
LINE = "#ebe8e4"
FIELD_LINE = "#d6d1ca"
CORAL = "#e8664f"     # จุดเน้นเดียวของหน้า + วงโฟกัส
DANGER = "#c0392b"
OK = "#2d7d2d"

_NAME = "PoePriceCheck"
_FAMILY = "Leelawadee UI"  # ไทยคมชัด มีในทุก Windows 10/11
_LIGHT = "Leelawadee UI Semilight"
_STEPS = 6  # ภาพระหว่างทางของสวิตช์ (ttk มีสถานะว่างให้ใช้ 6 ตัว)


def _rgb(color: str) -> tuple[int, int, int]:
    return int(color[1:3], 16), int(color[3:5], 16), int(color[5:7], 16)


def _png(width: int, height: int, rgba: bytes) -> bytes:
    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    stride = width * 4
    rows = b"".join(b"\0" + rgba[y * stride:(y + 1) * stride] for y in range(height))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def _motion_allowed() -> bool:
    """ผู้ใช้เปิด "เอฟเฟกต์ภาพเคลื่อนไหว" ใน Windows ไว้ไหม."""
    enabled = ctypes.c_int(1)
    ctypes.windll.user32.SystemParametersInfoW(0x1042, 0, ctypes.byref(enabled), 0)  # SPI_GETCLIENTAREAANIMATION
    return bool(enabled.value)


class Theme:
    """หนึ่งตัวต่อหนึ่ง Tk root — ถือภาพไว้ด้วย เพราะ Tk ลืมภาพที่ Python ปล่อยแล้ว."""

    def __init__(self, root: tk.Misc) -> None:
        self.root = root
        self.scale = root.winfo_fpixels("1i") / 96
        self.images: list[tk.PhotoImage] = []
        self.fonts = {
            "body": tkfont.Font(root, family=_FAMILY, size=11),
            "small": tkfont.Font(root, family=_FAMILY, size=9),
            "strong": tkfont.Font(root, family=_FAMILY, size=11, weight="bold"),
            "section": tkfont.Font(root, family=_FAMILY, size=13),
            "heading": tkfont.Font(root, family=_LIGHT, size=17),
            "title": tkfont.Font(root, family=_LIGHT, size=24),
        }
        self.style = ttk.Style(root)
        self.style.theme_create(_NAME, parent="clam")
        self.style.theme_use(_NAME)
        self._build()

    def px(self, value: float) -> int:
        return round(value * self.scale)

    # ---- ภาพ ----------------------------------------------------------------

    def box(self, width: int, height: int, radius: float, fill: str | None, line: str | None = None,
            thick: float = 0, inset: float = 0, outside: str | None = None) -> tk.PhotoImage:
        """สี่เหลี่ยมมุมโค้งขอบเรียบ. inset = หดเข้าจากขอบภาพ.
        fill=None + outside = กรอบมุมไว้ทับภาพให้ดูมุมโค้ง."""
        def pixel(x: int, y: int) -> bytes:
            # ระยะจากกลางพิกเซลถึงขอบ (ลบ = อยู่ข้างใน) แปลงเป็นสัดส่วนที่ถูกทับ 0..1
            dx = abs(x + .5 - width / 2) - width / 2 + radius
            dy = abs(y + .5 - height / 2) - height / 2 + radius
            edge = (max(dx, 0) ** 2 + max(dy, 0) ** 2) ** .5 + min(max(dx, dy), 0) - radius + inset
            inside = min(1, max(0, .5 - edge))
            if outside is not None:
                return bytes((*_rgb(outside), round(255 * (1 - inside))))
            middle = min(1, max(0, .5 - edge - thick)) if line else 1
            return bytes((*(round(f * middle + e * (1 - middle)) for f, e in zip(_rgb(fill), _rgb(line or fill))),
                          round(255 * inside)))

        # ซ้ายขวา/บนล่างเหมือนกัน และตรงกลางเป็นสีเดียว — คำนวณจริงแค่มุมเดียว
        corner = int(radius) + 3
        columns = [min(x, width - 1 - x, corner) for x in range(width)]
        rows = {}
        for y in {min(y, height - 1 - y, corner) for y in range(height)}:
            cells = {x: pixel(x, y) for x in set(columns)}
            rows[y] = b"".join(cells[x] for x in columns)
        pixels = b"".join(rows[min(y, height - 1 - y, corner)] for y in range(height))
        image = tk.PhotoImage(master=self.root, data=_png(width, height, pixels), format="png")
        self.images.append(image)
        return image

    def _element(self, name: str, height: int, looks: dict[str, tuple], radius: int | None = None) -> None:
        """element ที่ยืดได้. looks = สถานะ -> (พื้น, เส้น, หนา); "" = ปกติ, ตัวก่อนชนะตัวหลัง.

        ttk ไม่ได้ยืดส่วนกลางแต่ปูซ้ำทีละแผ่น ส่วนกลางเล็กไปการ์ดหนึ่งใบต้องวาดเป็นหมื่นครั้ง
        (โปรแกรมค้างหลายวินาที) จึงเผื่อส่วนกลางให้ใหญ่."""
        border = (height - 1) // 2 if radius is None else radius
        wide = 2 * border + self.px(200)
        tall = 2 * border + 1 if radius is None else wide
        images = {state: self.box(wide, tall, radius or tall / 2, *look) for state, look in looks.items()}
        states = [(*state.split(), image) for state, image in images.items() if state]
        self.style.element_create(name, "image", images[""], *states,
                                  border=border, padding=0, sticky="nswe", width=2 * border + 1, height=tall if radius is None else 2 * border)

    def _pill(self, style: str, looks: dict[str, tuple], pad: float, body: str = "Button") -> None:
        height = self.fonts["body"].metrics("linespace") + 2 * self.px(6)
        self._element(f"{style}.pill", height, looks)
        self.style.layout(style, [(f"{style}.pill", {"sticky": "nswe", "children": [
            (f"{body}.padding", {"sticky": "nswe", "children": [(f"{body}.label", {"sticky": ""})]})]})])
        self.style.configure(style, font=self.fonts["body"], padding=(self.px(pad), self.px(6)), anchor="center")

    # ---- style --------------------------------------------------------------

    def _build(self) -> None:
        s, px, one = self.style, self.px, max(1, self.px(1))
        ring = (CORAL, max(2, px(2)))
        s.configure(".", background=BG, foreground=INK, font=self.fonts["body"], borderwidth=0, relief="flat",
                    focuscolor=CORAL)

        self._element("Card.frame", 0, {"": (CARD, LINE, one)}, radius=px(16))
        s.layout("Card.TFrame", [("Card.frame", {"sticky": "nswe"})])
        s.configure("In.TFrame", background=CARD)
        s.configure("In.TLabel", background=CARD)
        s.configure("Section.TLabel", background=CARD, font=self.fonts["section"])
        s.configure("Note.TLabel", background=CARD, foreground=MUTED, font=self.fonts["small"])
        s.configure("Dim.TLabel", foreground=MUTED, font=self.fonts["small"])

        # ปุ่มหลักสีดำ / ปุ่มรองขอบบาง / ปุ่มเปล่า — ตอนกดหดลงนิดเดียว ให้รู้ว่ากดติด
        self._pill("Primary.TButton", {"pressed": ("#33302d", None, 0, one), "focus": (INK, *ring), "active": ("#33302d",),
                                       "": (INK,)}, 22)
        s.configure("Primary.TButton", foreground="#ffffff")
        line = {"pressed": (SOFT, FIELD_LINE, one, one), "focus": (CARD, *ring), "active": (SOFT, FIELD_LINE, one),
                "": (CARD, FIELD_LINE, one)}
        self._pill("Line.TButton", line, 18)
        s.configure("CardLine.TButton", background=CARD)
        self._pill("CardLine.TButton", line, 18)
        self._pill("Ghost.TButton", {"pressed": (SOFT, None, 0, one), "focus": (BG, *ring), "active": (SOFT,), "": (BG,)}, 20)
        s.configure("Danger.Ghost.TButton", foreground=DANGER)
        s.configure("Muted.Ghost.TButton", foreground=MUTED, font=self.fonts["small"])
        s.map("Muted.Ghost.TButton", foreground=[("active", INK)])

        # ตัวเลือกแบบแคปซูล (หน่วยเงิน)
        s.configure("Pick.TRadiobutton", background=CARD)
        self._pill("Pick.TRadiobutton", {"selected focus": (INK, *ring), "selected": (INK,), "focus": (CARD, *ring),
                                         "active": (SOFT, FIELD_LINE, one), "": (CARD, FIELD_LINE, one)}, 12,
                   body="Radiobutton")
        s.map("Pick.TRadiobutton", foreground=[("selected", "#ffffff")])

        self._combobox(ring, one)
        self._switch_and_slider(ring)

    def _combobox(self, ring: tuple, one: int) -> None:
        s, px = self.style, self.px
        height = self.fonts["body"].metrics("linespace") + 2 * px(5)
        self._element("Field.field", height, {"focus": (CARD, *ring), "active": (CARD, MUTED, one),
                                              "": (CARD, FIELD_LINE, one)}, radius=px(10))
        s.element_create("Chevron.downarrow", "image", self._chevron(), sticky="")
        s.layout("TCombobox", [("Field.field", {"sticky": "nswe", "children": [
            ("Chevron.downarrow", {"side": "right", "sticky": ""}),
            ("Combobox.padding", {"expand": "1", "sticky": "nswe", "children": [
                ("Combobox.textarea", {"sticky": "nswe"})]})]})])
        s.configure("TCombobox", background=CARD, foreground=INK, padding=(px(12), px(5), 0, px(5)),
                    selectbackground=CARD, selectforeground=INK, insertcolor=INK)
        s.map("TCombobox", selectbackground=[("!readonly", SOFT)])
        s.configure("ComboboxPopdownFrame", background=FIELD_LINE, borderwidth=one, relief="flat")
        s.layout("Vertical.TScrollbar", [("Vertical.Scrollbar.trough", {"sticky": "ns", "children": [
            ("Vertical.Scrollbar.thumb", {"expand": "1", "sticky": "nswe"})]})])
        s.configure("Vertical.TScrollbar", background=FIELD_LINE, troughcolor=CARD, bordercolor=CARD,
                    lightcolor=FIELD_LINE, darkcolor=FIELD_LINE, arrowsize=px(10), gripcount=0)
        for option, value in (("font", self.fonts["body"]), ("background", CARD), ("foreground", INK),
                              ("selectBackground", SOFT), ("selectForeground", INK), ("relief", "flat"),
                              ("borderWidth", px(6)), ("highlightThickness", 0), ("activeStyle", "none")):
            self.root.option_add(f"*TCombobox*Listbox.{option}", value)

    def _chevron(self) -> tk.PhotoImage:
        """ลูกศรลงเส้นบาง + ที่ว่างด้านขวา."""
        width, height, half = self.px(24), self.px(12), self.px(4.5)
        pixels = bytearray()
        for y in range(height):
            for x in range(width):
                across = abs(x + .5 - self.px(9))
                off = abs(across + (y + .5 - height / 2) - half / 2) / 2 ** .5
                cover = min(1, max(0, .55 * self.scale + .5 - off)) if across <= half else 0
                pixels += bytes((*_rgb(MUTED), round(255 * cover)))
        image = tk.PhotoImage(master=self.root, data=_png(width, height, bytes(pixels)), format="png")
        self.images.append(image)
        return image

    def _switch_and_slider(self, ring: tuple) -> None:
        s, px = self.style, self.px
        knob = px(16)

        dot = self.box(knob, knob, knob / 2, CARD)

        width, height, gap = px(38), px(22), px(3)

        def frame(on: float, *line: object) -> tk.PhotoImage:
            color = "#" + "".join(f"{round(a + (b - a) * on):02x}" for a, b in zip(_rgb(FIELD_LINE), _rgb(INK)))
            base = self.box(width, height, height / 2, color, *line)
            base.tk.call(base, "copy", dot, "-to", round(gap + (width - knob - 2 * gap) * on), (height - knob) // 2,
                         "-compositingrule", "overlay")
            return base

        # user1..user6 = ภาพระหว่างทางตอนเลื่อน (ดู switch)
        between = [(f"user{i}", frame(i / (_STEPS + 1))) for i in range(1, _STEPS + 1)]
        s.element_create("Switch.indicator", "image", frame(0), *between, ("selected", "focus", frame(1, *ring)),
                         ("selected", frame(1)), ("focus", frame(0, *ring)), sticky="")
        s.layout("Switch.TCheckbutton", [("Checkbutton.padding", {"sticky": "nswe", "children": [
            ("Switch.indicator", {"side": "right", "sticky": ""}),
            ("Checkbutton.label", {"side": "left", "sticky": "w"})]})])
        s.configure("Switch.TCheckbutton", background=CARD, font=self.fonts["body"], padding=0)

        end = px(2)
        track = self.box(2 * end + 1, 2 * end, end, FIELD_LINE)
        s.element_create("Track.trough", "image", track, border=(end, 0), padding=0, sticky="we", height=knob)
        s.element_create("Knob.slider", "image", self.box(knob, knob, knob / 2, INK),
                         ("focus", self.box(knob, knob, knob / 2, INK, *ring)), sticky="")
        s.layout("Horizontal.TScale", [("Track.trough", {"sticky": "we"}),
                                       ("Knob.slider", {"side": "left", "sticky": ""})])
        s.configure("Horizontal.TScale", background=CARD)

    def switch(self, parent: tk.Misc, text: str, variable: tk.BooleanVar) -> ttk.Checkbutton:
        """สวิตช์. คลิกแล้วปุ่มเลื่อนไป 160 ms (คลิกซ้ำกลางทาง = ย้อนจากตรงนั้น).
        กดด้วยคีย์บอร์ด หรือปิดแอนิเมชันไว้ใน Windows = เปลี่ยนทันที."""
        box = ttk.Checkbutton(parent, text=text, variable=variable, style="Switch.TCheckbutton")
        at = float(variable.get())
        clicked, job = False, None

        def on_release(_event: tk.Event) -> None:
            nonlocal clicked
            clicked = True

        def slide(start: float, target: float, began: float) -> None:
            nonlocal at, job
            t = min(1.0, (time.perf_counter() - began) / .16)
            at = start + (target - start) * (1 - (1 - t) ** 4)  # ease-out แรง: ตอบสนองทันทีที่คลิก
            step = round(at * (_STEPS + 1)) if t < 1 else 0
            box.state([f"{'' if i == step else '!'}user{i}" for i in range(1, _STEPS + 1)])
            job = box.after(10, slide, start, target, began) if t < 1 else None

        def toggled() -> None:
            nonlocal clicked, at, job
            if job:
                box.after_cancel(job)
            target = float(variable.get())
            if not (clicked and _motion_allowed()):
                at = target
            clicked = False
            slide(at, target, time.perf_counter() if at != target else 0)

        box.bind("<ButtonRelease-1>", on_release)
        box.configure(command=toggled)
        return box

    # ---- ชิ้นส่วนของหน้าต่าง ---------------------------------------------------

    def window(self, parent: tk.Misc, title: str) -> tk.Toplevel:
        win = tk.Toplevel(parent, bg=BG)
        win.title(title)
        win.attributes("-topmost", True)
        win.resizable(False, False)
        size = self.px(32)
        icon = self.box(size, size, size * .28, INK)
        dot = self.box(size // 2, size // 2, size / 4, CORAL)
        icon.tk.call(icon, "copy", dot, "-to", size // 4, size // 4, "-compositingrule", "overlay")
        win.iconphoto(False, icon)
        return win

    def show(self, win: tk.Toplevel, parent: tk.Misc) -> tk.Toplevel:
        """วางกลางจอ แล้วรับโฟกัส."""
        win.update_idletasks()
        x = (win.winfo_screenwidth() - win.winfo_reqwidth()) // 2
        y = (win.winfo_screenheight() - win.winfo_reqheight()) // 2 - self.px(20)
        win.geometry(f"+{max(0, x)}+{max(0, y)}")
        win.transient(parent)
        win.grab_set()
        win.focus_force()
        win.update_idletasks()
        # แถบชื่อหน้าต่างสีเดียวกับพื้น (Windows 11; รุ่นเก่ากว่าไม่รู้จักค่านี้ก็แค่ไม่เปลี่ยน)
        red, green, blue = _rgb(BG)
        color = ctypes.c_int(blue << 16 | green << 8 | red)
        ctypes.windll.dwmapi.DwmSetWindowAttribute(
            ctypes.c_void_p(int(win.wm_frame(), 16)), 35, ctypes.byref(color), 4)  # DWMWA_CAPTION_COLOR
        return win

    def hero(self, parent: tk.Misc, width: int, title: str, tag: str, action: str, command) -> tk.Canvas:
        """แถบภาพด้านบนของหน้าต่าง: ชื่อโปรแกรม + หัวเรื่อง + ปุ่มมุมขวา."""
        height = self.px(116)
        canvas = tk.Canvas(parent, width=width, height=height, bg=BG, highlightthickness=0, bd=0)
        full = tk.PhotoImage(master=self.root, file=os.path.join(_img_dir(), "hero.png"))
        # Tk ย่อภาพได้เป็นเศษส่วนเท่านั้น: เลือกตัวที่เล็กสุดที่ยังเต็มความกว้าง (ล้นนิดหน่อย ตัดทางซ้าย)
        zoom, shrink = min(((a, b) for b in range(1, 5) for a in range(1, 2 * b + 1)
                            if full.width() * a >= width * b), key=lambda f: f[0] / f[1])
        art = canvas.art = full.zoom(zoom).subsample(shrink)  # canvas.art = กัน Python ทิ้งภาพ
        canvas.create_image(width, height, image=art, anchor="se")
        radius = self.px(16)
        corners = self.box(2 * radius, 2 * radius, radius, None, outside=BG)
        for name, x, y, area in (("nw", 0, 0, (0, 0)), ("ne", width, 0, (radius, 0)),
                                 ("sw", 0, height, (0, radius)), ("se", width, height, (radius, radius))):
            corner = tk.PhotoImage(master=self.root)
            corner.tk.call(corner, "copy", corners, "-from", *area, area[0] + radius, area[1] + radius)
            setattr(canvas, name, corner)
            canvas.create_image(x, y, image=corner, anchor=name)
        left, top = self.px(24), self.px(32)
        name = canvas.create_text(left, top, text="PoE Price Check", anchor="w", fill="#ffffff",
                                  font=self.fonts["strong"])
        end = canvas.bbox(name)[2]
        dot = self.box(self.px(7), self.px(7), self.px(7) / 2, CORAL)
        canvas.create_image(end + self.px(5), top + self.px(3), image=dot, anchor="w")
        canvas.create_text(end + self.px(22), top, text=tag, anchor="w", fill="#d9b8b4", font=self.fonts["small"])
        canvas.create_text(left - self.px(1), self.px(78), text=title, anchor="w", fill="#ffffff",
                           font=self.fonts["title"])
        # มุมปุ่มโปร่งใสไม่ได้ จึงทาสีของภาพตรงนั้น (ภาพมืดเกือบเรียบที่มุมขวาบน)
        right = width - self.px(20)
        under = art.get(art.width() - self.px(70), art.height() - height + top)
        self.style.configure("Hero.Line.TButton", background="#%02x%02x%02x" % under)
        canvas.create_window(right, top, anchor="e", window=ttk.Button(
            canvas, text=action, style="Hero.Line.TButton", command=command))
        return canvas


def theme_for(widget: tk.Misc) -> Theme:
    root = widget.nametowidget(".")
    if not hasattr(root, "_poe_theme"):
        root._poe_theme = Theme(root)
    return root._poe_theme
