"""เปิดโปรแกรมจริง (poe_price.app.main) แล้วใช้งานแบบผู้เล่น เก็บหลักฐาน แล้วปิด.

    py drive.py doctor                       เครื่องนี้พร้อมให้ลองไหม (อ่านอย่างเดียว)
    py drive.py run [scan copy icons settings]   ลองฟีเจอร์ที่เลือก (ไม่ใส่ = ทั้งหมด)

ของจริง: main(), Tk overlay, thread ปุ่มลัด, OCR, การจับคู่, ราคาจาก poe.ninja, config บนดิสก์
ของแทน (ขอบ Windows เท่านั้น): ภาพหน้าจอ = docs/*.png, เกมอยู่หน้าสุด = ใช่, clipboard, ตำแหน่งเมาส์
ทุกหน้าต่างเปิดบนเดสก์ท็อปซ่อนของ Windows จึงไม่บังจอและไม่แย่งโฟกัสจากผู้ใช้.
ถ้าผู้ใช้เปิดเกมอยู่ จะไม่จองปุ่มลัดกับ Windows (การจองมีผลทั้งเครื่อง เกมจะไม่ได้รับปุ่มนั้น).
ออก 0 = ผ่านหมด, 1 = มีข้อที่ไม่ผ่าน, 2 = เครื่องไม่พร้อม/ค้าง.
"""

from __future__ import annotations

import argparse
import ctypes
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time
import traceback
import zlib
from ctypes import wintypes
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = Path(subprocess.run(["git", "rev-parse", "--show-toplevel"], cwd=HERE, check=True,
                           capture_output=True, text=True).stdout.strip())
sys.path.insert(0, str(REPO))
sys.dont_write_bytecode = True

LOCAL = Path(os.environ["LOCALAPPDATA"])
EVIDENCE_ROOT = LOCAL / "Temp" / "poe-price-check-evidence"
ICON_CACHE = LOCAL / "poe-price-check-verify" / "icons"  # ไม่ต้องโหลดไอคอน 12 MB ใหม่ทุกครั้ง
NAME_SUFFIX = "_verify"                                  # mutex/event คนละชื่อกับโปรแกรมที่ผู้ใช้เปิดอยู่
LIMIT = 300                                              # วินาที; เกินนี้ = ค้าง ปิดตัวเอง
DESKTOP = "PoePriceCheckVerify"

BELT = """Item Class: Stackable Currency
Rarity: Currency
Divine Orb
--------
Stack Size: 2/10
"""

user32 = ctypes.WinDLL("user32")
gdi32 = ctypes.WinDLL("gdi32")
kernel32 = ctypes.WinDLL("kernel32")
for function, result, arguments in (
    (user32.GetDC, wintypes.HDC, [wintypes.HWND]),
    (user32.ReleaseDC, ctypes.c_int, [wintypes.HWND, wintypes.HDC]),
    (user32.PrintWindow, wintypes.BOOL, [wintypes.HWND, wintypes.HDC, wintypes.UINT]),
    (user32.PostThreadMessageW, wintypes.BOOL, [wintypes.DWORD, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]),
    (gdi32.CreateCompatibleDC, wintypes.HDC, [wintypes.HDC]),
    (gdi32.CreateCompatibleBitmap, wintypes.HBITMAP, [wintypes.HDC, ctypes.c_int, ctypes.c_int]),
    (gdi32.SelectObject, wintypes.HGDIOBJ, [wintypes.HDC, wintypes.HGDIOBJ]),
    (gdi32.GetDIBits, ctypes.c_int, [wintypes.HDC, wintypes.HBITMAP, wintypes.UINT, wintypes.UINT,
                                     ctypes.c_void_p, ctypes.c_void_p, wintypes.UINT]),
    (gdi32.DeleteObject, wintypes.BOOL, [wintypes.HGDIOBJ]),
    (gdi32.DeleteDC, wintypes.BOOL, [wintypes.HDC]),
    (kernel32.OpenMutexW, wintypes.HANDLE, [wintypes.DWORD, wintypes.BOOL, wintypes.LPCWSTR]),
    (kernel32.CloseHandle, wintypes.BOOL, [wintypes.HANDLE]),
):
    function.restype, function.argtypes = result, arguments


