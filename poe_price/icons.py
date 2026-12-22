"""โหลดรูปไอคอนไอเทม + เก็บไว้ในเครื่อง + ถอดรหัสรูป/ย่อภาพด้วย Windows (winrt).

ลิงก์รูปมากับข้อมูลราคาของ poe.ninja อยู่แล้ว (PriceEntry.icon). โหลดเฉพาะเมื่อผู้ใช้กดปุ่ม
จำรูปครั้งแรก และจากสองที่นี้เท่านั้น (ดู SECURITY.md):
  assets.poe.ninja   รูปของ currency / omen / rune ฯลฯ
  web.poecdn.com     รูปยูนีค (เซิร์ฟเวอร์รูปของ GGG)

เก็บเป็นพิกเซลที่ย่อแล้วใน %LOCALAPPDATA%\\PoePriceHelper\\icons — รอบถัดไปไม่ต้องโหลดซ้ำ.
"""

from __future__ import annotations

import asyncio
import hashlib
import http.client
import os
import re
import threading
import time
import urllib.error
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from itertools import zip_longest
from urllib.parse import urlsplit

from . import __version__
from .capture import Capture
from .client import open_url
from .icon_match import CELL, COARSE, IconLibrary, IconTemplate

ICON_HOSTS = frozenset({"assets.poe.ninja", "web.poecdn.com"})
_USER_AGENT = f"PoePriceCheck/{__version__} (+https://github.com/nokranger/poe-price-check)"
_MAX_BYTES = 2_000_000  # รูปจริงใหญ่สุดไม่กี่สิบ KB
_WORKERS = 6
# host เงียบ: แต่ละ host เสียอย่างมาก 2 รอบ x _TIMEOUT ต่อ IP ที่ลอง แล้วเลิก และสอง host
# โหลดสลับกันไปพร้อมกัน -> รอรวมราว 10 วินาทีต่อ IP (host ละ 4 IP = 40 วินาที)
_TIMEOUT = 5.0
_HOST_STRIKES = 3       # ต่อไม่ติดติดกันเท่านี้ = เลิกลอง host นั้นในการ load() รอบนี้

_SUFFIX = ".v2.bgra"    # v2: ไฟล์ชื่อแบบเดิมอาจมาจากการโหลดที่ขาดครึ่ง -> ทิ้งแล้วโหลดใหม่
_OLD_FILE = re.compile(r"[0-9a-f]{40}\.bgra(\.tmp)?")
_CACHE_FILE = re.compile(r"[0-9a-f]{40}\.v2\.bgra(\.tmp)?")
_UNWANTED_AGE = 30 * 86400  # รูปที่ไม่มีใครใช้แล้ว เก็บไว้เท่านี้ก่อนลบ
_TMP_AGE = 3600             # .tmp ที่เก่ากว่านี้คือเศษจากการเขียนที่ค้าง


def allowed(url: str) -> bool:
    parts = urlsplit(url)
    return parts.scheme == "https" and parts.netloc in ICON_HOSTS


def download(url: str, timeout: float = _TIMEOUT) -> bytes:
    if not allowed(url):
        raise ValueError(f"ไม่โหลดรูปจาก host นอกรายชื่อ: {url}")
    req = urllib.request.Request(url, headers={"User-Agent": _USER_AGENT})
    with open_url(req, timeout=timeout) as resp:
        data = resp.read(_MAX_BYTES + 1)
        length = resp.headers.get("Content-Length")
    if len(data) > _MAX_BYTES:
        raise ValueError(f"รูปใหญ่ผิดปกติ: {url}")
    # read(n) คืนข้อมูลสั้น ๆ เฉย ๆ เมื่อสายขาดกลางทาง ต้องเทียบความยาวเอง
    if length is not None and len(data) != int(length):
        raise ConnectionError(f"รูปมาไม่ครบ {len(data)}/{length} ไบต์: {url}")
    return data


