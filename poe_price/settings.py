"""หน้าต่างตั้งค่า (Settings) + หน้าวิธีใช้งาน (Help).

เป็นหน้าต่าง Tk ปกติ (มีกรอบ คลิกได้) แยกจาก overlay ที่คลิกทะลุ. เปิดด้วยปุ่ม F8
(เปลี่ยนได้) หรือเปิดโปรแกรมซ้ำ.
หน้าตาทั้งหมดอยู่ใน theme.py.
"""

from __future__ import annotations

import tkinter as tk
import webbrowser
from tkinter import ttk

from . import __version__
from .config import AUTO_HIDE_CHOICES, AppConfig
from .hotkeys import KEY_ORDER
from .leagues import DEFAULT_LEAGUE
from .theme import BG, DANGER, INK, MUTED, OK, theme_for

_CURRENCIES = ["divine", "exalted", "chaos"]
# fallback เมื่อยังดึงรายชื่อลีกจาก poe.ninja ไม่ได้ (เพิ่งเปิด/เน็ตพัง) —
# ปกติรายการจริงมาจาก client.fetch_league_index() ผ่านพารามิเตอร์ leagues ของ open_settings
_LEAGUE_SUGGESTIONS = [DEFAULT_LEAGUE, f"HC {DEFAULT_LEAGUE}", "Standard", "Hardcore"]

# ลิงก์สนับสนุน (YouTube membership) — เปิดในเบราว์เซอร์ ไม่ล็อกฟีเจอร์ใด ๆ
SUPPORT_URL = "https://www.youtube.com/c/NokrangerChannel/join"


def _hide_label(seconds: int) -> str:
    return f"{seconds} วินาที" if seconds else "ไม่หายเอง (กดปุ่มซ้ำ)"