# ---- doctor -----------------------------------------------------------------

def game_open() -> bool:
    from poe_price import capture
    return bool(user32.FindWindowW(capture._GAME_CLASS, None))


def doctor() -> list[str]:
    """คืนสิ่งที่ทำให้ลองไม่ได้. ไม่เปลี่ยนอะไรบนเครื่อง."""
    import poe_price
    from poe_price import app

    problems = []
    print(f"เวอร์ชัน {poe_price.__version__} · Python {sys.version.split()[0]} · {REPO}")
    try:
        from poe_price.ocr import create_default_engine
        create_default_engine()
        print("OCR: พร้อม")
    except Exception as exc:
        problems.append(f"OCR ใช้ไม่ได้: {exc!r} (ติดตั้งด้วย py -m pip install -r requirements.txt)")
    try:
        from poe_price.client import fetch_league_index
        print("poe.ninja: ตอบแล้ว ลีก " + ", ".join(fetch_league_index().names[:3]))
    except Exception as exc:
        problems.append(f"poe.ninja ไม่ตอบ: {exc}")
    mutex = kernel32.OpenMutexW(0x00100000, False, app._MUTEX_NAME)  # SYNCHRONIZE
    if mutex:
        kernel32.CloseHandle(mutex)
        problems.append("ผู้ใช้เปิด PoE Price Check อยู่ — ปุ่มลัดจะชนกัน ให้ผู้ใช้ปิดก่อน")
    if game_open():
        print("ผู้ใช้เปิดเกมอยู่: จะไม่จองปุ่มลัดกับ Windows")
    return problems


# ---- เตรียมโปรแกรม -----------------------------------------------------------

def rename_instance() -> None:
    from poe_price import app
    app._MUTEX_NAME += NAME_SUFFIX
    app._SETTINGS_EVENT_NAME += NAME_SUFFIX


def load_image(name: str):
    import asyncio

    from poe_price.capture import Capture
    from poe_price.icons import _open, _pixels

    async def run():
        decoder = await _open((REPO / "docs" / name).read_bytes())
        w, h = decoder.pixel_width, decoder.pixel_height
        return Capture(await _pixels(decoder, w, h), w, h)

    return asyncio.run(run())


def write_png(path: Path, width: int, height: int, bgra: bytearray) -> None:
    rgb = bytearray(width * height * 3)
    rgb[0::3], rgb[1::3], rgb[2::3] = bgra[2::4], bgra[1::4], bgra[0::4]
    rows = b"".join(b"\0" + rgb[y * width * 3:(y + 1) * width * 3] for y in range(height))
    chunk = lambda kind, data: (struct.pack(">I", len(data)) + kind + data
                                + struct.pack(">I", zlib.crc32(kind + data)))
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
                     + chunk(b"IDAT", zlib.compress(rows, 1)) + chunk(b"IEND", b""))


def window_pixels(hwnd: int, width: int, height: int) -> bytes:
    """ภาพของหน้าต่างเดียว (PrintWindow) — ไม่ติดอย่างอื่นบนจอผู้ใช้."""
    screen = user32.GetDC(None)
    memory, bitmap = gdi32.CreateCompatibleDC(screen), gdi32.CreateCompatibleBitmap(screen, width, height)
    previous = gdi32.SelectObject(memory, bitmap)
    try:
        user32.PrintWindow(hwnd, memory, 2)  # PW_RENDERFULLCONTENT
        gdi32.SelectObject(memory, previous)
        header = ctypes.create_string_buffer(struct.pack("<IiiHHIIiiII", 40, width, -height, 1, 32, 0, 0, 0, 0, 0, 0), 1064)
        pixels = ctypes.create_string_buffer(width * height * 4)
        gdi32.GetDIBits(memory, bitmap, 0, height, pixels, header, 0)
        return pixels.raw
    finally:
        gdi32.DeleteObject(bitmap)
        gdi32.DeleteDC(memory)
        user32.ReleaseDC(None, screen)


