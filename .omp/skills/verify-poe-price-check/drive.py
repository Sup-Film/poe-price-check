"""เปิดโปรแกรมจริงบนเดสก์ท็อปซ่อน ใช้งานแบบผู้เล่น เก็บหลักฐาน แล้วปิด.

    py drive.py doctor                    เครื่องนี้พร้อมให้ลองไหม (อ่านอย่างเดียว)
    py drive.py run [ชื่อฟีเจอร์ ...]       ลองฟีเจอร์ที่เลือก (ไม่ใส่ = ทั้งหมด)

ของจริง: ตัวโปรแกรม (Rust, release), overlay, ปุ่มลัด, OCR, ราคาจาก poe.ninja, config บนดิสก์
ของแทน (ผ่าน examples/on_picture.rs): ภาพหน้าจอ, "เกมอยู่หน้าสุด", clipboard, ตำแหน่งเมาส์
ใช้ Python อย่างเดียว ไม่ต้องลงแพ็กเกจ. ออก 0 = ผ่านหมด, 1 = มีข้อที่ไม่ผ่าน, 2 = เครื่องไม่พร้อม.
"""

from __future__ import annotations

import argparse
import ctypes
import itertools
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib
from concurrent.futures import ThreadPoolExecutor
from ctypes import wintypes
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
LOCAL = Path(os.environ["LOCALAPPDATA"])
EVIDENCE = LOCAL / "Temp" / "poe-price-check-evidence"
ICONS = LOCAL / "poe-price-check-verify" / "icons"  # ไม่ต้องโหลดไอคอน 12 MB ใหม่ทุกครั้ง
DESKTOP_PREFIX = "PoePriceCheckVerify-"
MUTEX = "PoePriceCheck_SingleInstance_Mutex_v1"
OVERLAY, LISTENER = "PoE Price Check Overlay", "PoE Price Check Listener"
SETTINGS, HELP = "PoE Price Check — ตั้งค่า", "วิธีใช้งาน — PoE Price Check"
KEYS = {"settings": 1, "quit": 2, "scan": 3, "currency": 4, "icons": 5}  # Hotkey::id ใน src/win/listener.rs
STATUS_HEIGHT = 60  # แถวบนสุดของ overlay เป็นบรรทัดสถานะ ไม่นับเป็นป้ายราคา

BELT = """Item Class: Belts
Rarity: Unique
Headhunter
Heavy Belt
--------
Item Level: 80
"""

THAI_STACK = """ชนิดไอเทม: เงินตรารวมกองได้
ความหายาก: เงินตรา
Exalted Orb ชั้นสูง
--------
ขนาดกอง: 3/20
"""

WM_CLOSE, WM_KEYDOWN, WM_KEYUP, WM_HOTKEY = 0x10, 0x100, 0x101, 0x312
WM_LBUTTONDOWN, WM_LBUTTONUP, WM_CLIPBOARDUPDATE = 0x201, 0x202, 0x31D
VK_RETURN, VK_DOWN = 0x0D, 0x28
HWND_MESSAGE = -3
GENERIC_ALL, CREATE_UNICODE_ENVIRONMENT = 0x10000000, 0x400

user32 = ctypes.WinDLL("user32", use_last_error=True)
gdi32 = ctypes.WinDLL("gdi32")
kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
HWND, HDC, HANDLE, UINT, BOOL = wintypes.HWND, wintypes.HDC, wintypes.HANDLE, wintypes.UINT, wintypes.BOOL
ENUM = ctypes.WINFUNCTYPE(BOOL, HWND, wintypes.LPARAM)


class StartupInfo(ctypes.Structure):
    _fields_ = [("cb", wintypes.DWORD), ("reserved", wintypes.LPWSTR), ("desktop", wintypes.LPWSTR),
                ("title", wintypes.LPWSTR), ("numbers", wintypes.DWORD * 7), ("flags", wintypes.DWORD),
                ("show", wintypes.WORD), ("reserved2_size", wintypes.WORD), ("reserved2", ctypes.c_void_p),
                ("stdin", HANDLE), ("stdout", HANDLE), ("stderr", HANDLE)]


class ProcessInfo(ctypes.Structure):
    _fields_ = [("process", HANDLE), ("thread", HANDLE), ("process_id", wintypes.DWORD),
                ("thread_id", wintypes.DWORD)]