def open_help(parent: tk.Misc, config: AppConfig) -> tk.Toplevel:
    """หน้าต่าง 'วิธีใช้งาน' — อธิบายการใช้งานเป็นภาษาไทยชัด ๆ."""
    ui = theme_for(parent)
    px = ui.px
    win = ui.window(parent, "วิธีใช้งาน — PoE Price Check")

    page = ttk.Frame(win, padding=(px(28), px(8), px(10), 0))
    page.pack(fill="both", expand=True)
    # ไม่ให้สูงเกินจอ (จอเล็กหรือขยายหน้าจอไว้)
    lines = min(26, int((win.winfo_screenheight() * .85 - px(130)) / (ui.fonts["body"].metrics("linespace") + px(4))))
    txt = tk.Text(page, width=58, height=lines, wrap="word", font=ui.fonts["body"], bg=BG, fg=INK,
                  padx=0, pady=px(8), relief="flat", bd=0, highlightthickness=0, cursor="arrow",
                  spacing1=px(2), spacing2=px(2), spacing3=px(2), tabs=(px(110),))
    bar = ttk.Scrollbar(page, orient="vertical", command=txt.yview)
    txt.configure(yscrollcommand=bar.set)
    txt.tag_configure("h", font=ui.fonts["heading"], spacing1=px(20), spacing3=px(6))
    hang = ui.fonts["body"].measure("•  ")
    txt.tag_configure("text", lmargin2=hang)  # บรรทัดที่ตัดลงมาตรงกับข้อความ ไม่ใช่ตรงกับจุด

    def add(text: str, tag: str = "text"):
        txt.insert("end", text + "\n", tag)

    add("เริ่มใช้งาน", "h")
    add("1. ตั้งเกมเป็นโหมด Windowed หรือ Borderless")
    add("    (ห้าม Fullscreen เด็ดขาด — ไม่งั้นจอดำ ราคาไม่ขึ้น)")
    add("2. เปิดโปรแกรม รอมุมซ้ายบนขึ้น “พร้อม! ได้ราคา…”")
    add("3. ในเกม เปิดกระเป๋า / stash / Ritual แล้วเลื่อนเมาส์ออกจากของ")
    show, icons, unit = config.toggle_key, config.icon_key, config.currency_key
    add(f"4. กด {icons} → ราคาขึ้นบนแต่ละช่อง (กดอีกครั้ง = ซ่อน)")

    add("ถ้าเกมเป็นภาษาอังกฤษ ใช้ได้อีก 2 แบบ", "h")
    add("•  ชี้ของชิ้นเดียวแล้วกด Ctrl+C = ราคาขึ้นข้างเมาส์ แม่นที่สุด")
    add(f"•  มีชื่อของขึ้นบนจอ เช่น รายการรางวัล แล้วกด {show} = ราคาขึ้นข้างชื่อ")

    add("ปุ่มลัด", "h")
    add(f"{icons}\tราคาของในกระเป๋า / stash / Ritual (ดูจากรูป ใช้ได้ทุกภาษา)")
    add(f"{show}\tราคาข้างชื่อของบนจอ (เกมภาษาอังกฤษ)")
    add(f"{unit}\tสลับหน่วยเงิน (divine / exalted / chaos)")
    add(f"{config.settings_key}\tเปิดหน้าตั้งค่า (หรือเปิดไฟล์ Settings ในโฟลเดอร์โปรแกรม)")
    add("Ctrl + Alt + Q\tปิดโปรแกรม")

    add("เคล็ดลับ", "h")
    add(f"•  เลื่อนหน้า/เปลี่ยนของ แล้วกด {show} ใหม่ เพื่ออ่านอีกรอบ")
    add(f"•  ราคาจาก {show} / {icons} หายเองได้ — ปรับเวลาหรือปิดในหน้าตั้งค่า ช่อง “ราคาหายเอง”")
    add("•  กดปุ่มเปิดหน้าตั้งค่าแล้วเกมถ่ายภาพหน้าจอ = ปุ่มชนกับเกม เปลี่ยน “ปุ่มเปิดหน้านี้” เป็นปุ่มอื่นได้")
    add("•  ป้ายสีขาว = ราคาตั้งแต่ 1 divine ขึ้นไป")
    add("•  ลีกจบเมื่อไหร่ โปรแกรมเปลี่ยนเป็นลีกใหม่ให้เอง (HC ไป HC)")
    add("•  อยากเลือกเองก็ได้ ในช่อง “ลีก”")
    add("•  ราคาอัปเดตเองทุก 30 นาที — อยากได้สดกด “ดึงราคาใหม่ตอนนี้”")
    add("•  ราคายูนีค = ราคาเฉลี่ยบน poe.ninja (ไม่ดู roll / corrupt ของชิ้นจริง)")

    add(f"โหมดจำรูป {icons} (หน้าต่างที่ไม่มีชื่อ)", "h")
    add(f"•  เปิดหน้าต่าง Ritual / กระเป๋า / stash เลื่อนเมาส์ออกจากไอเทม แล้วกด {icons}")
    add("•  ราคาขึ้นในแต่ละช่อง เป็นราคาต่อ 1 ชิ้น (กดอีกครั้ง = ซ่อน)")
    add(f"•  ไอคอนหน้าตัวเลข = หน่วยเงิน กด {unit} เปลี่ยนได้ทันที")
    add("•  ลงท้าย + = รูปนี้มีหลายแบบ ราคาอย่างน้อยเท่านี้ — กด Ctrl+C ดูตัวจริง")
    add("•  ช่องที่ไม่มีราคา = จำไม่ได้ / rare / magic")
    add("•  ครั้งแรกต้องโหลดรูปไอคอนก่อน (~12 MB ครั้งเดียว)")

    add("โหมด Ctrl+C (แม่นที่สุด)", "h")
    add("•  เอาเมาส์ชี้ไอเทมในเกม แล้วกด Ctrl+C — ราคาขึ้นข้างเมาส์ (หายเองใน 15 วินาที)")
    add("•  ใช้ได้กับเกมภาษาอังกฤษเท่านั้น")
    add("•  รู้ชื่อ + ฐานเป๊ะ ยูนีคได้ราคาของฐานนั้นจริง (เช่น Runemastered)")
    add("•  เปิด “ถามราคาเทรดจริง” = ยูนีคจะได้ราคาจากเว็บเทรด GGG ด้วย")
    add("   (ค่ากลางของ 10 ชิ้นที่ซื้อได้ทันทีถูกสุด · ไม่ใช้บัญชีของคุณ)")

    add("ราคาไม่ขึ้น? เช็คนี่", "h")
    add("•  เกมต้องเป็น Windowed / Borderless")
    add(f"•  เกมภาษาไทยใช้ได้เฉพาะ {icons}")
    add("•  ถ้าขึ้น “ดึงราคาไม่ได้” → กด “ดึงราคาใหม่ตอนนี้”")
    add("•  ยูนีคที่ยังไม่ identify (เห็นแค่ชื่อฐาน) ตีราคาไม่ได้")
    add("•  ของบางชนิด (เจมตัด / Precursor Tablet) ยังไม่รองรับ")

    txt.configure(state="disabled")
    bar.pack(side="right", fill="y", padx=(px(12), 0), pady=px(12))
    txt.pack(side="left", fill="both", expand=True)

    ttk.Button(win, text="ปิด", style="Primary.TButton", command=win.destroy).pack(pady=px(16))
    win.bind("<Escape>", lambda _e: win.destroy())
    return ui.show(win, parent)