def cell_shape(width: int, height: int) -> tuple[int, int]:
    """ขนาดรูป -> จำนวนช่องที่ของชิ้นนั้นกิน. รูปยูนีค = 47px ต่อช่อง,
    รูปของอื่น ๆ = ~106px ต่อช่อง (มีตัวแปลกขนาด 80x80 = ช่องเดียว)."""
    unit = 47 if width % 47 <= 1 and height % 47 <= 1 else 106
    return max(1, round(width / unit)), max(1, round(height / unit))


# ---- winrt -----------------------------------------------------------------


async def _open(data: bytes):
    from winrt.windows.graphics.imaging import BitmapDecoder
    from winrt.windows.storage.streams import DataWriter, InMemoryRandomAccessStream

    stream = InMemoryRandomAccessStream()
    writer = DataWriter(stream)
    writer.write_bytes(data)
    await writer.store_async()
    writer.detach_stream()
    stream.seek(0)
    return await BitmapDecoder.create_async(stream)


async def _pixels(decoder, width: int, height: int) -> bytes:
    """พิกเซล BGRA (premultiplied) ที่ย่อ/ขยายเป็นขนาดที่ขอ."""
    from winrt.windows.graphics.imaging import (
        BitmapAlphaMode,
        BitmapInterpolationMode,
        BitmapPixelFormat,
        BitmapTransform,
        ColorManagementMode,
        ExifOrientationMode,
    )

    t = BitmapTransform()
    t.scaled_width, t.scaled_height = width, height
    t.interpolation_mode = BitmapInterpolationMode.FANT
    data = await decoder.get_pixel_data_transformed_async(
        BitmapPixelFormat.BGRA8, BitmapAlphaMode.PREMULTIPLIED, t,
        ExifOrientationMode.IGNORE_EXIF_ORIENTATION, ColorManagementMode.DO_NOT_COLOR_MANAGE,
    )
    return bytes(data.detach_pixel_data())


def resize_capture(cap: Capture, scale: float) -> Capture:
    """ย่อภาพหน้าจอ (ให้หนึ่งช่องในเกม = CELL พิกเซล)."""
    w, h = max(1, round(cap.width * scale)), max(1, round(cap.height * scale))

    async def run() -> bytes:
        return await _pixels(await _open(cap.to_bmp()), w, h)

    return Capture(asyncio.run(run()), w, h)


def decode_icon(data: bytes) -> bytes:
    """ไฟล์รูป (png/webp) -> รูปแบบไฟล์ cache:
    [w ช่อง][h ช่อง] + พิกเซลขนาด CELL ต่อช่อง + พิกเซลขนาด COARSE ต่อช่อง."""

    async def run() -> bytes:
        decoder = await _open(data)
        w, h = cell_shape(decoder.pixel_width, decoder.pixel_height)
        return (bytes((w, h)) + await _pixels(decoder, w * CELL, h * CELL)
                + await _pixels(decoder, w * COARSE, h * COARSE))

    return asyncio.run(run())


# ---- คลังไอคอน --------------------------------------------------------------