class Failed(Exception):
    pass


class Driver:
    """ทุก method เรียกบน Tk thread จาก script ที่เป็น generator."""

    def __init__(self, evidence: Path) -> None:
        self.evidence = evidence
        self.app = None
        self.image = None
        self.clip = ""
        self.clip_number = 1
        self.shots = 0
        self.keys_reserved = True  # False = ไม่ได้จองปุ่มกับ Windows เพราะเกมเปิดอยู่
        self.log_file = open(evidence / "run.log", "w", encoding="utf-8", buffering=1)

    def log(self, text: str) -> None:
        print(text, flush=True)
        self.log_file.write(text + "\n")

    # ---- สิ่งที่ผู้เล่นทำ ----

    def look_at(self, image: str, screen: tuple[int, int] | None = None) -> None:
        """screen = ขนาดจอเดิมของภาพที่ถูกครอป (F7 คำนวณขนาดช่องจากความสูงจอ) เติมขอบดำให้ครบ."""
        self.image = load_image(image)
        if screen is not None:
            w, h, pixels = self.image.width, self.image.height, self.image.pixels
            side = bytes((screen[0] - w) * 4)
            rows = b"".join(pixels[y * w * 4:(y + 1) * w * 4] + side for y in range(h))
            self.image = type(self.image)(rows + bytes(screen[0] * 4 * (screen[1] - h)), *screen)
        self.log(f"  จอ: docs/{image} ({self.image.width}x{self.image.height})")

    def press(self, field: str) -> None:
        """ส่ง WM_HOTKEY ให้ thread ปุ่มลัดของโปรแกรม = สิ่งที่ Windows ส่งเมื่อกดปุ่มจริง."""
        from poe_price.hotkeys import KEY_NAMES

        listener = self.app._hotkeys
        listener.wait_ready()
        name = "Ctrl+Alt+Q" if field == "quit" else getattr(self.app.config, field)
        wanted = (3, ord("Q")) if field == "quit" else (0, KEY_NAMES[name])
        hotkey = next(i for i, (mods, vk, _) in listener._bindings.items() if (mods, vk) == wanted)
        note = ""
        if not self.keys_reserved:
            note = "  (ไม่ได้จองปุ่มกับ Windows: เกมเปิดอยู่)"
        elif hotkey in listener.failed:
            note = "  (Windows จองปุ่มนี้ให้ไม่ได้: มีโปรแกรมอื่นใช้อยู่)"
        self.log(f"  กด {name}{note}")
        user32.PostThreadMessageW(listener._thread_id, 0x0312, hotkey, 0)

    def copy(self, text: str) -> None:
        self.clip, self.clip_number = text, self.clip_number + 1
        self.log(f"  Ctrl+C: {text.splitlines()[2]}")

    # ---- สิ่งที่ผู้เล่นเห็น ----

    def texts(self) -> list[tuple[int, int, str]]:
        """ข้อความบน overlay (ไม่นับเงาดำ และไม่นับบรรทัดสถานะ)."""
        canvas = self.app.overlay.canvas
        return [(*map(int, canvas.coords(i)), canvas.itemcget(i, "text")) for i in canvas.find_all()
                if canvas.type(i) == "text" and canvas.itemcget(i, "fill") != "#000000"
                and "status" not in canvas.gettags(i)]

    @property
    def status(self) -> str:
        canvas = self.app.overlay.canvas
        return " ".join(canvas.itemcget(i, "text") for i in canvas.find_withtag("status")
                        if canvas.type(i) == "text")

    def widgets(self, kind: str) -> list:
        found = []

        def walk(widget):
            if widget.winfo_class() == kind:
                found.append(widget)
            for child in widget.winfo_children():
                walk(child)

        if self.app._settings is not None and self.app._settings.winfo_exists():
            walk(self.app._settings)
        return found

    def field(self, label: str):
        """ช่องเลือกที่อยู่แถวเดียวกับป้าย label ในหน้า Settings."""
        for text in self.widgets("TLabel"):
            if label in str(text["text"]):
                row = text.grid_info()["row"]
                for box in self.widgets("TCombobox"):
                    if box.winfo_parent() == text.winfo_parent() and box.grid_info()["row"] == row:
                        return box
        raise Failed(f"หาช่อง {label!r} ในหน้า Settings ไม่เจอ")

    def click(self, text: str) -> None:
        button = next((b for b in self.widgets("TButton") if text in str(b["text"])), None)
        if button is None:
            raise Failed(f"หาปุ่ม {text!r} ไม่เจอ")
        self.log(f"  คลิก {text}")
        button.invoke()

    # ---- หลักฐาน ----

    def check(self, ok: bool, text: str) -> None:
        if not ok:
            raise Failed(text)
        self.log(f"  ok {text}")

    def shot(self, name: str) -> None:
        """PNG = ภาพที่โปรแกรมอ่าน + overlay จริงที่วาดทับ."""
        self.app.overlay.root.update_idletasks()
        self.shots += 1
        base, overlay = self.image, self.app.overlay
        picture = bytearray(base.pixels)
        drawn = window_pixels(overlay._hwnd(), overlay.width, overlay.height)
        for item in overlay.canvas.find_all():
            x0, y0, x1, y1 = overlay.canvas.bbox(item)
            for y in range(max(0, y0), min(base.height, overlay.height, y1)):
                for x in range(max(0, x0), min(base.width, overlay.width, x1)):
                    at = (y * overlay.width + x) * 4
                    if drawn[at:at + 3] != b"\1\1\1":  # สีคีย์ = โปร่งใส
                        to = (y * base.width + x) * 4
                        picture[to:to + 4] = drawn[at:at + 4]
        path = self.evidence / f"{self.shots:02d}-{name}.png"
        write_png(path, base.width, base.height, picture)
        self.log(f"  ภาพ {path.name}")

    def keep(self, name: str) -> str:
        """เก็บไฟล์ที่โปรแกรมเขียนเองใน data dir ไว้เป็นหลักฐาน."""
        from poe_price.config import data_dir

        source = Path(data_dir()) / name
        shutil.copy(source, self.evidence / name)
        return source.read_text(encoding="utf-8")


