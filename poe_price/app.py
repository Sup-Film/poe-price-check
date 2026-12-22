"""ตัวโปรแกรมหลัก — overlay เช็คราคา PoE2 แบบครบวงจร.

ผูกทุกชิ้นเข้าด้วยกัน:
  - PriceRepository  : ดึง/รีเฟรชราคาเบื้องหลัง
  - HotkeyListener   : F9 แสดง/ซ่อนราคา, F7 จำรูปในตาราง, F6 สลับหน่วยเงิน, F8 ตั้งค่า, Ctrl+Alt+Q ออก
  - one-shot scan    : กด F9 = จับภาพ -> OCR -> จับคู่ราคา "ครั้งเดียว" แล้วค้างไว้ (ไม่วน = ไม่กะพริบ)
  - จำรูป (icon_scan)  : กด F7 = จับภาพ -> จำไอคอนในช่อง Ritual/กระเป๋า/stash -> ราคาในแต่ละช่อง
  - Overlay (Tk)     : วาดราคาข้างขวาของแต่ละชิ้น

threading: Tk อยู่ main thread เท่านั้น. hotkey/worker thread สื่อสารกลับ Tk
ผ่าน queue ที่ Tk คอยอ่านด้วย root.after — กัน race และไม่แตะ Tk ข้าม thread.

ความปลอดภัย: โปรแกรมแค่จับ "ภาพหน้าจอ" + อ่าน clipboard หลังผู้เล่นกด Ctrl+C เอง +
คุยกับ poe.ninja ผ่าน HTTPS (และเว็บเทรด GGG เฉพาะเมื่อผู้ใช้เปิดเอง).
ไม่อ่าน/เขียนหน่วยความจำเกม ไม่ยิงคีย์/คลิกเข้าเกม ไม่ดักแพ็กเก็ต. ดู SECURITY.md
"""

from __future__ import annotations

import queue
import threading
import traceback
from dataclasses import dataclass

from .config import AppConfig
from .hotkeys import MOD_ALT, MOD_CONTROL, HotkeyListener, key_name_to_vk
from .overlay import MUTED, PRICE, PRICE_UNSURE, Overlay, OverlayItem

# id ปุ่มลัด
_HK_TOGGLE = 1
_HK_QUIT = 3
_HK_CURRENCY = 4
_HK_SETTINGS = 5
_HK_ICONS = 6
_VK_Q = 0x51
_VK_F8 = 0x77

# ลำดับหน่วยเงินที่สลับด้วยปุ่ม currency
_CURRENCIES = ("divine", "exalted", "chaos")

_POPUP_SECONDS = 15  # ป้าย Ctrl+C หายเองใน
_TINY_CELL = 40        # ช่องแคบกว่านี้ (พิกเซล) ใช้ป้ายเล็กพิเศษ
_DEAR_DIVINE = 1     # ราคาตั้งแต่เท่านี้ (divine) ขึ้นไป ป้ายเป็นสีขาวเด่น

# โปรแกรมอื่นถือ clipboard ค้างแค่ชั่วครู่ — ลองอ่านซ้ำทุก 150ms ไม่เกินเท่านี้
_CLIP_RETRIES = 10


def _is_dear(divine: float | None) -> bool:
    return divine is not None and divine >= _DEAR_DIVINE


# สิ่งที่โชว์อยู่บน overlay มีได้ทีละอย่างเดียว (App._view; None = ไม่ได้โชว์อะไร)


@dataclass
class _ScanView:
    rows: list


@dataclass
class _IconView:
    rows: list
    missing: int  # จำนวนรูปไอคอนที่โหลดไม่ได้


@dataclass
class _PopupView:
    """ป้ายราคาของชิ้นที่ก๊อปล่าสุด (โหมด Ctrl+C)."""

    token: int
    quote: object
    pos: tuple[int, int]
    trade: object = None  # TradePrice | ข้อความสถานะ | None = ไม่ได้ถาม