for function, result, arguments in (
    (user32.CreateDesktopW, HANDLE, [wintypes.LPCWSTR, ctypes.c_void_p, ctypes.c_void_p, wintypes.DWORD,
                                     wintypes.DWORD, ctypes.c_void_p]),
    (user32.SetThreadDesktop, BOOL, [HANDLE]),
    (user32.FindWindowExW, HWND, [HWND, HWND, wintypes.LPCWSTR, wintypes.LPCWSTR]),
    (user32.EnumChildWindows, BOOL, [HWND, ENUM, wintypes.LPARAM]),
    (user32.GetWindowTextW, ctypes.c_int, [HWND, wintypes.LPWSTR, ctypes.c_int]),
    (user32.GetWindowRect, BOOL, [HWND, ctypes.POINTER(wintypes.RECT)]),
    (user32.PostMessageW, BOOL, [HWND, UINT, wintypes.WPARAM, wintypes.LPARAM]),
    (user32.PrintWindow, BOOL, [HWND, HDC, UINT]),
    (user32.GetDC, HDC, [HWND]),
    (user32.ReleaseDC, ctypes.c_int, [HWND, HDC]),
    (gdi32.CreateCompatibleDC, HDC, [HDC]),
    (gdi32.CreateCompatibleBitmap, wintypes.HBITMAP, [HDC, ctypes.c_int, ctypes.c_int]),
    (gdi32.SelectObject, wintypes.HGDIOBJ, [HDC, wintypes.HGDIOBJ]),
    (gdi32.GetDIBits, ctypes.c_int, [HDC, wintypes.HBITMAP, UINT, UINT, ctypes.c_void_p, ctypes.c_void_p, UINT]),
    (gdi32.DeleteObject, BOOL, [wintypes.HGDIOBJ]),
    (gdi32.DeleteDC, BOOL, [HDC]),
    (kernel32.OpenMutexW, HANDLE, [wintypes.DWORD, BOOL, wintypes.LPCWSTR]),
    (kernel32.CloseHandle, BOOL, [HANDLE]),
    (kernel32.WaitForSingleObject, wintypes.DWORD, [HANDLE, wintypes.DWORD]),
    (kernel32.GetExitCodeProcess, BOOL, [HANDLE, ctypes.POINTER(wintypes.DWORD)]),
    (kernel32.TerminateProcess, BOOL, [HANDLE, UINT]),
):
    function.restype, function.argtypes = result, arguments


class Failed(Exception):
    pass


# ---- หน้าต่างและภาพ -----------------------------------------------------------

def children(window: int) -> dict[str, int]:
    """ข้อความ -> หน้าต่างลูก (ชิ้นส่วนของหน้า Settings)."""
    found = {}

    def add(child, _):
        text = ctypes.create_unicode_buffer(200)
        user32.GetWindowTextW(child, text, 200)
        found.setdefault(text.value, child)
        return True

    user32.EnumChildWindows(window, ENUM(add), 0)
    return found


def picture_of(window: int) -> tuple[int, int, bytes]:
    """ภาพของหน้าต่างเดียว (กว้าง, สูง, BGRA)."""
    frame = wintypes.RECT()
    user32.GetWindowRect(window, ctypes.byref(frame))
    width, height = frame.right - frame.left, frame.bottom - frame.top
    screen = user32.GetDC(None)
    memory, bitmap = gdi32.CreateCompatibleDC(screen), gdi32.CreateCompatibleBitmap(screen, width, height)
    previous = gdi32.SelectObject(memory, bitmap)
    try:
        user32.PrintWindow(window, memory, 2)  # PW_RENDERFULLCONTENT
        gdi32.SelectObject(memory, previous)
        header = struct.pack("<IiiHHIIiiII", 40, width, -height, 1, 32, 0, 0, 0, 0, 0, 0)
        pixels = ctypes.create_string_buffer(width * height * 4)
        gdi32.GetDIBits(memory, bitmap, 0, height, pixels, ctypes.create_string_buffer(header, 1064), 0)
        return width, height, pixels.raw
    finally:
        gdi32.DeleteObject(bitmap)
        gdi32.DeleteDC(memory)
        user32.ReleaseDC(None, screen)


def write_png(path: Path, width: int, height: int, bgra: bytes) -> None:
    rgb = bytearray(width * height * 3)
    rgb[0::3], rgb[1::3], rgb[2::3] = bgra[2::4], bgra[1::4], bgra[0::4]
    rows = b"".join(b"\0" + rgb[y * width * 3:(y + 1) * width * 3] for y in range(height))

    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
                     + chunk(b"IDAT", zlib.compress(rows, 1)) + chunk(b"IEND", b""))