# ---- ฟีเจอร์ (ดู features/*.md) ---------------------------------------------

def scan(d: Driver):
    d.look_at("divine.png")
    d.press("toggle_key")
    yield "ราคาขึ้นบนจอ", lambda: d.texts() and "ซ่อน" in d.status, 30
    before = d.texts()
    d.check(len(before) >= 3, f"มีป้ายราคา {len(before)} อัน: {', '.join(t for *_, t in before[:6])}")
    report = d.keep("last_scan.txt")
    d.check("-> " in report, "last_scan.txt บอกชื่อที่จับคู่ได้")
    d.shot("scan")
    unit = d.app.config.currency
    d.press("currency_key")
    yield "หน่วยเงินเปลี่ยน", lambda: d.app.config.currency != unit and d.texts() != before, 5
    d.check(len(d.texts()) == len(before), f"{unit} -> {d.app.config.currency}: ป้ายครบเท่าเดิมโดยไม่สแกนใหม่")
    d.shot("scan-currency")
    d.press("toggle_key")
    yield "กดซ้ำแล้วซ่อน", lambda: not d.texts() and "ซ่อนแล้ว" in d.status, 5


def copy(d: Driver):
    d.look_at("bag.png")
    d.copy(BELT)
    yield "ป้ายราคาขึ้นข้างเมาส์", lambda: any("ninja" in t for *_, t in d.texts()), 5
    d.check(any("Divine Orb" in t for *_, t in d.texts()), "ป้ายบอกชื่อ Divine Orb")
    d.shot("copy")
    shown = d.texts()
    d.copy("ข้อความอื่น\nที่ผู้ใช้ก๊อป\nไม่ใช่ไอเทม")
    until = time.monotonic() + 1
    yield "รอดู 1 วินาที", lambda: time.monotonic() > until, 3
    d.check(d.texts() == shown, "ก๊อปข้อความที่ไม่ใช่ไอเทมแล้วป้ายไม่เปลี่ยน")
    yield "ป้ายหายเอง", lambda: not d.texts(), 16