class App:
    def __init__(self, config: AppConfig, league: str | None = None) -> None:
        """league = ลีกที่ใช้เฉพาะรอบนี้ (--league) ไม่ถูกบันทึกลง config."""
        self.config = config
        from .capture import set_dpi_aware
        from .repository import PriceRepository

        # สำคัญ: ตั้ง DPI aware "ก่อน" สร้าง Tk เสมอ ไม่งั้นบนจอ scale != 100%
        # พิกัด calibration/capture/overlay จะไม่ตรงกัน
        set_dpi_aware()
        self.repo = PriceRepository(league=league or config.league)
        self.overlay = Overlay(alpha=config.window_alpha)
        self.queue: queue.Queue = queue.Queue()
        self._engine = None
        self._hotkeys: HotkeyListener | None = None
        self._running = True
        self._view: _ScanView | _IconView | _PopupView | None = None
        # ลำดับของคำสั่งแสดง/ซ่อนล่าสุด — ผลจาก worker ที่ถือเลขเก่ากว่านี้มาช้าไป ให้ทิ้ง
        self._action = 0
        self._busy = False          # worker สแกน/จำรูปกำลังทำงาน (กันกดซ้อน)
        self._status_text = ""
        self._key_warning = ""      # ปุ่มลัดที่จองไม่ได้ (โชว์ค้างจนกว่าจะแก้)
        self._settings = None       # หน้าต่าง Settings ที่เปิดอยู่
        self._settings_event = None  # สัญญาณจากการเปิดโปรแกรมซ้ำ = ขอเปิดหน้าตั้งค่า
        self._icon_store = None      # IconStore (สร้างตอนกดปุ่มจำรูปครั้งแรก)
        self._leagues: list[str] | None = None  # รายชื่อลีกจาก poe.ninja (None = ยังดึงไม่ได้ -> ใช้ fallback)
        # โหมด Ctrl+C: เลขลำดับ clipboard ล่าสุด (None = ยังไม่เริ่ม -> ไม่ตีราคาของที่ค้างอยู่ก่อนเปิด)
        self._clip_seq: int | None = None
        self._clip_tries = 0
        self._hide_timer = None           # after-id ของการซ่อนอัตโนมัติ (ใช้ร่วมกันทุกโหมด)
        self._trade = None                # TradeClient (สร้างตอนใช้ครั้งแรก)
        # repo.league และ config เปลี่ยนบน Tk thread เท่านั้น — worker ที่เจอว่าลีกจบแล้วส่ง
        # "league_switched" มาทาง queue (ถ้าเขียนเอง จะทับลีกที่ผู้ใช้เพิ่งเลือกได้)

    # ---- lifecycle ---------------------------------------------------------

    def run(self, open_settings: bool = False) -> None:
        self._start_hotkeys()
        # ดึงราคาครั้งแรกแบบ background (ไม่บล็อกหน้าจอ) + บอกสถานะจริงว่าได้/ไม่ได้
        # เดิมดึงแบบบล็อกก่อนเปิดจอ + ขึ้น "พร้อม" เสมอ ทำให้ถ้าดึงพลาดผู้ใช้ไม่รู้ ต้องไปกด refresh เอง
        self._status(f"กำลังดึงราคาครั้งแรก ({self.repo.league})… รอสักครู่")
        self.overlay.root.after(50, self._poll)
        self.overlay.root.after(300, self._poll_clipboard)
        self.overlay.root.after(150, lambda: threading.Thread(target=self._initial_fetch, daemon=True).start())
        if open_settings:
            self.overlay.root.after(400, self._open_settings)
        self.overlay.root.mainloop()

    def _initial_fetch(self) -> None:
        """ดึงราคาครั้งแรก + ตั้ง auto-refresh ทุก 30 นาที."""
        self._fetch_prices(self.repo.start_auto_refresh)

    def _refetch(self) -> None:
        self._fetch_prices(self.repo.fetch)

    def _fetch_prices(self, fetch, switched_from: str | None = None) -> None:
        """เช็คลีก (เติมดรอปดาวน์ + ลีกจบแล้วส่งให้ Tk ย้าย) -> ดึงราคา -> บอกผลจริง.
        switched_from = ลีกเดิม เมื่อ Tk เพิ่งย้ายลีกให้ (ไม่ต้องเช็คซ้ำ).
        ต้องโพสต์สถานะสุดท้ายเสมอ ไม่งั้นจอค้างที่ "กำลังดึงราคา…"."""
        try:
            if switched_from is None:
                switch = self._sync_leagues()
                if switch is not None:
                    self.queue.put(("league_switched", (*switch, fetch)))
                    return  # Tk ย้ายลีกแล้วเริ่มดึงรอบใหม่ให้ — รอบนั้นจะบอกสถานะเอง
            snap = fetch() or self.repo.snapshot
            if snap.fetched_at is None and not snap.failed:
                return  # ผู้ใช้เปลี่ยนลีกระหว่างดึง — การดึงของลีกใหม่จะบอกสถานะเอง
            text = self._fetch_text(snap, switched_from)
        except Exception as exc:
            text = f"ดึงราคาไม่ได้: {exc}"
        self.queue.put(("status", text))

    def _sync_leagues(self) -> tuple[str, str] | None:
        """ดึงรายชื่อลีกไปเติมดรอปดาวน์ + เช็คว่าลีกที่ใช้อยู่จบหรือยัง.
        คืน (ลีกเดิม, ลีกปัจจุบันประเภทเดียวกัน) ถ้าควรย้าย. รันบน background thread;
        พลาดได้ไม่เป็นไร (ใช้ลีกเดิมต่อ)."""
        from .client import fetch_league_index

        try:
            index = fetch_league_index()
            self.queue.put(("leagues", index.names))
            old = self.repo.league
            new = index.successor(old)
        except Exception as exc:
            print(f"[leagues] {exc}")
            return None
        return None if new is None else (old, new)

    def _fetch_text(self, snap, switched_from: str | None) -> str:
        c = self.config
        n = snap.item_count
        if n == 0:
            text = f"ดึงราคาลีก {snap.league} ไม่ได้ (เช็คเน็ต/ชื่อลีก) — กด {c.settings_key} → 'ดึงราคาใหม่ตอนนี้'"
        elif len(snap.failed) == len(self.repo.types):
            text = f"ดึงราคาไม่ได้ (เช็คเน็ต) — ใช้ราคารอบก่อน {n} รายการ (ลีก {snap.league})"
        else:
            text = (f"พร้อม! ได้ราคา {n} รายการ (ลีก {snap.league}) — เปิดกระเป๋า / stash แล้วกด {c.icon_key} · "
                    f"เกมภาษาอังกฤษกด {c.toggle_key} หรือ Ctrl+C ได้ด้วย · {c.settings_key} ตั้งค่า")
            if snap.failed:
                more = "…" if len(snap.failed) > 3 else ""
                text += (f" · ดึงไม่ได้ {len(snap.failed)} หมวด ({', '.join(snap.failed[:3])}{more}) "
                         "ใช้ราคารอบก่อนถ้ามี")
        if switched_from:
            text = f"ลีก {switched_from} จบแล้ว → เปลี่ยนเป็น {snap.league} ให้อัตโนมัติ · {text}"
        return text

    def _start_hotkeys(self) -> None:
        """สร้าง+เริ่ม HotkeyListener จากปุ่มใน config (เรียกซ้ำได้ตอนเปลี่ยนปุ่ม)."""
        if self._hotkeys is not None:
            self._hotkeys.stop()
            self._hotkeys.join(timeout=1.5)  # รอให้ตัวเก่าปล่อยปุ่มก่อน กันชนกับปุ่มเดิม
        c = self.config
        # ลงทะเบียน "ทางออกฉุกเฉิน" (เปิด Settings, ออก = Ctrl+Alt+Q) ก่อนเสมอ —
        # ถ้าปุ่มอื่นใน config ชนปุ่ม Settings ตัวที่ลงก่อนจะชนะ -> ยังเปิด Settings ไปแก้ได้
        self._hotkeys = HotkeyListener({
            _HK_SETTINGS: (0, key_name_to_vk(c.settings_key, _VK_F8),
                           lambda: self.queue.put(("settings", None))),
            _HK_QUIT: (MOD_CONTROL | MOD_ALT, _VK_Q, lambda: self.queue.put(("quit", None))),
            _HK_TOGGLE: (0, key_name_to_vk(c.toggle_key, 0x78),
                         lambda: self.queue.put(("toggle", None))),
            _HK_CURRENCY: (0, key_name_to_vk(c.currency_key, 0x75),
                           lambda: self.queue.put(("currency", None))),
            _HK_ICONS: (0, key_name_to_vk(c.icon_key, 0x76),
                        lambda: self.queue.put(("icons", None))),
        })
        self._hotkeys.start()
        self._key_warning = ""
        # ถ้าจองปุ่มไหนไม่ได้ (โปรแกรมอื่นจองไว้) เตือนผู้ใช้ แทนที่จะเงียบแล้วปุ่มตาย
        self.overlay.root.after(900, self._warn_failed_hotkeys)

    def _warn_failed_hotkeys(self) -> None:
        hk = self._hotkeys
        if hk is None or not hk.wait_ready(0):
            return
        names = {
            _HK_TOGGLE: self.config.toggle_key, _HK_CURRENCY: self.config.currency_key,
            _HK_ICONS: self.config.icon_key, _HK_SETTINGS: self.config.settings_key,
            _HK_QUIT: "Ctrl+Alt+Q",
        }
        bad = [names.get(i, str(i)) for i in sorted(hk.failed)]
        if bad:
            self._key_warning = ("ปุ่มลัดถูกโปรแกรมอื่นใช้อยู่: " + ", ".join(bad)
                                 + " — เปิดไฟล์ Settings ในโฟลเดอร์โปรแกรม แล้วเปลี่ยนปุ่ม")
            self._status(self._status_text)

    def stop(self) -> None:
        self._running = False
        self.repo.stop()
        if self._hotkeys:
            self._hotkeys.stop()
            # รอให้ thread ปุ่มลัด "ถอนทะเบียนปุ่ม (UnregisterHotKey)" ให้เสร็จก่อน —
            # ไม่งั้นปุ่ม global อาจค้างถูกจองไว้ ทำให้เปิดรอบหน้าจองปุ่มไม่ได้/ปิดไม่ได้
            self._hotkeys.join(timeout=1.5)
        self.overlay.destroy()

    # ---- queue pump (รันบน Tk thread) -------------------------------------

    def _poll(self) -> None:
        # ต้องตั้งรอบถัดไปเสมอ: ปุ่มลัดทุกปุ่ม (รวมปุ่มออก) ผ่าน loop นี้ — loop ตาย = ปิดโปรแกรมไม่ได้
        try:
            if _settings_requested(self._settings_event):
                self.queue.put(("settings", None))
            while self._running:
                try:
                    action, payload = self.queue.get_nowait()
                except queue.Empty:
                    break
                try:
                    self._handle(action, payload)
                except Exception as exc:
                    traceback.print_exc()
                    self._status(f"เกิดข้อผิดพลาด: {exc}")
        finally:
            if self._running:
                self.overlay.root.after(50, self._poll)

    def _handle(self, action: str, payload) -> None:
        if action == "toggle":
            self._toggle()
        elif action == "icons":
            self._toggle_icons()
        elif action == "currency":
            self._cycle_currency()
        elif action == "settings":
            self._open_settings()
        elif action == "quit":
            self.stop()
        elif action == "show":
            token, rows = payload
            if token == self._action:
                self._show(_ScanView(rows))
        elif action == "show_icons":
            token, grids, rows, missing = payload
            if token == self._action:
                self._show_icons(grids, rows, missing)
        elif action == "status":
            self._status(payload)
        elif action == "leagues":
            self._leagues = payload
        elif action == "trade":
            token, result = payload
            if isinstance(self._view, _PopupView) and self._view.token == token:
                self._view.trade = result
                self._render_view()
        elif action == "league_switched":
            self._switch_league(*payload)

    def _switch_league(self, old: str, new: str, fetch) -> None:
        """ย้ายจากลีกที่จบแล้ว แล้วเริ่มดึงราคารอบที่ worker หยุดไว้ (fetch) ต่อ."""
        moved = self.repo.league == old  # ไม่ใช่ = ผู้ใช้เลือกลีกอื่นไปแล้วระหว่างนั้น ห้ามทับ
        if moved:
            self.repo.league = new
            self._hide()  # ราคาที่โชว์อยู่เป็นของลีกเก่า
            if self.config.league == old:  # --league ใช้เฉพาะรอบนี้ ไม่แตะ config
                self.config.league = new
                self._save_config()
        # ไม่ได้ย้ายก็ต้องดึงต่อ: ถ้าเป็นการดึงครั้งแรก fetch คือตัวที่ตั้ง auto-refresh ด้วย
        threading.Thread(target=self._fetch_prices, args=(fetch, old if moved else None),
                         daemon=True).start()

    def _save_config(self) -> None:
        try:
            self.config.save()
        except OSError as exc:
            print(f"[config] {exc!r}")
            self._status(f"บันทึกการตั้งค่าไม่ได้: {exc}")

    # ---- สิ่งที่โชว์อยู่ ------------------------------------------------------

    def _next_action(self) -> int:
        self._action += 1
        return self._action

    def _show(self, view) -> None:
        self._view = view
        self._render_view()

    def _hide(self) -> None:
        self._cancel_hide()
        self._next_action()  # ผลสแกนที่ยังไม่กลับมาก็ไม่ต้องโชว์แล้ว
        self._view = None
        self.overlay.clear()

    def _render_view(self) -> None:
        """วาด + เริ่มนับเวลาซ่อนใหม่ (วาดใหม่ทุกครั้ง เช่น F6 สลับหน่วย = นับใหม่)."""
        seconds = self.config.auto_hide  # 0 = ไม่ซ่อนเอง
        if isinstance(self._view, _PopupView):
            self._render_popup(self._view)
            seconds = _POPUP_SECONDS  # ป้ายไม่ควรค้างบังจอตอนเล่น — ไม่ขึ้นกับ auto_hide ของ F9/F7
        elif isinstance(self._view, _IconView):
            self._render_icons(self._view)
        elif isinstance(self._view, _ScanView):
            self._render_rows(self._view.rows)
        self._cancel_hide()
        if self._view is not None and seconds > 0:
            self._hide_timer = self.overlay.root.after(seconds * 1000, self._hide)

    def _cancel_hide(self) -> None:
        if self._hide_timer is not None:
            self.overlay.root.after_cancel(self._hide_timer)
            self._hide_timer = None

    def _hide_hint(self) -> str:
        """ข้อความต่อท้ายปุ่มซ่อนในบรรทัดสถานะ."""
        return f" (หายเองใน {self.config.auto_hide} วิ)" if self.config.auto_hide > 0 else ""

    def _follow_game(self) -> tuple[int, int, int, int]:
        """ย้าย overlay ไปจอที่เกมอยู่ (ตามขนาดจอปัจจุบันด้วย). คืนพื้นที่ของจอนั้น."""
        from .capture import foreground_monitor_rect

        monitor = foreground_monitor_rect()
        self.overlay.move_to(monitor)
        return monitor

    # ---- actions -----------------------------------------------------------

    def _toggle(self) -> None:
        # toggle one-shot: โชว์อยู่ -> ซ่อน. ไม่งั้น -> สแกนทั้งจอ "ครั้งเดียว" แล้วค้างไว้ (ไม่วน = ไม่กะพริบ)
        if self._view is not None:
            self._hide()
            self._status(f"ซ่อนแล้ว ({self.config.currency}) — {self.config.toggle_key} แสดงราคา")
            return
        if self._busy:
            self._status("งานก่อนหน้ายังไม่เสร็จ (กำลังอ่าน/โหลดรูป) — รอสักครู่แล้วกดใหม่")
            return
        monitor = self._follow_game()
        self._status("กำลังอ่าน…")
        self._busy = True
        threading.Thread(target=self._scan_once, args=(self._next_action(), monitor),
                         daemon=True).start()

    def _toggle_icons(self) -> None:
        """ปุ่มจำรูป: โชว์ผลจำรูปอยู่ -> ซ่อน. ไม่งั้นจำรูปใหม่หนึ่งครั้ง."""
        if self._busy:
            self._status("งานก่อนหน้ายังไม่เสร็จ (กำลังอ่าน/โหลดรูป) — รอสักครู่แล้วกดใหม่")
            return
        showing_icons = isinstance(self._view, _IconView)
        # ล้างป้ายเดิมก่อนเสมอ ไม่งั้นป้ายของเราเองจะติดไปในภาพที่จับ
        self._hide()
        if showing_icons:
            self._status(f"ซ่อนแล้ว ({self.config.currency}) — {self.config.icon_key} จำรูปใหม่")
            return
        monitor = self._follow_game()
        self._status("กำลังจำรูป…")
        self._busy = True
        token = self._next_action()
        # รอให้จอวาดใหม่โดยไม่มีป้ายเดิมก่อนค่อยจับภาพ
        self.overlay.root.after(80, lambda: threading.Thread(
            target=self._icon_scan_once, args=(token, monitor), daemon=True).start())

    def _cycle_currency(self) -> None:
        cur = self.config.currency if self.config.currency in _CURRENCIES else "divine"
        self.config.currency = _CURRENCIES[(_CURRENCIES.index(cur) + 1) % len(_CURRENCIES)]
        self._render_view()  # วาดใหม่จากผลเดิม ไม่ต้องสแกนใหม่
        self._status(f"หน่วยเงิน: {self.config.currency} — {self.config.currency_key} สลับ")
        self._save_config()

    # ---- settings ----------------------------------------------------------

    def _open_settings(self) -> None:
        from .settings import open_settings

        if self._settings is not None and self._settings.winfo_exists():
            self._settings.lift()
            self._settings.focus_force()
            return
        self._settings = open_settings(
            self.overlay.root, self.config, self._apply_settings,
            self._refresh_now, lambda: self.queue.put(("quit", None)), leagues=self._leagues)

    def _apply_settings(self, new: dict) -> None:
        """new = เฉพาะค่าที่ผู้ใช้เปลี่ยนในฟอร์ม. ใช้ค่าใหม่ก่อนแล้วค่อยบันทึก —
        บันทึกไม่ได้ก็ยังใช้ค่าใหม่ได้ในรอบนี้."""
        c = self.config
        for name, value in new.items():
            setattr(c, name, value)

        self.overlay.set_alpha(c.window_alpha)
        if {"toggle_key", "currency_key", "icon_key", "settings_key"} & new.keys():
            self._start_hotkeys()  # ลงทะเบียนปุ่มใหม่
        if "league" in new:
            self.repo.league = c.league
            self._hide()  # ราคาที่โชว์อยู่เป็นของลีกเก่า
            self._refresh_now()
        elif self._view is not None:
            self._render_view()  # อัปเดตหน่วยเงินที่อาจเปลี่ยน
        else:
            self._status(f"บันทึกการตั้งค่าแล้ว ({c.currency})")
        self._save_config()

    def _refresh_now(self) -> None:
        """ดึงราคาใหม่จาก poe.ninja ทันที (ไม่ต้องรอรอบ 30 นาที). เรียกจากปุ่มใน Settings."""
        self._status(f"กำลังดึงราคาลีก {self.repo.league} ใหม่…")
        threading.Thread(target=self._refetch, daemon=True).start()

    # ---- โหมด Ctrl+C (รันบน Tk thread) -------------------------------------

    def _poll_clipboard(self) -> None:
        """เช็คเลขลำดับ clipboard ทุก 150ms (ถูกมาก ไม่ต้องเปิด clipboard). เปลี่ยน = มีการก๊อปอะไรมา
        — อ่านเฉพาะตอนเกมอยู่หน้าสุด ของที่ก๊อปจากโปรแกรมอื่นข้ามไปเลยไม่เปิดดู."""
        try:
            if self.config.clipboard_mode:
                from .capture import game_in_foreground
                from .clipboard import clipboard_sequence

                seq = clipboard_sequence()
                previous = self._clip_seq
                self._clip_seq = seq          # ครั้งแรก: ของที่ค้างใน clipboard ก่อนเปิดโหมด ไม่ต้องตีราคา
                if previous is not None and seq != previous:
                    if (not game_in_foreground() or self._on_clipboard()
                            or self._clip_tries >= _CLIP_RETRIES):
                        self._clip_tries = 0
                    else:
                        self._clip_tries += 1
                        self._clip_seq = previous  # ยังอ่านไม่ได้ -> รอบหน้าลองใหม่
            else:
                self._clip_seq = None
        except Exception as exc:  # พังแล้วต้องไม่หยุดวน
            print(f"[clipboard] {exc!r}")
        if self._running:
            self.overlay.root.after(150, self._poll_clipboard)

    def _on_clipboard(self) -> bool:
        """อ่าน clipboard แล้วขึ้นป้ายราคาถ้าเป็นไอเทม. คืน False = โปรแกรมอื่นถือ clipboard อยู่."""
        import tkinter as tk

        from .clip_price import ClipQuote, quote_item
        from .clipboard import cursor_pos
        from .item_text import SEPARATOR, looks_like_item, parse_item_text

        try:
            text = self.overlay.root.clipboard_get()
        except tk.TclError as exc:
            # "cannot be opened" = ถูกล็อกอยู่; ข้อความอื่น = clipboard ไม่ใช่ข้อความ (รูป/ไฟล์)
            return "cannot be opened" not in str(exc)
        item = parse_item_text(text)
        if item is None:  # ไม่ใช่ไอเทมที่อ่านได้ -> ทิ้งทันที ไม่เก็บ ไม่ log
            if f"\n{SEPARATOR}" in text.replace("\r", "") and not looks_like_item(text):
                self._status(f"Ctrl+C ใช้ได้เฉพาะเกมภาษาอังกฤษ — เปิดกระเป๋า / stash แล้วกด {self.config.icon_key} แทน")
            return True
        snap = self.repo.snapshot
        if snap.item_count == 0:
            quote = ClipQuote(item.name, None, note="ยังดึงราคาไม่เสร็จ")
        else:
            quote = quote_item(snap, item)
        left, top, _, _ = self._follow_game()
        x, y = cursor_pos()
        view = _PopupView(self._next_action(), quote, (x - left, y - top))
        if quote.trade and self.config.trade_enabled and snap.item_count:
            from .trade import TradeClient

            if self._trade is None:
                self._trade = TradeClient()
            view.trade = "กำลังถามราคาเทรด…"
        self._show(view)
        if view.trade is not None:
            threading.Thread(target=self._trade_worker, args=(view.token, item, snap),
                             daemon=True).start()
        return True

    def _render_popup(self, view: _PopupView) -> None:
        from .clip_price import divine_to, fmt_price
        from .trade import TradePrice

        q = view.quote
        unit = self.config.currency
        lines = []  # (ข้อความ, หน่วย, สี, ป้ายนำหน้า, เด่นไหม) บรรทัดละอัน
        total = q.total(unit)
        if total is not None:
            lines.append((fmt_price(total), unit, PRICE, f"{q.title} · ninja", _is_dear(q.total("divine"))))
            if q.note:
                lines.append((q.note, None, MUTED, None, False))
        else:
            lines.append((q.note or "?", None, MUTED, q.title, False))
        trade = view.trade
        if isinstance(trade, TradePrice):
            label = f"เทรด · กลาง {trade.count} ชิ้นถูกสุด (ขาย {trade.total})"
            value = divine_to(unit, trade.divine_value, self.repo.snapshot)
            if value is None:  # ไม่มีอัตราแลก -> โชว์เป็น divine ตามที่ได้มา
                value, unit = trade.divine_value, "divine"
            lines.append((fmt_price(value), unit, PRICE, label, _is_dear(trade.divine_value)))
        elif trade:
            lines.append((str(trade), None, MUTED, "เทรด ·", False))

        x = max(8, min(view.pos[0] + 24, self.overlay.width - 520))
        y = max(20, min(view.pos[1], self.overlay.height - 32 * len(lines)))
        self.overlay.render([
            OverlayItem(x, y + 32 * i, text, unit=line_unit, color=color, label=label, strong=strong)
            for i, (text, line_unit, color, label, strong) in enumerate(lines)])
        self._status(f"Ctrl+C: {q.title} — {self.config.toggle_key} ซ่อน")

    def _trade_wanted(self, token: int) -> bool:
        """ป้ายของชิ้นนี้ยังโชว์อยู่ไหม — ไม่แล้วก็ไม่ต้องเปลืองโควตาของ GGG."""
        view = self._view
        return isinstance(view, _PopupView) and view.token == token and self.config.trade_enabled

    def _trade_worker(self, token: int, item, snap) -> None:
        """ถามราคาเทรด GGG บน background thread — ห้ามให้ exception หลุด (ป้ายจะค้าง "กำลังถาม…")."""
        from .trade import TradeError

        try:
            price = self._trade.price_unique(self.repo.league, item.name, item.base_type,
                                             item.corrupted, snap, lambda: self._trade_wanted(token))
            result = price if price is not None else "ไม่มีคนขายแบบซื้อได้ทันที"
        except TradeError as exc:
            result = str(exc)
        except Exception as exc:
            result = f"ถามราคาเทรดพลาด: {exc!r}"
        self.queue.put(("trade", (token, result)))

    # ---- worker (รันบน background thread) ----------------------------------

    def _scan_once(self, token: int = 0, monitor=None) -> None:
        """สแกนทั้งจอ "ครั้งเดียว" แล้วส่งผลกลับ Tk thread. ไม่วนลูป ไม่ล้างจอซ้ำ = ไม่กะพริบ."""
        try:
            from .capture import capture_screen
            from .scan import scan_lines

            if self._engine is None:
                from .ocr import create_default_engine

                self._engine = create_default_engine()
            rows = scan_lines(self.repo, self._engine.recognize(capture_screen(monitor)))
            self._dump_debug(rows)
            self.queue.put(("show", (token, rows)))
        except Exception as exc:
            self.queue.put(("status", f"สแกนพลาด: {exc}"))
        finally:
            self._busy = False

    def _icon_scan_once(self, token: int = 0, monitor=None) -> None:
        """จำรูปทั้งจอครั้งเดียว. ครั้งแรกสุดต้องโหลดรูปไอคอนก่อน (~12 MB, เก็บไว้ในเครื่อง)."""
        try:
            import os

            from .capture import capture_screen, foreground_window_rect
            from .config import data_dir
            from .icon_scan import icon_index, scan_icons
            from .icons import IconStore

            index = icon_index(self.repo.snapshot)
            if not index:
                raise RuntimeError("ยังไม่มีราคา — รอดึงราคาให้เสร็จก่อน")
            if self._icon_store is None:
                self._icon_store = IconStore(os.path.join(data_dir(), "icons"))
            library = self._icon_store.load(index, lambda done, total: self.queue.put(
                ("status", f"กำลังโหลดรูปไอคอน {done}/{total} (โหลดครั้งแรกครั้งเดียว)…")))
            if len(library) == 0:
                raise RuntimeError("โหลดรูปไอคอนไม่ได้ — เช็คเน็ต แล้วกดใหม่")
            screen = capture_screen(monitor)
            window = foreground_window_rect()
            if window is not None and monitor is not None:  # พิกัดจอรวม -> พิกัดในภาพที่จับ
                window = (window[0] - monitor[0], window[1] - monitor[1], *window[2:])
            grids, rows = scan_icons(screen, library, index, window)
            self._dump_icons(grids, rows)
            self.queue.put(("show_icons", (token, grids, rows, self._icon_store.failed)))
        except Exception as exc:
            self.queue.put(("status", f"จำรูปไม่ได้: {exc}"))
            print(f"[icons] {exc!r}")
        finally:
            self._busy = False

    def _dump_icons(self, grids: int, rows) -> None:
        """เขียนผลจำรูปล่าสุดลง last_icons.txt (เขียนทับ) — ไว้ดูว่าช่องไหนจำเป็นอะไร."""
        try:
            import os

            from .config import data_dir

            lines = [f"({r.x:.0f},{r.y:.0f})  {r.score:.3f}  {' / '.join(r.names)}" for r in rows]
            with open(os.path.join(data_dir(), "last_icons.txt"), "w", encoding="utf-8") as f:
                f.write(f"เจอ {grids} ตาราง จำได้ {len(rows)} ชิ้น:\n\n" + "\n".join(lines) + "\n")
        except OSError:
            pass

    def _dump_debug(self, rows) -> None:
        """เขียนผลสแกนล่าสุดลง last_scan.txt (เขียนทับทุกครั้ง) — ไว้ดูว่า OCR อ่านอะไร
        และ match อะไร เวลาราคาบางตัวไม่ขึ้น. อยู่ที่ %LOCALAPPDATA%\\PoePriceHelper\\last_scan.txt
        บรรทัดที่ไม่ใช่ไอเทม (อาจเป็นแชตบนจอ) เขียนเฉพาะเมื่อผู้ใช้ตั้ง show_unmatched เอง."""
        try:
            import os

            from .config import data_dir

            lines = []
            hidden = 0
            for r in rows:
                if r.matched:
                    ex = r.result.entry.value("exalted")
                    val = "no-market" if ex is None else f"{ex:.4g}ex"
                    tag = f"-> {r.result.key} [{r.result.method}] {val}"
                elif r.result.is_gem:
                    tag = "-> gem unknown (?)"
                elif self.config.show_unmatched:
                    tag = "-> MISS"
                else:
                    hidden += 1
                    continue
                lines.append(f"{r.line.text!r}  {tag}")
            if hidden:
                lines.append(f"(อีก {hidden} บรรทัดไม่ใช่ไอเทม — ตั้ง \"show_unmatched\": true ใน config.json เพื่อเขียนด้วย)")
            with open(os.path.join(data_dir(), "last_scan.txt"), "w", encoding="utf-8") as f:
                f.write(f"OCR อ่านได้ {len(rows)} บรรทัด:\n\n" + "\n".join(lines) + "\n")
        except OSError:
            pass

    # ---- rendering (Tk thread) ---------------------------------------------

    @staticmethod
    def _missing_text(missing: int) -> str:
        return f" · รูปไอคอนโหลดไม่ได้ {missing} รูป ราคาอาจไม่ครบ" if missing else ""

    def _show_icons(self, grids: int, rows, missing: int) -> None:
        if not rows:
            self._status(("ไม่เจอตารางช่องของ — เปิดหน้าต่าง Ritual / กระเป๋า / stash แล้วกดใหม่" if not grids
                          else "จำของในช่องไม่ได้เลย — เลื่อนเมาส์ออกจากไอเทมแล้วกดใหม่ หรือใช้ Ctrl+C")
                         + self._missing_text(missing))
            return
        self._show(_IconView(rows, missing))

    def _render_icons(self, view: _IconView) -> None:
        """ราคาต่อชิ้น มุมล่างซ้ายของแต่ละช่อง. ลงท้าย + = รูปนี้เป็นได้หลายอย่าง ราคาอย่างน้อยเท่านี้."""
        from .icon_scan import fmt_compact

        items = []
        unsure = False
        for r in view.rows:
            price = r.price(self.config.currency)
            # ช่องของ stash แบบ 24x24 แคบกว่าป้ายปกติ: เหลือแต่ตัวเลข (หน่วยบอกไว้เหนือตารางแล้ว)
            tiny = r.w < _TINY_CELL
            x, y = (r.x + 2, r.y + r.h - 5) if tiny else (r.x + 4, r.y + r.h - 10)
            if price is None:
                items.append(OverlayItem(x, y, "?", color=MUTED, compact=True, tiny=tiny))
                continue
            value, sure = price
            unsure = unsure or not sure
            text = fmt_compact(value) + ("" if sure else "+")
            items.append(OverlayItem(x, y, text.lstrip("0") if tiny else text, compact=True, tiny=tiny,
                                     unit=None if tiny else self.config.currency,
                                     color=PRICE if sure else PRICE_UNSURE,
                                     strong=_is_dear((r.price("divine") or (None,))[0])))
        c = self.config
        # บอกหน่วย + ปุ่มสลับ ติดกับตารางเลย — ข้อความมุมซ้ายบนอยู่ไกลสายตาจนไม่มีใครเห็น
        # อยู่เหนือขอบตาราง ไม่ใช่เหนือของชิ้นแรกที่มีราคา ไม่งั้นทับของแถวบน
        left, top = min((r.grid for r in view.rows), key=lambda at: at[1])
        items.append(OverlayItem(min(left + 12, self.overlay.width - 340), max(16, top - 18), f"{c.currency} ต่อ 1 ชิ้น · {c.currency_key} เปลี่ยนหน่วย",
                                 unit=c.currency))
        self.overlay.render(items)
        hint = " · + = อาจแพงกว่านี้ กด Ctrl+C ดูตัวจริง" if unsure else ""
        self._status(f"จำได้ {len(view.rows)} ชิ้น (ราคาต่อชิ้น, {c.currency}){hint} — {c.icon_key} ซ่อน{self._hide_hint()} · "
                     f"{c.currency_key} หน่วยเงิน{self._missing_text(view.missing)}")

    def _render_rows(self, rows) -> None:
        unit = self.config.currency
        self.overlay.render(self._rows_to_items(rows, unit))
        rumours = self._find_rumours(rows)
        if rumours:
            top = min(line.bbox[1] for _, line in rumours)
            right = max(line.bbox[0] + line.bbox[2] for _, line in rumours)
            self.overlay.draw_rumour_panel([r for r, _ in rumours], right + 40, top)
        priced = sum(1 for r in rows if r.total(unit) is not None)
        extra = f" · ข่าวลือ {len(rumours)}" if rumours else ""
        if not priced and not rumours:
            self._status(f"ไม่เจอชื่อไอเทมภาษาอังกฤษบนจอ — เปิดกระเป๋า / stash แล้วกด {self.config.icon_key} แทน (ใช้ได้ทุกภาษา)")
            return
        self._status(f"เจอ {priced} ราคา ({unit}){extra} — {self.config.toggle_key} ซ่อน{self._hide_hint()} · "
                     f"{self.config.currency_key} หน่วยเงิน")

    def _find_rumours(self, rows):
        """หาข่าวลือ Expedition จากบรรทัด OCR. คืน list ของ (Rumour, OcrLine) ไม่ซ้ำชื่อ.
        จับเฉพาะช่วง "Island Rumours".."Requires" (กัน false positive จากหัวหน้าต่าง/
        หน้าเช็คราคา). เรียงตามตำแหน่งบนลงล่างก่อน เพื่อหาขอบเขตให้ถูก."""
        from .expedition import find_in_lines

        ordered = sorted(rows, key=lambda r: r.line.center_y)
        matches = find_in_lines([r.line.text for r in ordered], [r.line.bbox for r in ordered])
        return [(rumour, ordered[i].line) for i, rumour in matches]

    def _rows_to_items(self, rows, unit) -> list[OverlayItem]:
        """แปลงผลสแกนเป็นป้ายราคา — วาด "ข้างขวาของแต่ละชิ้น" (ใช้ได้ทั้ง list และ grid)."""
        from .clip_price import fmt_price
        from .specials import match_special

        items: list[OverlayItem] = []
        for r in rows:
            bx, by, bw, bh = r.line.bbox
            x = bx + bw + 8       # ชิดขวาของชื่อชิ้นนั้น
            y = by + bh / 2
            # ของพิเศษ/มุกปั่น ๆ (เช่น Random Currency -> กระจก, Unique -> Mageblood)
            # เช็คก่อนราคาปกติ เพราะชื่อพวกนี้ไม่มีใน poe.ninja อยู่แล้ว
            special = match_special(r.line.text)
            if special is not None:
                items.append(OverlayItem(x, y, special.text, unit=special.icon,
                                         color=special.color))
                continue
            if r.matched:
                value = r.total(unit)
                if value is None:
                    items.append(OverlayItem(x, y, "?", color=MUTED))
                    continue
                # อ่านจำนวนไม่ออก (None) -> ราคานี้เป็นราคาต่อชิ้น นำหน้าด้วย "?x"
                qty = "?x " if r.quantity is None else f"{r.quantity}x " if r.quantity > 1 else ""
                # text = ตัวเลขล้วน, unit = ไว้ให้ overlay เลือกไอคอน (ไม่โชว์เป็นตัวอักษร)
                items.append(OverlayItem(x, y, f"{qty}{fmt_price(value)}", unit=unit,
                                         strong=_is_dear(r.total("divine"))))
            elif r.result.is_gem or r.result.method == "ambiguous":
                items.append(OverlayItem(x, y, "?", color=MUTED))
        return items

    # ---- ui helper ---------------------------------------------------------

    def _status(self, text: str) -> None:
        self._status_text = text
        self.overlay.show_status(text, self._key_warning)