# ---- โปรแกรมที่กำลังลอง --------------------------------------------------------

class Program:
    """โปรเซสหนึ่งตัวบนเดสก์ท็อปซ่อน."""

    def __init__(self, desktop: str, *command: Path, local: Path = LOCAL) -> None:
        startup = StartupInfo(cb=ctypes.sizeof(StartupInfo), desktop=desktop)
        self._info = ProcessInfo()
        line = ctypes.create_unicode_buffer(subprocess.list2cmdline(map(str, command)))
        # ไม่แก้ os.environ เพราะอีกเลนใช้อยู่
        values = {**os.environ, "LOCALAPPDATA": str(local)}
        environment = ctypes.create_unicode_buffer("".join(f"{k}={v}\0" for k, v in sorted(values.items())))
        if not kernel32.CreateProcessW(None, line, None, None, False, CREATE_UNICODE_ENVIRONMENT, environment, None,
                                       ctypes.byref(startup), ctypes.byref(self._info)):
            raise Failed(f"เปิด {command[0]} ไม่ได้ (error {ctypes.get_last_error()})")

    def exit_code(self) -> int | None:
        """None = ยังไม่จบ."""
        if kernel32.WaitForSingleObject(self._info.process, 0):
            return None
        code = wintypes.DWORD()
        kernel32.GetExitCodeProcess(self._info.process, ctypes.byref(code))
        return code.value

    def stop(self) -> None:
        if self.exit_code() is None:
            kernel32.TerminateProcess(self._info.process, 2)