def icons(d: Driver):
    d.look_at("bag.png", screen=(1920, 1080))
    d.press("icon_key")
    yield "จำรูปเสร็จ (ครั้งแรกโหลดไอคอน ~12 MB)", lambda: not d.app._busy and "กำลัง" not in d.status, 180
    d.check("จำได้" in d.status and len(d.texts()) >= 4, d.status.split(" — ")[0])
    d.keep("last_icons.txt")
    d.shot("icons")
    d.press("icon_key")
    yield "กดซ้ำแล้วซ่อน", lambda: not d.texts() and "ซ่อนแล้ว" in d.status, 5


def settings(d: Driver):
    from poe_price.config import config_path

    d.look_at("divine.png")
    d.press("settings_key")
    yield "หน้า Settings เปิด", lambda: d.widgets("TButton"), 5
    d.field("ปุ่มแสดง/ซ่อน").set("F10")
    d.field("ราคาหายเอง").set("10 วินาที")
    d.log("  เลือก ปุ่มแสดง/ซ่อน = F10, ราคาหายเอง = 10 วินาที")
    d.click("บันทึก (Save)")
    yield "หน้า Settings ปิด", lambda: not d.widgets("TButton"), 5
    saved = json.loads(Path(config_path()).read_text(encoding="utf-8"))
    d.check((saved["toggle_key"], saved["auto_hide"]) == ("F10", 10), "config.json บนดิสก์เปลี่ยนแล้ว")
    d.press("toggle_key")
    yield "ปุ่มใหม่สแกนได้", lambda: d.texts() and "หายเองใน 10 วิ" in d.status, 30
    d.shot("settings-new-key")
    yield "ราคาหายเองใน 10 วินาที", lambda: not d.texts(), 12

    second = subprocess.Popen([sys.executable, "-B", str(HERE / "drive.py"), "_second"])
    d.log("  เปิดโปรแกรมซ้ำ")
    try:
        yield "ตัวเดิมเปิดหน้า Settings ให้", lambda: d.widgets("TButton"), 15
        yield "ตัวที่สองปิดตัวเอง", lambda: second.poll() is not None, 5
        d.check(second.returncode == 0, "ตัวที่สองออกด้วย 0")
    finally:
        if second.poll() is None:
            second.kill()
    d.click("ยกเลิก (Cancel)")
    yield "หน้า Settings ปิด", lambda: not d.widgets("TButton"), 5


FEATURES = {"scan": scan, "copy": copy, "icons": icons, "settings": settings}


# ---- run --------------------------------------------------------------------