def open_settings(parent: tk.Misc, config: AppConfig, on_save, on_refresh=None, on_quit=None,
                  leagues: list[str] | None = None) -> tk.Toplevel:
    """on_save ได้ dict เฉพาะค่าที่ผู้ใช้เปลี่ยน — ค่าอื่นอาจเปลี่ยนไปแล้วระหว่างหน้าต่างเปิดอยู่."""
    ui = theme_for(parent)
    px = ui.px
    win = ui.window(parent, "PoE Price Check — ตั้งค่า")
    frm = ttk.Frame(win, padding=(px(16), px(4), px(16), px(12)))
    frm.grid()
    column = px(372)

    top = ui.hero(frm, 2 * column + px(12), "ตั้งค่า", f"v{__version__}",
                  "วิธีใช้งาน", lambda: open_help(win, config))
    top.grid(row=0, column=0, columnspan=2)

    def card(row: int, col: int, title: str) -> ttk.Frame:
        outer = ttk.Frame(frm, style="Card.TFrame", padding=(px(20), px(16), px(20), px(18)))
        outer.grid(row=row, column=col, sticky="nswe", pady=(px(12), 0), padx=(px(12) if col else 0, 0))
        outer.columnconfigure(1, weight=1)
        frm.columnconfigure(col, minsize=column + (px(12) if col else 0))
        ttk.Label(outer, text=title, style="Section.TLabel").grid(row=0, column=0, columnspan=2, sticky="w",
                                                                  pady=(0, px(8)))
        return outer

    def field(box: ttk.Frame, row: int, label: str, variable: tk.StringVar, values: list[str],
              width: int, state: str = "readonly") -> None:
        ttk.Label(box, text=label, style="In.TLabel").grid(row=row, column=0, sticky="w", pady=px(5))
        ttk.Combobox(box, textvariable=variable, values=values, width=width, state=state,
                     font=ui.fonts["body"]).grid(row=row, column=1, sticky="e", pady=px(5))

    # ---- ราคา ----
    price = card(1, 0, "ราคา")
    # ลีก — รายการจาก poe.ninja (ถ้าดึงได้) ไม่งั้นใช้ fallback; ยังพิมพ์ชื่อเองได้เสมอ
    league_values = list(leagues) if leagues else list(_LEAGUE_SUGGESTIONS)
    if config.league not in league_values:
        league_values.insert(0, config.league)
    league_var = tk.StringVar(value=config.league)
    field(price, 1, "ลีก", league_var, league_values, 24, state="normal")

    ttk.Label(price, text="หน่วยเงิน", style="In.TLabel").grid(row=2, column=0, sticky="w", pady=px(5))
    currency_var = tk.StringVar(value=config.currency)
    picks = ttk.Frame(price, style="In.TFrame")
    picks.grid(row=2, column=1, sticky="e", pady=px(5))
    for i, unit in enumerate(_CURRENCIES):
        ttk.Radiobutton(picks, text=unit.capitalize(), value=unit, variable=currency_var,
                        style="Pick.TRadiobutton").grid(row=0, column=i, padx=(px(6) if i else 0, 0))
    if on_refresh is not None:
        ttk.Button(price, text="ดึงราคาใหม่ตอนนี้", style="CardLine.TButton",
                   command=lambda: (on_refresh(), refreshing.config(text="กำลังดึงราคาใหม่…"))
                   ).grid(row=3, column=0, columnspan=2, sticky="w", pady=(px(8), 0))
        refreshing = ttk.Label(price, style="In.TLabel", foreground=OK)
        refreshing.grid(row=3, column=1, sticky="e", pady=(px(8), 0))

    # ---- ปุ่มลัด ----
    keys_card = card(1, 1, "ปุ่มลัด")
    toggle_var = tk.StringVar(value=config.toggle_key)
    currkey_var = tk.StringVar(value=config.currency_key)
    setkey_var = tk.StringVar(value=config.settings_key)
    iconkey_var = tk.StringVar(value=config.icon_key)
    for row, (label, var) in enumerate([
        ("ปุ่มแสดง/ซ่อน", toggle_var),
        ("ปุ่มจำรูปในช่อง", iconkey_var),
        ("ปุ่มสลับหน่วยเงิน", currkey_var),
        ("ปุ่มเปิดหน้านี้", setkey_var),
    ], start=1):
        field(keys_card, row, label, var, KEY_ORDER, 9)

    # ---- การแสดงผล ----
    look = card(2, 0, "การแสดงผล")
    ttk.Label(look, text="ความทึบ", style="In.TLabel").grid(row=1, column=0, sticky="w", pady=px(5))
    alpha_var = tk.IntVar(value=config.window_alpha)
    slider = ttk.Frame(look, style="In.TFrame")
    slider.grid(row=1, column=1, sticky="e", pady=px(5))
    percent = ttk.Label(slider, style="In.TLabel", foreground=MUTED, width=5, anchor="e")

    def show_percent(value: float) -> None:
        percent.config(text=f"{round(float(value) / 255 * 100)}%")

    show_percent(config.window_alpha)
    ttk.Scale(slider, from_=60, to=255, variable=alpha_var, orient="horizontal", length=px(150),
              command=show_percent).grid(row=0, column=0)
    percent.grid(row=0, column=1)

    # หายเอง (F9/F7) — ป้าย Ctrl+C หายเองใน 15 วินาทีอยู่แล้ว
    hide_choices = {_hide_label(n): n for n in sorted({*AUTO_HIDE_CHOICES, config.auto_hide})}
    hide_var = tk.StringVar(value=_hide_label(config.auto_hide))
    field(look, 2, "ราคาหายเอง", hide_var, list(hide_choices), 20)

    # ---- โหมด Ctrl+C + ราคาเทรด GGG (ต่อเน็ตเพิ่มอีกที่ จึงปิดไว้เป็นค่าเริ่มต้น) ----
    modes = card(2, 1, "ราคาตอนกด Ctrl+C")
    clip_var = tk.BooleanVar(value=config.clipboard_mode)
    trade_var = tk.BooleanVar(value=config.trade_enabled)
    for row, (label, note, var) in enumerate([
        ("เปิดโหมด Ctrl+C", "กดบนไอเทมในเกม ราคาขึ้นข้างเมาส์", clip_var),
        ("ถามราคาเทรดจริง", "เฉพาะยูนีค ต่อเน็ตไป pathofexile.com เพิ่ม", trade_var),
    ]):
        ui.switch(modes, label, var).grid(
            row=2 * row + 1, column=0, columnspan=2, sticky="we", pady=(px(12 if row else 5), 0))
        ttk.Label(modes, text=note, style="Note.TLabel").grid(row=2 * row + 2, column=0, columnspan=2, sticky="w")

    def form() -> dict:
        return {
            "league": league_var.get().strip() or config.league,
            "currency": currency_var.get(),
            "toggle_key": toggle_var.get(),
            "currency_key": currkey_var.get(),
            "icon_key": iconkey_var.get(),
            "settings_key": setkey_var.get(),
            "window_alpha": int(alpha_var.get()),
            "auto_hide": hide_choices[hide_var.get()],
            "clipboard_mode": bool(clip_var.get()),
            "trade_enabled": bool(trade_var.get()),
        }

    opened = form()

    def save() -> None:
        keys = (toggle_var.get(), currkey_var.get(), iconkey_var.get(), setkey_var.get())
        if len(set(keys)) < len(keys):
            msg.config(text="ปุ่มลัดซ้ำกัน — เลือกไม่ให้ซ้ำ  (duplicate keys)", foreground="#c0392b")
            return
        changed = {name: value for name, value in form().items() if value != opened[name]}
        win.destroy()
        on_save(changed)

    # ---- แถวล่าง ----
    foot = ttk.Frame(frm)
    foot.grid(row=3, column=0, columnspan=2, sticky="we", pady=(px(16), 0))
    foot.columnconfigure(1, weight=1)
    msg = ttk.Label(foot, text="", foreground=DANGER)
    msg.grid(row=0, column=1, sticky="e", padx=px(14))
    ttk.Button(foot, text="ยกเลิก", style="Line.TButton", command=win.destroy).grid(row=0, column=2, padx=px(8))
    ttk.Button(foot, text="บันทึก", style="Primary.TButton", command=save).grid(row=0, column=3)

    if on_quit is not None:
        def quit_app() -> None:
            win.destroy()
            on_quit()

        ttk.Button(foot, text="ปิดโปรแกรม (Ctrl+Alt+Q)", style="Danger.Ghost.TButton",
                   command=quit_app).grid(row=0, column=0)

    ttk.Button(frm, text="สนับสนุนผู้พัฒนา: สมัครสมาชิกช่อง Nokranger (YouTube)", style="Muted.Ghost.TButton",
               command=lambda: webbrowser.open(SUPPORT_URL)).grid(row=4, column=0, sticky="w", pady=(px(4), 0))
    ttk.Label(frm, text="ข้อมูลราคาจาก poe.ninja", style="Dim.TLabel").grid(
        row=4, column=1, sticky="e", pady=(px(4), 0))

    def enter(_event: tk.Event) -> None:
        focused = win.focus_get()
        focused.invoke() if isinstance(focused, ttk.Button) else save()

    win.bind("<Return>", enter)
    win.bind("<Escape>", lambda _e: win.destroy())
    return ui.show(win, parent)