class Driver:
    """ผู้เล่นหนึ่งคนบนเดสก์ท็อปซ่อนของตัวเอง. `evidence`, `shots` และ `writing` ใช้ร่วมกันทุกเลน."""

    def __init__(self, lane: str, evidence: Path, folder: Path, shots: itertools.count,
                 writing: threading.Lock) -> None:
        self.lane, self.desktop = lane, DESKTOP_PREFIX + lane
        self.evidence, self.folder, self.shots, self.writing = evidence, folder, shots, writing

    def log(self, text: str) -> None:
        line = f"{self.lane:4} | {text}"
        with self.writing, open(self.evidence / "run.log", "a", encoding="utf-8") as file:
            print(line, flush=True)
            file.write(line + "\n")

    # ---- สิ่งที่ผู้เล่นทำ ----

    def look_at(self, image: str) -> None:
        shutil.copy(REPO / "docs" / image, self.folder / "screen.png")
        self.log(f"  จอ: docs/{image}")

    def press(self, key: str) -> None:
        """ส่งสิ่งเดียวกับที่ Windows ส่งเมื่อกดปุ่มลัดจริง."""
        self.log(f"  กดปุ่ม {key}")
        listener = user32.FindWindowExW(HWND_MESSAGE, None, None, LISTENER)
        user32.PostMessageW(listener, WM_HOTKEY, KEYS[key], 0)

    def copy(self, text: str) -> None:
        self.log(f"  Ctrl+C: {text.splitlines()[0]}")
        (self.folder / "clipboard.txt").write_text(text, encoding="utf-8")
        listener = user32.FindWindowExW(HWND_MESSAGE, None, None, LISTENER)
        user32.PostMessageW(listener, WM_CLIPBOARDUPDATE, 0, 0)

    def click(self, text: str) -> None:
        self.log(f"  คลิก {text}")
        control = children(self.window(SETTINGS)).get(text)
        if control is None:
            raise Failed(f"หา {text!r} ในหน้า Settings ไม่เจอ")
        for message in (WM_LBUTTONDOWN, WM_LBUTTONUP):
            user32.PostMessageW(control, message, 1, 5 << 16 | 5)

    def pick(self, field: str, place: int) -> None:
        """กดช่องที่โชว์ค่า `field` แล้วเลือกรายการที่ `place` (นับจาก 1) ในเมนู."""
        self.click(field)
        menu = self.wait(f"เมนูของ {field} เปิด", lambda: user32.FindWindowExW(None, None, "#32768", None), 5)
        for key in [VK_DOWN] * place + [VK_RETURN]:
            user32.PostMessageW(menu, WM_KEYDOWN, key, 0)
            time.sleep(0.05)

    # ---- สิ่งที่ผู้เล่นเห็น ----

    def window(self, title: str) -> int | None:
        return user32.FindWindowExW(None, None, None, title)

    def labels(self) -> bytes:
        """พิกเซลที่ overlay วาดใต้บรรทัดสถานะ; ว่าง = ไม่มีป้าย."""
        overlay = self.window(OVERLAY)
        if not overlay:
            return b""
        width, _, pixels = picture_of(overlay)
        drawn = pixels[STATUS_HEIGHT * width * 4:]
        return b"" if drawn == drawn[-4:] * (len(drawn) // 4) else drawn

    def status(self) -> bool:
        """มีบรรทัดสถานะที่มุมซ้ายบนไหม."""
        width, _, pixels = picture_of(self.window(OVERLAY))
        drawn = pixels[:STATUS_HEIGHT * width * 4]
        return drawn != drawn[-4:] * (len(drawn) // 4)

    def settings_text(self) -> dict[str, int]:
        window = self.window(SETTINGS)
        return children(window) if window else {}

    def file(self, name: str) -> str:
        path = self.folder / name
        return path.read_text(encoding="utf-8") if path.exists() else ""

    # ---- ตรวจและเก็บหลักฐาน ----

    def check(self, ok: bool, text: str) -> None:
        if not ok:
            raise Failed(text)
        self.log(f"  ok {text}")

    def wait(self, what: str, condition, seconds: float, again=None):
        """รอจน `condition` เป็นจริง. `again` = ทำซ้ำทุก 3 วินาทีระหว่างรอ."""
        started = repeated = time.monotonic()
        while not (value := condition()):
            now = time.monotonic()
            if now - started > seconds:
                raise Failed(f"รอ {seconds} วินาทีแล้วไม่เกิด: {what}")
            if again and now - repeated > 3:
                again()
                repeated = now
            time.sleep(0.05)
        self.log(f"  ok {what} ({time.monotonic() - started:.1f} วินาที)")
        return value

    def shot(self, name: str, title: str = OVERLAY) -> None:
        """ภาพของหน้าต่าง; overlay วางทับภาพที่โปรแกรมเห็นให้ด้วย."""
        width, height, pixels = picture_of(self.window(title))
        captured = self.folder / "captured.bmp"
        if title == OVERLAY and captured.exists():
            picture, empty = bytearray(captured.read_bytes()[54:]), pixels[-4:]
            for y in range(height):
                row = pixels[y * width * 4:(y + 1) * width * 4]
                if row != empty * width:
                    for x in range(0, width * 4, 4):
                        if row[x:x + 4] != empty:
                            picture[y * width * 4 + x:y * width * 4 + x + 4] = row[x:x + 4]
            pixels = bytes(picture)
        path = self.evidence / f"{next(self.shots):02}-{name}.png"
        write_png(path, width, height, pixels)
        self.log(f"  ภาพ {path.name}")

    def keep(self, name: str) -> str:
        shutil.copy(self.folder / name, self.evidence / name)
        return self.file(name)


# ---- ฟีเจอร์ (ดู features/*.md) -------------------------------------------------

def scan(d: Driver) -> None:
    d.look_at("divine.png")
    d.press("scan")
    d.wait("ราคาขึ้นบนจอ", d.labels, 15)
    d.check("-> " in d.keep("last_scan.txt"), "last_scan.txt บอกชื่อที่จับคู่ได้")
    d.shot("scan")
    before = d.labels()
    d.press("currency")
    d.wait("หน่วยเงินเปลี่ยน", lambda: d.labels() not in (b"", before), 5)
    d.check(json.loads(d.file("config.json"))["currency"] == "exalted", "config.json จำหน่วยใหม่")
    d.shot("scan-currency")
    d.press("scan")
    d.wait("กดซ้ำแล้วซ่อน", lambda: not d.labels(), 5)


def copy(d: Driver) -> None:
    d.copy(BELT)
    d.wait("ป้ายราคาขึ้นข้างเมาส์", d.labels, 5)
    d.shot("copy")
    shown = d.labels()
    d.copy("ข้อความอื่น\nที่ผู้ใช้ก๊อป\nไม่ใช่ไอเทม")
    time.sleep(1)
    d.check(d.labels() == shown, "ก๊อปข้อความที่ไม่ใช่ไอเทมแล้วป้ายไม่เปลี่ยน")
    d.copy(THAI_STACK)
    d.wait("ก๊อปจากเกมภาษาไทยแล้วป้ายเปลี่ยน", lambda: d.labels() not in (b"", shown), 5)
    d.shot("copy-thai")
    d.wait("ป้ายหายเอง", lambda: not d.labels(), 16)


def icons(d: Driver) -> None:
    d.look_at("bag.png")
    d.press("icons")
    d.wait("ราคาขึ้นในช่อง (ครั้งแรกโหลดไอคอน ~12 MB)", d.labels, 180)
    found = [line for line in d.keep("last_icons.txt").splitlines() if line.startswith("(")]
    d.check(len(found) >= 10, f"จำได้ {len(found)} ชิ้น")
    d.shot("icons")
    time.sleep(7)
    d.check(d.status(), "บรรทัดสถานะอยู่ตราบที่ราคาโชว์อยู่")
    d.press("icons")
    d.wait("กดซ้ำแล้วซ่อน", lambda: not d.labels(), 5)
    d.check(d.status(), "บรรทัดสถานะบอกว่าซ่อนแล้ว")
    d.shot("icons-hidden")
    d.wait("บรรทัดสถานะหายเอง", lambda: not d.status(), 8)
    d.shot("icons-status-gone")


def rumours(d: Driver) -> None:
    d.look_at("rumours.png")
    d.press("scan")
    d.wait("ตารางข่าวลือขึ้น", d.labels, 15)
    d.shot("rumours")
    d.press("scan")
    d.wait("กดซ้ำแล้วซ่อน", lambda: not d.labels(), 5)


def settings(d: Driver) -> None:
    d.look_at("divine.png")
    d.press("settings")
    d.wait("หน้า Settings เปิด", lambda: "บันทึก" in d.settings_text(), 5)
    d.shot("settings", SETTINGS)
    d.click("วิธีใช้งาน")
    d.wait("หน้าวิธีใช้เปิด", lambda: d.window(HELP), 5)
    d.shot("help", HELP)
    user32.PostMessageW(d.window(HELP), WM_CLOSE, 0, 0)
    d.pick("30 วินาที", 2)
    d.wait("เลือกหายเองใน 10 วินาที", lambda: "10 วินาที" in d.settings_text(), 5)
    d.click("Chaos")
    d.shot("settings-edited", SETTINGS)
    d.click("บันทึก")
    d.wait("หน้า Settings ปิด", lambda: not d.window(SETTINGS), 5)
    saved = json.loads(d.keep("config.json"))
    d.check((saved["currency"], saved["auto_hide"]) == ("chaos", 10), "config.json บนดิสก์เปลี่ยนแล้ว")
    d.press("scan")
    d.wait("ราคาขึ้น", d.labels, 15)
    d.wait("ราคาหายเองใน 10 วินาที", lambda: not d.labels(), 12)


def thai(d: Driver) -> None:
    """เกมภาษาไทย: ตั้งใน Settings แล้ว F9 จับชื่อไทยได้ถูกชิ้น."""
    d.press("settings")
    d.wait("หน้า Settings เปิด", lambda: "ไทย" in d.settings_text(), 5)
    d.click("ไทย")
    d.shot("thai-settings", SETTINGS)
    d.click("บันทึก")
    d.wait("หน้า Settings ปิด", lambda: not d.window(SETTINGS), 5)
    d.check(json.loads(d.file("config.json"))["game_language"] == "thai", "config.json จำภาษา")
    d.look_at(str(REPO / "tests" / "thai.png"))
    d.press("scan")
    d.wait("ราคาขึ้นบนจอ", d.labels, 15)
    d.shot("thai")
    report = d.keep("last_scan.txt")
    for name in ("greater exalted orb", "chaos orb", "rune of vitality", "soul core of azcapa"):
        d.check(name in report, f"จับ {name} ได้")
    d.press("scan")
    d.wait("กดซ้ำแล้วซ่อน", lambda: not d.labels(), 5)


FEATURES = {"scan": scan, "thai": thai, "copy": copy, "icons": icons, "rumours": rumours, "settings": settings}


def relaunch(d: Driver, program: Path) -> None:
    """ไฟล์ที่แจกจริง: เปิดซ้ำแล้วตัวแรกเปิดหน้า Settings, ชื่อไฟล์ Settings เปิดหน้าตั้งค่า, log, selftest."""
    local = d.folder / "local"
    data = local / "PoePriceHelper"
    local.mkdir()
    first = Program(d.desktop, program, local=local)
    running = [first]
    try:
        d.wait("ตัวแรกเปิด", lambda: d.window(OVERLAY), 10)
        running.append(Program(d.desktop, program, local=local))
        d.wait("เปิดซ้ำ: ตัวแรกเปิดหน้า Settings ให้", lambda: "บันทึก" in d.settings_text(), 10)
        d.wait("ตัวที่สองปิดตัวเองด้วย 0", lambda: running[1].exit_code() == 0, 5)
        d.press("quit")
        d.wait("Ctrl+Alt+Q ปิดตัวแรก", lambda: first.exit_code() == 0, 5)

        named = d.folder / "Settings - PoE Price Check.exe"
        shutil.copy(program, named)
        running.append(Program(d.desktop, named, local=local))
        d.wait("ไฟล์ Settings เปิดหน้าตั้งค่าเอง", lambda: "บันทึก" in d.settings_text(), 10)
        d.click("ปิดโปรแกรม (Ctrl+Alt+Q)")
        d.wait("ปุ่มปิดโปรแกรมใช้ได้", lambda: running[2].exit_code() == 0, 5)
        d.check((data / "log.old.txt").exists(), "เก็บ log ของรอบก่อนไว้")

        running.append(Program(d.desktop, program, "--selftest", local=local))
        d.wait("--selftest จบ", lambda: running[3].exit_code() is not None, 20)
        # เดสก์ท็อปซ่อนไม่มีภาพให้จับ ผลจึงเป็น FAIL ได้ ข้อนี้ดูแค่ว่าจบเองและบอกผล
        d.check("SELFTEST" in (data / "selftest.txt").read_text(encoding="utf-8"), "selftest.txt บอกผล")
    finally:
        for process in running:
            process.stop()


# ---- run --------------------------------------------------------------------

def doctor() -> list[str]:
    """สิ่งที่ทำให้ลองไม่ได้. ไม่เปลี่ยนอะไรบนเครื่อง."""
    problems = []
    if shutil.which("cargo") is None:
        problems.append("ไม่มี cargo ใน PATH (ลงจาก rustup.rs)")
    mutex = kernel32.OpenMutexW(0x00100000, False, MUTEX)  # SYNCHRONIZE
    if mutex:
        kernel32.CloseHandle(mutex)
        problems.append("ผู้ใช้เปิด PoE Price Check อยู่ ปุ่มลัดจะชนกัน ให้ผู้ใช้ปิดก่อน")
    if user32.FindWindowExW(None, None, "POEWindowClass", None):
        problems.append("ผู้ใช้เปิดเกมอยู่ ปุ่มลัดที่จองจะไปแย่งปุ่มของเกม รอให้ปิดเกมก่อน")
    return problems


def build() -> tuple[Path, Path]:
    """(โปรแกรมที่ใช้ภาพแทนจอ, โปรแกรมตัวแจก)."""
    command = ["cargo", "build", "--release", "--bin", "poe-price-check", "--example", "on_picture",
               "--message-format", "json-render-diagnostics"]
    # priority ต่ำ: ผู้ใช้ทำงานบนเครื่องเดียวกัน
    # CARGO_INCREMENTAL=0: build แบบเดียวกับตัวแจกใน build.bat
    output = subprocess.run(command, cwd=REPO, check=True, stdout=subprocess.PIPE, text=True, encoding="utf-8",
                            env={**os.environ, "CARGO_INCREMENTAL": "0"},
                            creationflags=subprocess.BELOW_NORMAL_PRIORITY_CLASS).stdout
    built = {}
    for message in map(json.loads, output.splitlines()):
        if message.get("executable"):
            built[message["target"]["name"]] = Path(message["executable"])
    return built["on_picture"], built["poe-price-check"]


def run(names: list[str]) -> int:
    on_picture, program = build()
    user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))  # per-monitor v2: ขนาดหน้าต่างเป็นพิกเซลจริง
    # copy รอป้ายหายเอง 15 วินาที จึงแยกไปรอบนอีกเดสก์ท็อป ถ้ามีฟีเจอร์อื่นให้ลองระหว่างนั้น
    others = [name for name in names if name != "copy"]
    split = "copy" in names and any(name in FEATURES for name in others)
    lanes = {"main": others, "copy": ["copy"]} if split else {"main": names}
    desktops = {lane: user32.CreateDesktopW(DESKTOP_PREFIX + lane, None, None, 0, GENERIC_ALL, None) for lane in lanes}
    if not all(desktops.values()):
        print("ไม่พร้อม: สร้างเดสก์ท็อปซ่อนไม่ได้")
        return 2
    evidence = EVIDENCE / time.strftime("%Y%m%d-%H%M%S")
    evidence.mkdir(parents=True)
    shots, writing, main_took_keys = itertools.count(1), threading.Lock(), threading.Event()

    def play(lane: str) -> list[str]:
        try:
            if not user32.SetThreadDesktop(desktops[lane]):
                raise OSError("ย้าย thread ไปเดสก์ท็อปซ่อนไม่ได้")
            if lane == "copy":
                main_took_keys.wait()  # ปุ่มลัดจองได้โปรแกรมเดียวทั้งเครื่อง
            with tempfile.TemporaryDirectory(prefix="ppc-verify-", ignore_cleanup_errors=True) as temp:
                driver = Driver(lane, evidence, Path(temp), shots, writing)
                return play_all(driver, lanes[lane], on_picture, program, main_took_keys)
        finally:
            main_took_keys.set()  # main พังก่อนจองปุ่ม copy ต้องไม่รอค้าง

    with ThreadPoolExecutor(len(lanes)) as pool:
        failures = [name for failed in pool.map(play, lanes) for name in failed]
    result = "ไม่ผ่าน: " + ", ".join(failures) if failures else "ผ่านหมด: " + ", ".join(names)
    print(result)
    with open(evidence / "run.log", "a", encoding="utf-8") as file:
        file.write(result + "\n")
    print(f"หลักฐาน: {evidence}")
    return 1 if failures else 0