def run(names: list[str], reserve_keys: bool) -> int:
    evidence = EVIDENCE_ROOT / time.strftime("%Y%m%d-%H%M%S")
    evidence.mkdir(parents=True)
    scratch = Path(tempfile.mkdtemp(prefix="ppc-verify-"))
    icon_dir = scratch / "PoePriceHelper" / "icons"
    if ICON_CACHE.exists():
        shutil.copytree(ICON_CACHE, icon_dir)
    os.environ["LOCALAPPDATA"] = str(scratch)  # config/ไอคอน/log ของผู้ใช้ไม่ถูกแตะ

    from poe_price import app, capture, clipboard, hotkeys

    rename_instance()
    d, failures = Driver(evidence), []
    if not reserve_keys:
        d.keys_reserved = False
        hotkeys._user32.RegisterHotKey = lambda *_: 1
    screen = lambda: (0, 0, d.image.width, d.image.height)
    capture.capture_region = lambda left, top, width, height: d.image
    capture.foreground_monitor_rect = capture.foreground_window_rect = screen
    capture.game_in_foreground = lambda: True
    clipboard.clipboard_sequence = lambda: d.clip_number
    clipboard.cursor_pos = lambda: (700, 400)

    def script():
        yield "เปิดแล้วดึงราคาจาก poe.ninja เสร็จ", lambda: "พร้อม!" in d.status, 90
        d.log(f"  สถานะ: {d.status}")
        for name in names:
            d.log(f"== {name}")
            try:
                yield from FEATURES[name](d)
            except Exception as exc:
                failures.append(name)
                d.log(f"  ไม่ผ่าน {exc if isinstance(exc, Failed) else traceback.format_exc()}")
                d.log(f"  สถานะตอนนั้น: {d.status} · ข้อความ: {[t for *_, t in d.texts()][:10]}")
                if d.image:
                    d.shot(f"{name}-failed")
                if d.widgets("TButton"):
                    d.app._settings.destroy()

    def step(running, waiting=None, until=0.0):
        """เดิน script บน Tk thread: ทุก yield คือ (รออะไร, เงื่อนไข, วินาที)."""
        root = d.app.overlay.root
        try:
            if waiting is None or waiting[1]():
                if waiting:
                    d.log(f"  ok {waiting[0]}")
                waiting = next(running)
                until = time.monotonic() + waiting[2]
            elif time.monotonic() > until:
                waiting = running.throw(Failed(f"รอ {waiting[2]} วินาทีแล้วไม่เกิด: {waiting[0]}"))
                until = time.monotonic() + waiting[2]
            root.after(100, step, running, waiting, until)
        except StopIteration:
            d.press("quit")
        except Exception as exc:
            failures.append("launch")
            d.log(f"  ไม่ผ่าน {exc!r} · สถานะ: {d.status}")
            d.press("quit")

    class Driven(app.App):
        def run(self, *args, **kwargs):
            d.app = self
            self.overlay.root.clipboard_get = lambda: d.clip
            self.overlay.root.report_callback_exception = lambda *exc: (
                failures.append("tk"), d.log("".join(traceback.format_exception(*exc))))
            self.overlay.root.after(200, step, script())
            super().run(*args, **kwargs)
            if self._hotkeys.is_alive():
                failures.append("quit")
            d.log("== ปิดโปรแกรม: mainloop จบแล้ว thread ปุ่มลัด" + ("ยังค้าง" if self._hotkeys.is_alive() else "จบแล้ว"))
            finish()

    app.App = Driven

    def finish() -> None:
        """main() จบด้วย os._exit เสมอ จึงต้องสรุปผลและเก็บกวาดก่อนคืนกลับไป."""
        if icon_dir.exists():
            shutil.copytree(icon_dir, ICON_CACHE, dirs_exist_ok=True)
        shutil.rmtree(scratch, ignore_errors=True)
        d.log(("ผ่านหมด: " + ", ".join(names)) if not failures else "ไม่ผ่าน: " + ", ".join(failures))
        print(f"หลักฐาน: {evidence}", flush=True)
        os._exit(1 if failures else 0)

    def give_up():
        d.log(f"ค้างเกิน {LIMIT} วินาที — ปิดตัวเอง")
        shutil.rmtree(scratch, ignore_errors=True)
        os._exit(2)

    watchdog = threading.Timer(LIMIT, give_up)
    watchdog.daemon = True
    watchdog.start()
    app._warn_startup_failed = lambda _log: (failures.append("launch"), finish())  # ไม่เด้งกล่องข้อความ
    sys.argv = ["run.py"]
    return app.main()


class StartupInfo(ctypes.Structure):
    _fields_ = [("cb", wintypes.DWORD), ("reserved", wintypes.LPWSTR), ("desktop", wintypes.LPWSTR),
                ("title", wintypes.LPWSTR), ("numbers", wintypes.DWORD * 7), ("flags", wintypes.DWORD),
                ("show", wintypes.WORD), ("reserved2_size", wintypes.WORD), ("reserved2", ctypes.c_void_p),
                ("stdin", wintypes.HANDLE), ("stdout", wintypes.HANDLE), ("stderr", wintypes.HANDLE)]


