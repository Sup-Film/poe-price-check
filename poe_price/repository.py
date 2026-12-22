"""PriceRepository — เก็บราคาในหน่วยความจำ + cache + auto-refresh.

หน้าที่:
  - ดึงทุก exchange type พร้อมกัน (concurrent) แล้ว merge เป็น snapshot เดียว
  - เผยแพร่ snapshot แบบ atomic (อ่านระหว่าง refresh ไม่เห็นข้อมูลครึ่ง ๆ กลาง ๆ)
  - auto-refresh ทุก 30 นาทีด้วย background thread
  - ราคาทั้งชุดเป็นของลีกเดียวเสมอ: เปลี่ยนลีก = ล้างราคาทันที, ผลดึงของลีกเก่าที่มาช้าถูกทิ้ง
  - หมวดที่ดึงพลาดใช้ราคารอบก่อนของหมวดนั้นต่อ (ดู PriceSnapshot.failed)
  - ค้นราคาด้วยชื่อไอเทม (normalize ให้อัตโนมัติ)

ใช้ standard library ล้วน: threading + concurrent.futures.
"""

from __future__ import annotations

import threading
import time
from concurrent.futures import ThreadPoolExecutor

from .client import ALL_TYPES, VARIANT_SEP, fetch_type
from .leagues import DEFAULT_LEAGUE
from .matcher import MatchResult, resolve
from .models import PriceEntry, PriceSnapshot

DEFAULT_REFRESH_SECONDS = 30 * 60  # 30 นาที ตามต้นฉบับ