_MUTEX_NAME = "PoePriceCheck_SingleInstance_Mutex_v1"
_ERROR_ALREADY_EXISTS = 183
_SETTINGS_EVENT_NAME = "PoePriceCheck_OpenSettings_Event_v1"


def _acquire_single_instance():
    """จองชื่อ mutex ของ Windows. คืน handle ถ้าเป็นอินสแตนซ์แรก; คืน None ถ้ามี
    โปรแกรมเปิดอยู่แล้ว. ป้องกันเปิดซ้อน — ซึ่งทำให้ตัวที่ 2+ จองปุ่มลัด (รวม Ctrl+Alt+Q)
    ไม่ได้เลย แล้วกลายเป็นปิดไม่ได้ ต้องไปฆ่าใน Task Manager."""
    import ctypes

    kernel32 = ctypes.windll.kernel32
    handle = kernel32.CreateMutexW(None, False, _MUTEX_NAME)
    if not handle:
        return True  # จอง mutex ไม่ได้ด้วยเหตุผลแปลก ๆ -> อย่าบล็อก ปล่อยให้รันต่อ
    if kernel32.GetLastError() == _ERROR_ALREADY_EXISTS:
        return None
    return handle


def _is_settings_exe(path: str) -> bool:
    """ในชุดแจกมี .exe สองไฟล์ที่เป็นโปรแกรมเดียวกัน ต่างแค่ชื่อ: ไฟล์ที่ชื่อขึ้นต้นด้วย
    "Settings" = เปิดหน้าตั้งค่า (ถ้าโปรแกรมยังไม่เปิดก็เปิดให้ด้วย) — คลิกไฟล์ไหนก่อนก็ได้."""
    import os

    return os.path.basename(path).lower().startswith("settings")