class ProcessInfo(ctypes.Structure):
    _fields_ = [("process", wintypes.HANDLE), ("thread", wintypes.HANDLE),
                ("process_id", wintypes.DWORD), ("thread_id", wintypes.DWORD)]


def start_hidden(arguments: list[str]) -> int:
    """รันสคริปต์นี้ต่อบนเดสก์ท็อปซ่อน (subprocess ของ Python เลือกเดสก์ท็อปไม่ได้) แล้วรอผล."""
    import msvcrt

    user32.CreateDesktopW.restype = wintypes.HANDLE
    desktop = user32.CreateDesktopW(DESKTOP, None, None, 0, 0x10000000, None)  # GENERIC_ALL
    if not desktop:
        print("ไม่พร้อม: สร้างเดสก์ท็อปซ่อนไม่ได้")
        return 2
    sys.stdout.flush()
    outputs = [os.dup(1), os.dup(2)]  # สำเนา เพราะ handle เดิมอาจไม่ยอมให้เปลี่ยนเป็นแบบส่งต่อได้
    for fd in outputs:
        os.set_inheritable(fd, True)
    startup = StartupInfo(cb=ctypes.sizeof(StartupInfo), desktop=DESKTOP, flags=0x100,  # STARTF_USESTDHANDLES
                          stdout=msvcrt.get_osfhandle(outputs[0]), stderr=msvcrt.get_osfhandle(outputs[1]))
    process = ProcessInfo()
    command = ctypes.create_unicode_buffer(subprocess.list2cmdline(
        [sys.executable, "-B", str(HERE / "drive.py"), *arguments]))
    try:
        if not kernel32.CreateProcessW(None, command, None, None, True, 0, None, None,
                                       ctypes.byref(startup), ctypes.byref(process)):
            print(f"ไม่พร้อม: เปิดโปรเซสทดสอบไม่ได้ (error {kernel32.GetLastError()})")
            return 2
        code = wintypes.DWORD()
        # ตัวลูกปิดตัวเองเมื่อเกิน LIMIT; เผื่ออีก 20 วินาทีแล้วค่อยปิดให้
        if kernel32.WaitForSingleObject(wintypes.HANDLE(process.process), (LIMIT + 20) * 1000):
            kernel32.TerminateProcess(wintypes.HANDLE(process.process), 2)
            return 2
        kernel32.GetExitCodeProcess(wintypes.HANDLE(process.process), ctypes.byref(code))
        return code.value
    finally:
        for fd in outputs:
            os.close(fd)
        for handle in (process.process, process.thread):
            if handle:
                kernel32.CloseHandle(handle)
        user32.CloseDesktop(wintypes.HANDLE(desktop))


def main() -> int:
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(encoding="utf-8", errors="replace")
    if sys.argv[1:] == ["_second"]:  # ตัวที่สองของข้อ "เปิดโปรแกรมซ้ำ"
        from poe_price import app
        rename_instance()
        sys.argv = ["run.py"]
        return app.main()
    if sys.argv[1:2] == ["_run"]:
        return run(sys.argv[3:], reserve_keys=sys.argv[2] == "free")
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("doctor")
    commands.add_parser("run").add_argument("features", nargs="*", metavar="|".join(FEATURES))
    args = parser.parse_args()
    unknown = [n for n in getattr(args, "features", []) if n not in FEATURES]
    if unknown:
        parser.error(f"ไม่รู้จัก {', '.join(unknown)} (มี {', '.join(FEATURES)})")
    problems = doctor()
    for problem in problems:
        print(f"ไม่พร้อม: {problem}")
    if problems:
        return 2
    if args.command == "doctor":
        print("พร้อมลอง")
        return 0
    names = args.features or list(FEATURES)
    return start_hidden(["_run", "game" if game_open() else "free", *names])


if __name__ == "__main__":
    code = main()
    sys.stdout.flush()
    os._exit(code)  # thread ดึงราคา/winrt ที่ค้างอยู่ต้องไม่ถ่วงการปิด