def play_all(d: Driver, names: list[str], on_picture: Path, program: Path, took_keys: threading.Event) -> list[str]:
    """ลองทุกฟีเจอร์ของเลนนี้ คืนชื่อที่ไม่ผ่าน. `took_keys` = ตั้งเมื่อโปรแกรมลองจองปุ่มลัดแล้ว."""
    failures = []

    def attempt(name: str, feature) -> bool:
        d.log(f"== {name}")
        try:
            feature()
            return True
        except Failed as error:
            failures.append(name)
            d.log(f"  ไม่ผ่าน {error}")
            if d.window(OVERLAY):
                d.shot(f"{name}-failed")
            return False

    def launch():
        d.look_at("divine.png")
        d.wait("overlay ขึ้น", lambda: d.window(OVERLAY), 10)
        d.press("scan")
        d.wait("ได้ราคาจาก poe.ninja", d.labels, 90, again=lambda: d.press("scan"))
        took_keys.set()  # หน้าต่างขึ้นก่อนจองปุ่ม แต่ราคาขึ้นหลังจองปุ่มแล้วเสมอ
        d.press("scan")
        d.wait("ซ่อนได้", lambda: not d.labels(), 5)

    if "icons" in names and ICONS.exists():
        shutil.copytree(ICONS, d.folder / "icons")
    pictured = [name for name in names if name in FEATURES]
    if pictured:
        app = Program(d.desktop, on_picture, d.folder)
        try:
            if attempt("launch", launch):
                for name in pictured:
                    attempt(name, lambda: FEATURES[name](d))
            d.press("quit")
            attempt("quit", lambda: d.wait("ปิดด้วยรหัส 0", lambda: app.exit_code() == 0, 5))
        finally:
            app.stop()
        if "icons" in names:
            shutil.copytree(d.folder / "icons", ICONS, dirs_exist_ok=True)
    if "relaunch" in names:
        attempt("relaunch", lambda: relaunch(d, program))
    return failures


def main() -> int:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("doctor")
    everything = [*FEATURES, "relaunch"]
    commands.add_parser("run").add_argument("features", nargs="*", metavar="|".join(everything))
    args = parser.parse_args()
    unknown = [name for name in getattr(args, "features", []) if name not in everything]
    if unknown:
        parser.error(f"ไม่รู้จัก {', '.join(unknown)} (มี {', '.join(everything)})")
    problems = doctor()
    for problem in problems:
        print(f"ไม่พร้อม: {problem}")
    if problems:
        return 2
    if args.command == "doctor":
        print("พร้อมลอง")
        return 0
    return run(args.features or everything)


if __name__ == "__main__":
    sys.exit(main())