def _create_settings_event():
    """ตัวที่เปิดอยู่สร้างสัญญาณ (named event) ไว้ให้ตัวที่เปิดซ้ำสะกิด. None = สร้างไม่ได้."""
    import ctypes

    create = ctypes.windll.kernel32.CreateEventW
    create.restype = ctypes.c_void_p
    return create(None, False, False, _SETTINGS_EVENT_NAME)  # auto-reset: อ่านแล้วดับเอง


def _settings_requested(event) -> bool:
    if not event:
        return False
    import ctypes

    return ctypes.windll.kernel32.WaitForSingleObject(ctypes.c_void_p(event), 0) == 0


def _ask_running_app_for_settings() -> bool:
    """บอกตัวที่เปิดอยู่ให้เปิดหน้าตั้งค่า — ทางเข้าที่ไม่ต้องพึ่งปุ่มลัด (F8 ชนกับเกมได้).
    คืน False ถ้าตัวที่เปิดอยู่เป็นเวอร์ชันเก่าที่ไม่มีสัญญาณนี้."""
    import ctypes

    kernel32 = ctypes.windll.kernel32
    kernel32.OpenEventW.restype = ctypes.c_void_p
    event = kernel32.OpenEventW(0x0002, False, _SETTINGS_EVENT_NAME)  # EVENT_MODIFY_STATE
    if not event:
        return False
    # ผู้ใช้เพิ่งคลิกเรา เราจึงมีสิทธิ์โฟกัส -> ยกสิทธิ์ให้ตัวเดิมดึงหน้าตั้งค่าขึ้นหน้าได้
    ctypes.windll.user32.AllowSetForegroundWindow(-1)
    ok = bool(kernel32.SetEvent(ctypes.c_void_p(event)))
    kernel32.CloseHandle(ctypes.c_void_p(event))
    return ok