class PriceRepository:
    def __init__(
        self,
        league: str = DEFAULT_LEAGUE,
        timeout: float = 30.0,
        types: tuple[str, ...] | None = None,
    ) -> None:
        self.timeout = timeout
        self.types = types if types is not None else ALL_TYPES
        self._lock = threading.Lock()
        self._league = league
        self._snapshot = PriceSnapshot(prices={}, keys_by_length={}, league=league)
        self._last_good: dict[str, dict[str, PriceEntry]] = {}  # หมวด -> ผลที่ดึงได้ล่าสุดของลีกนี้
        self._started = 0     # ลำดับของการดึงที่เริ่มล่าสุด
        self._published = 0   # ลำดับของการดึงที่เผยแพร่ล่าสุด
        self._timer: threading.Timer | None = None
        self._stopped = False

    # ---- อ่านสถานะ (thread-safe) -------------------------------------------

    @property
    def league(self) -> str:
        with self._lock:
            return self._league

    @league.setter
    def league(self, league: str) -> None:
        """เปลี่ยนลีก = ล้างราคาของลีกเดิมทันที (ยังไม่ดึงใหม่ — เรียก fetch() ต่อเอง)."""
        with self._lock:
            if league == self._league:
                return
            self._league = league
            self._last_good = {}
            self._snapshot = PriceSnapshot(prices={}, keys_by_length={}, league=league)

    @property
    def snapshot(self) -> PriceSnapshot:
        with self._lock:
            return self._snapshot

    @property
    def item_count(self) -> int:
        return self.snapshot.item_count

    # ---- ดึงราคา -----------------------------------------------------------

    def fetch(self) -> PriceSnapshot | None:
        """ดึงทุก type พร้อมกัน, merge, แล้ว publish snapshot ใหม่. คืน snapshot นั้น.

        type ไหน fail จะใช้ราคารอบก่อนของ type นั้นต่อ และอยู่ใน snapshot.failed.
        คืน None = ระหว่างดึงมีการเปลี่ยนลีก หรือการดึงที่เริ่มทีหลังเสร็จไปก่อนแล้ว —
        ผลรอบนี้ถูกทิ้ง ไม่ได้เผยแพร่."""
        with self._lock:
            league = self._league
            self._started += 1
            ticket = self._started

        with ThreadPoolExecutor(max_workers=max(1, len(self.types))) as pool:
            fetched = dict(zip(self.types, pool.map(
                lambda t: self._safe_fetch_type(league, t), self.types)))

        with self._lock:
            if league != self._league or ticket < self._published:
                return None
            self._published = ticket
            # หมวดที่เคยมีราคาแล้วจู่ ๆ ตอบกลับมาว่างเปล่า = ฝั่ง poe.ninja สะดุด นับเป็นดึงไม่ได้
            good = {t: r for t, r in fetched.items() if r or (r is not None and not self._last_good.get(t))}
            failed = tuple(t for t in self.types if t not in good)
            self._last_good.update(good)
            fetched_at = time.time() if len(failed) < len(self.types) else self._snapshot.fetched_at
            self._snapshot = self._merge(league, failed, fetched_at)
            return self._snapshot

    def _merge(self, league: str, failed: tuple[str, ...], fetched_at: float | None) -> PriceSnapshot:
        # ชื่อซ้ำข้ามหมวด: หมวดที่มาก่อนใน self.types ชนะ (exchange มาก่อนยูนีค —
        # ราคา exchange เป็นของชิ้นเดียวกันเป๊ะ ส่วนยูนีคเป็นราคาคร่าว ๆ ตามชื่อ)
        merged: dict[str, PriceEntry] = {}
        variants: dict[str, PriceEntry] = {}
        for exchange_type in self.types:
            for key, entry in self._last_good.get(exchange_type, {}).items():
                (variants if VARIANT_SEP in key else merged).setdefault(key, entry)

        keys_by_length: dict[int, list[str]] = {}
        for key in merged:
            keys_by_length.setdefault(len(key), []).append(key)

        return PriceSnapshot(
            prices=merged,
            keys_by_length=keys_by_length,
            fetched_at=fetched_at,
            variants=variants,
            league=league,
            failed=failed,
        )

    def _safe_fetch_type(self, league: str, exchange_type: str) -> dict[str, PriceEntry] | None:
        try:
            return fetch_type(league, exchange_type, self.timeout)
        except Exception as exc:
            print(f"[PriceRepository] {exc}")
            return None

    # ---- auto-refresh ------------------------------------------------------

    def start_auto_refresh(self, interval: float = DEFAULT_REFRESH_SECONDS) -> PriceSnapshot | None:
        """ดึงทันที 1 ครั้ง (คืนผลแบบเดียวกับ fetch) แล้วตั้งให้ดึงซ้ำทุก ๆ interval วินาทีเบื้องหลัง."""
        try:
            return self.fetch()
        finally:
            self._schedule(interval)

    def _schedule(self, interval: float) -> None:
        with self._lock:
            if self._stopped:
                return
            self._timer = threading.Timer(interval, self._tick, args=(interval,))
            self._timer.daemon = True
            self._timer.start()

    def _tick(self, interval: float) -> None:
        try:
            self.fetch()
        finally:
            self._schedule(interval)

    def stop(self) -> None:
        with self._lock:
            self._stopped = True
            if self._timer is not None:
                self._timer.cancel()
                self._timer = None

    # ---- ค้นราคา -----------------------------------------------------------

    def get(self, name: str) -> PriceEntry | None:
        """ค้นราคาแบบ exact ด้วยชื่อไอเทม (จะ normalize ให้เอง). คืน None ถ้าไม่เจอเป๊ะ.
        ถ้าต้องการให้ทนชื่อเพี้ยน (OCR) ใช้ match() แทน."""
        from .normalizer import normalize

        return self.snapshot.prices.get(normalize(name))

    def match(self, name: str) -> MatchResult:
        """จับคู่ชื่อไอเทมเข้ากับราคาแบบ fuzzy: gem -> exact -> prefix -> fuzzy.
        คืน MatchResult เสมอ (แม้ miss) — ดู .matched(), .entry, .method, .exact."""
        return resolve(self.snapshot, name)

    # ---- context manager ---------------------------------------------------

    def __enter__(self) -> PriceRepository:
        return self

    def __exit__(self, *exc) -> None:
        self.stop()