class IconStore:
    """คลังไอคอนบนดิสก์ + ในหน่วยความจำ. load() เรียกจาก worker thread."""

    def __init__(self, folder: str, fetch=download, decode=decode_icon) -> None:
        self.folder = folder
        self._fetch = fetch
        self._decode = decode
        self._templates: dict[str, IconTemplate] = {}
        self._library = IconLibrary()
        self._library_urls: list[str] = []
        self.failed = 0  # จำนวนรูปที่ขอใน load() ล่าสุดแต่ไม่ได้มา

    def _path(self, url: str) -> str:
        return os.path.join(self.folder, hashlib.sha1(url.encode()).hexdigest() + _SUFFIX)

    def load(self, urls, on_progress=None) -> IconLibrary:
        """คืนคลังของ urls ที่ขอ. รูปไหนโหลดไม่ได้ข้ามไป (ลองใหม่รอบหน้า).
        on_progress(โหลดสำเร็จแล้ว, ต้องโหลดทั้งหมด)."""
        os.makedirs(self.folder, exist_ok=True)
        self._remove_files(lambda name, age: _OLD_FILE.fullmatch(name) is not None)
        urls = list(dict.fromkeys(urls))
        wanted = [u for u in urls if allowed(u)]
        missing = [u for u in wanted if u not in self._templates and not self._read(u)]
        if missing:
            self._download_all(missing, on_progress)
        found = [u for u in wanted if u in self._templates]
        self.failed = len(urls) - len(found)
        if len(found) == len(wanted):
            self._prune(wanted)
        if found != self._library_urls:  # คลังเดิมเตรียมแม่แบบไว้แล้ว สร้างใหม่เฉพาะเมื่อชุดรูปเปลี่ยน
            self._library = IconLibrary(self._templates[u] for u in found)
            self._library_urls = found
        return self._library

    def _download_all(self, urls: list[str], on_progress) -> None:
        strikes: dict[str, int] = {}  # host -> จำนวนครั้งที่ต่อไม่ติดติดกัน
        lock = threading.Lock()

        def one(url: str) -> bool:
            host = urlsplit(url).netloc
            if strikes.get(host, 0) >= _HOST_STRIKES:
                return False
            try:
                raw = self._fetch(url)
            except Exception as exc:  # รูปเดียวพังไม่ควรล้มทั้งชุด
                print(f"[icons] {url}: {exc!r}")
                # HTTPError (เช่น 404) = host ยังตอบอยู่ ไม่นับ
                if (isinstance(exc, (OSError, http.client.HTTPException))
                        and not isinstance(exc, urllib.error.HTTPError)):
                    with lock:
                        strikes[host] = strikes.get(host, 0) + 1
                else:
                    strikes[host] = 0
                return False
            strikes[host] = 0
            return self._save(url, raw)

        # สลับ host กัน host ที่เงียบจะได้ไม่ทำให้อีก host ต้องรอคิว
        hosts: dict[str, list[str]] = {}
        for url in urls:
            hosts.setdefault(urlsplit(url).netloc, []).append(url)
        order = [u for batch in zip_longest(*hosts.values()) for u in batch if u is not None]
        loaded = 0
        with ThreadPoolExecutor(max_workers=_WORKERS) as pool:
            for n, ok in enumerate(pool.map(one, order), start=1):
                loaded += ok
                if on_progress is not None and (n % 25 == 0 or n == len(order)):
                    on_progress(loaded, len(order))
        for url in urls:
            self._read(url)

    def _prune(self, wanted: list[str]) -> None:
        keep = {os.path.basename(self._path(u)) for u in wanted}

        def stale(name: str, age: float) -> bool:
            if name in keep or not _CACHE_FILE.fullmatch(name):
                return False
            return age > (_TMP_AGE if name.endswith(".tmp") else _UNWANTED_AGE)

        self._remove_files(stale)

    def _remove_files(self, match) -> None:
        """ลบไฟล์ในโฟลเดอร์ cache ที่ match(ชื่อ, อายุเป็นวินาที) เป็นจริง."""
        now = time.time()
        with os.scandir(self.folder) as entries:
            for entry in entries:
                try:
                    if match(entry.name, now - entry.stat().st_mtime):
                        os.remove(entry.path)
                except OSError as exc:  # ไฟล์ถูกจับอยู่ -> ไว้รอบหน้า
                    print(f"[icons] ลบ {entry.name} ไม่ได้: {exc!r}")

    def _read(self, url: str) -> bool:
        try:
            with open(self._path(url), "rb") as f:
                data = f.read()
            w, h = data[0], data[1]
            fine, small = w * h * CELL * CELL * 4, w * h * COARSE * COARSE * 4
            if len(data) != 2 + fine + small:
                return False
            self._templates[url] = IconTemplate(url, w, h, data[2:2 + fine], data[2 + fine:])
            return True
        except (OSError, IndexError, ValueError):
            return False  # ยังไม่มี / ไฟล์ขาด -> โหลดใหม่

    def _save(self, url: str, raw: bytes) -> bool:
        path = self._path(url)
        temp = path + ".tmp"
        try:
            data = self._decode(raw)
            with open(temp, "wb") as f:
                f.write(data)
            os.replace(temp, path)
            return True
        except Exception as exc:  # รูปเดียวพังไม่ควรล้มทั้งชุด
            print(f"[icons] {url}: {exc!r}")
            return False