def _warn_already_running() -> None:
    import ctypes

    ctypes.windll.user32.MessageBoxW(
        None,
        "PoE Price Check กำลังเปิดอยู่แล้ว\n\n"
        "ปิดตัวเดิมก่อน แล้วค่อยเปิดใหม่ — กด Ctrl+Alt+Q "
        "หรือกด F8 เพื่อเข้าตั้งค่าแล้วปิดโปรแกรม",
        "PoE Price Check",
        0x40,  # MB_ICONINFORMATION
    )


def _warn_startup_failed(log_path: str | None) -> None:
    import ctypes

    where = (f"รายละเอียดอยู่ในไฟล์:\n{log_path}\n\nส่งไฟล์นี้ให้ผู้พัฒนาได้เลย"
             if log_path else "รายละเอียดอยู่ในหน้าต่าง console")
    ctypes.windll.user32.MessageBoxW(
        None,
        f"PoE Price Check เปิดไม่สำเร็จ\n\n{where}",
        "PoE Price Check",
        0x10,  # MB_ICONERROR
    )


class _LogFile:
    """ไฟล์ log ที่เขียนไม่ได้ (ดิสก์เต็ม) ก็ไม่ทำให้ print() ใน worker พังตาม."""

    def __init__(self, file) -> None:
        self._file = file

    def write(self, text: str) -> int:
        try:
            return self._file.write(text)
        except OSError:
            return len(text)

    def flush(self) -> None:
        try:
            self._file.flush()
        except OSError:
            pass


def main() -> int:
    import argparse
    import os
    import sys

    # กันเปิดซ้อน: ถ้ามีตัวเปิดอยู่แล้ว ให้ตัวนั้นเปิดหน้าตั้งค่า แล้วออก (อย่าเปิดตัวที่ 2
    # ที่จองปุ่มลัดไม่ได้ -> ปิดไม่ได้ -> ค้างใน Task Manager). ถือ handle ไว้ทั้งโปรเซส.
    # ต้องเช็คก่อนเปิด log ไม่งั้นตัวที่ 2 ล้าง log ของตัวที่กำลังรันอยู่
    selftest = "--selftest" in sys.argv[1:]
    _mutex = None if selftest else _acquire_single_instance()
    if _mutex is None and not selftest:
        if not _ask_running_app_for_settings():
            _warn_already_running()
        return 0

    # โหมด --windowed (ไม่มี console) ทำให้ sys.stdout/stderr เป็น None -> print() จะพัง
    # จึง redirect ไปไฟล์ log แทน (อยู่ที่ %LOCALAPPDATA%\PoePriceHelper\log.txt) เผื่อ debug.
    # buffering=1 (เขียนทีละบรรทัด): ไม่งั้นถ้าโปรแกรมพัง/ถูกฆ่า log จะว่างเปล่า ไม่เหลือเบาะแส
    log_path = None
    if sys.stdout is None or sys.stderr is None:
        try:
            from .config import data_dir
            log_path = os.path.join(data_dir(), "selftest.txt" if selftest else "log.txt")
            if not selftest and os.path.exists(log_path):  # เก็บ log รอบก่อนไว้ เผื่อเปิดใหม่หลังพัง
                os.replace(log_path, os.path.join(data_dir(), "log.old.txt"))
            logf = _LogFile(open(log_path, "w", encoding="utf-8", buffering=1))
        except Exception:
            log_path = None
            logf = open(os.devnull, "w")
        if sys.stdout is None:
            sys.stdout = logf
        if sys.stderr is None:
            sys.stderr = logf

    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8")
        except (AttributeError, ValueError):
            pass

    parser = argparse.ArgumentParser(prog="poe_price.app", description="PoE2 price overlay")
    parser.add_argument("--league", help="ระบุชื่อลีกเฉพาะรอบนี้ (ไม่บันทึกลง config)")
    parser.add_argument("--selftest", action="store_true",
                        help="ทดสอบ capture+OCR ครั้งเดียวแล้วออก (เช็คว่า winrt ใช้ได้ โดยเฉพาะในไฟล์ .exe)")
    parser.add_argument("--settings", action="store_true", help="เปิดพร้อมหน้าตั้งค่า")
    args = parser.parse_args()

    if args.selftest:
        from .capture import capture_screen, set_dpi_aware
        from .ocr import create_default_engine
        set_dpi_aware()
        try:
            res = create_default_engine().recognize(capture_screen())
            print(f"SELFTEST OK: OCR อ่านได้ {len(res.lines)} บรรทัด")
            return 0
        except Exception as exc:
            print(f"SELFTEST FAIL: {exc}")
            return 1

    exit_code = 0
    try:
        config = AppConfig.load()
        print(f"league={args.league or config.league}  (สแกนทั้งจอ)")
        print(f"เปิด overlay — {config.toggle_key} แสดง/ซ่อน · {config.currency_key} หน่วยเงิน · "
              f"{config.settings_key} ตั้งค่า · Ctrl+Alt+Q ออก")
        app = App(config, league=args.league)
        app._settings_event = _create_settings_event()
        app.run(open_settings=args.settings or _is_settings_exe(sys.executable))
    except Exception:
        # .exe แบบ --windowed ไม่มีหน้าต่าง cmd ให้เห็น error — ถ้าไม่เด้งบอก ผู้ใช้จะเห็นแค่
        # "กดเปิดแล้วไม่มีอะไรขึ้น" แล้วไม่มีใครรู้ว่าพังเพราะอะไร
        traceback.print_exc()
        _warn_startup_failed(log_path)
        exit_code = 1

    # การันตีปิดสนิท: หลัง mainloop จบ บังคับจบโปรเซสทันที กัน native thread (message
    # loop ของปุ่มลัด ฯลฯ) ค้างจน .exe ไม่ยอมหายไปจาก Task Manager
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.flush()
        except Exception:
            pass
    os._exit(exit_code)
    return exit_code


if __name__ == "__main__":
    raise SystemExit(main())
