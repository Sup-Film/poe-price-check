"""เทสต์พฤติกรรมของ App (queue pump, สิ่งที่โชว์บนจอ, worker) — จอ/Tk/เน็ตเป็นของปลอมทั้งหมด."""

import itertools
import os
import sys
import tkinter as tk
import unittest
from types import SimpleNamespace
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from poe_price import app, capture, clipboard, repository
from poe_price.client import PriceFetchError
from poe_price.config import AppConfig
from poe_price.leagues import League, LeagueIndex
from poe_price.models import PriceEntry
from poe_price.ocr.base import OcrLine, OcrResult, OcrWord
from poe_price.repository import PriceRepository
from poe_price.scan import scan_lines

DIVINE = {"divine orb": PriceEntry(1.0, 300.0, 25.0)}
ITEM = "Item Class: Stackable Currency\nRarity: Currency\nDivine Orb\n--------\nStack Size: 2/10\n"


class FakeRoot:
    def __init__(self):
        self.now = 0
        self.jobs = {}  # id -> (เวลาครบกำหนด, ms, ฟังก์ชัน)
        self._ids = itertools.count(1)
        self.clip = ITEM

    def after(self, ms, fn):
        job = next(self._ids)
        self.jobs[job] = (self.now + ms, ms, fn)
        return job

    def after_cancel(self, job):
        self.jobs.pop(job, None)

    def advance(self, seconds):
        """เดินนาฬิกา แล้วเรียกงานที่ครบเวลา."""
        self.now += seconds * 1000
        for job, (due, _, fn) in sorted(self.jobs.items()):
            if due <= self.now and self.jobs.pop(job, None):
                fn()

    def clipboard_get(self):
        if isinstance(self.clip, Exception):
            raise self.clip
        return self.clip


class FakeOverlay:
    def __init__(self, **_kw):
        self.root = FakeRoot()
        self.items = []
        self.status = ""
        self.move_to((0, 0, 1920, 1080))

    def show_status(self, text, warning=""):
        self.status = f"{text}\n{warning}"

    def move_to(self, rect):
        self.rect = rect
        self.width, self.height = rect[2:]

    def render(self, items):
        self.items = items

    def clear(self):
        self.items = []

    def set_alpha(self, _alpha):
        pass

    def destroy(self):
        pass

    @property
    def texts(self):
        return [i.text for i in self.items]


def scan_rows(repo, *names):
    lines = tuple(OcrLine(n, (OcrWord(n, 100, 40 * i, 200, 20),)) for i, n in enumerate(names))
    return scan_lines(repo, OcrResult(lines))


class AppCase(unittest.TestCase):
    def setUp(self):
        self.monitor = (0, 0, 1920, 1080)
        self.in_game = True
        self.threads = []
        for patch in (
            mock.patch.object(app, "Overlay", FakeOverlay),
            mock.patch.object(capture, "set_dpi_aware", lambda: None),
            mock.patch.object(capture, "foreground_monitor_rect", lambda: self.monitor),
            mock.patch.object(capture, "game_in_foreground", lambda: self.in_game),
            mock.patch.object(clipboard, "cursor_pos", lambda: self.cursor),
            mock.patch.object(app, "threading", SimpleNamespace(Thread=self._thread)),
            mock.patch.object(AppConfig, "save", lambda _self: None),
            mock.patch.object(repository, "fetch_type", lambda league, t, timeout: DIVINE),
            mock.patch("builtins.print"),
            mock.patch.object(app.traceback, "print_exc"),
        ):
            patch.start()
            self.addCleanup(patch.stop)
        self.cursor = (500, 500)
        self.app = app.App(AppConfig(league="L"))
        self.app.repo = PriceRepository("L", types=("Currency", "Runes"))
        self.app.repo.fetch()
        self.overlay = self.app.overlay

    def _thread(self, target, args=(), daemon=None):
        self.threads.append((target, args))
        return SimpleNamespace(start=lambda: None)

    def post(self, *messages):
        for message in messages:
            self.app.queue.put(message)
        self.app._poll()

    def show_scan(self):
        self.app._toggle()
        token = self.threads[-1][1][0]
        self.post(("show", (token, scan_rows(self.app.repo, "Divine Orb"))), ("idle", None))


class TestPoll(AppCase):
    def test_failing_handler_does_not_stop_later_messages_or_the_loop(self):
        with mock.patch.object(self.app, "_cycle_currency", side_effect=RuntimeError("boom")):
            self.post(("currency", None), ("status", "ยังอยู่"))
        self.assertIn("ยังอยู่", self.overlay.status)
        self.assertEqual([ms for _, ms, fn in self.overlay.root.jobs.values() if fn == self.app._poll], [50])

    def test_quit_works_after_config_cannot_be_saved(self):
        with mock.patch.object(AppConfig, "save", side_effect=PermissionError("locked")):
            self.post(("currency", None))
        self.assertIn("บันทึกการตั้งค่าไม่ได้", self.overlay.status)
        self.post(("quit", None))
        self.assertFalse(self.app._running)


class TestView(AppCase):
    def test_scan_result_is_dropped_after_hide(self):
        self.app._toggle()
        token = self.threads[-1][1][0]
        self.app._on_clipboard()   # Ctrl+C ระหว่างรอผลสแกน
        self.app._toggle()         # ซ่อนป้าย
        self.post(("show", (token, scan_rows(self.app.repo, "Divine Orb"))))
        self.assertEqual(self.overlay.items, [])

    def test_scan_result_does_not_replace_newer_popup(self):
        self.app._toggle()
        token = self.threads[-1][1][0]
        self.app._on_clipboard()
        self.post(("show", (token, scan_rows(self.app.repo, "Divine Orb"))))
        self.assertIn("ninja", self.overlay.items[0].label)

    def test_old_popup_timer_does_not_clear_newer_scan(self):
        self.app._on_clipboard()
        self.app._toggle()   # ซ่อนป้าย
        self.show_scan()
        self.overlay.root.advance(16)
        self.assertEqual(self.overlay.texts, ["1"])

    def test_late_trade_reply_does_not_replace_icon_prices(self):
        self.app._on_clipboard()
        token = self.app._view.token
        row = SimpleNamespace(x=10, y=10, w=52, h=52, grid=(10, 10), price=lambda unit: (7.0, True))
        action = self.app._next_action()
        self.post(("show_icons", (action, 1, [row], 0)), ("trade", (token, "ช้าไป")))
        self.assertEqual(self.overlay.texts[0], "7")

    def test_small_cells_get_number_only_labels(self):
        rows = [SimpleNamespace(x=17, y=126, w=w, h=w, grid=(17, 126), price=lambda unit: (0.25, True)) for w in (26, 52)]
        self.app._show(app._IconView(rows, 0))
        small, normal = self.overlay.items[:2]
        self.assertEqual((small.text, small.unit, small.tiny), (".25", None, True))
        self.assertEqual((normal.text, normal.unit, normal.tiny), ("0.25", self.app.config.currency, False))

    def test_busy_key_press_says_why_nothing_happens(self):
        self.app._toggle()
        for press in (self.app._toggle, self.app._toggle_icons):
            self.overlay.status = ""
            press()
            self.assertIn("ยังไม่เสร็จ", self.overlay.status)
        self.assertEqual(len(self.threads), 1)

    def test_missing_icons_are_reported(self):
        self.post(("show_icons", (self.app._next_action(), 1, [], 12)))
        self.assertIn("โหลดไม่ได้ 12 รูป", self.overlay.status)

    def test_unknown_quantity_shows_per_item_price(self):
        self.app._show(app._ScanView(scan_rows(self.app.repo, "nx Divine Orb")))
        self.assertEqual(self.overlay.texts, ["?x 1"])

    def test_name_that_fits_several_items_is_marked_unsure(self):
        two = {"omen of sinistral erasure": PriceEntry(0.1, 30.0), "omen of sinistral annulment": PriceEntry(5.0, 1500.0)}
        with mock.patch.object(repository, "fetch_type", lambda *_a: two):
            self.app.repo.fetch()
        self.app._show(app._ScanView(scan_rows(self.app.repo, "Omen of Sinistral")))
        self.assertEqual(self.overlay.texts, ["?"])

    def test_hotkey_warning_survives_later_status(self):
        self.app._hotkeys = SimpleNamespace(wait_ready=lambda _t: True, failed={app._HK_TOGGLE})
        self.app._warn_failed_hotkeys()
        self.post(("status", "พร้อม!"))
        self.assertIn("พร้อม!", self.overlay.status)
        self.assertIn("ถูกโปรแกรมอื่นใช้อยู่: F9", self.overlay.status)

    def test_unit_hint_does_not_cover_items_above_the_first_priced_one(self):
        row = SimpleNamespace(x=1270, y=694, w=52, h=52, grid=(1270, 588), price=lambda unit: (300.0, True))
        self.app._show(app._IconView([row], 0))
        hint = next(i for i in self.overlay.items if "ต่อ 1 ชิ้น" in i.text)
        self.assertLess(hint.y, 588)

    def test_player_is_sent_to_icon_mode_when_names_cannot_be_read(self):
        self.app._show(app._ScanView(scan_rows(self.app.repo, "คลังเก็บของ")))
        self.assertIn("กด F7", self.overlay.status)
        self.overlay.status = ""
        self.overlay.root.clip = "ประเภทไอเทม: เข็มขัด\r\nความหายาก: ยูนีค\r\n--------\r\nต้องการ: 55"
        self.app._on_clipboard()
        self.assertIn("กด F7", self.overlay.status)
        self.overlay.status = ""
        self.overlay.root.clip = "ข้อความแชตธรรมดา"
        self.app._on_clipboard()
        self.assertEqual(self.overlay.status, "")


class TestAutoHide(AppCase):
    def test_prices_disappear_after_the_set_time(self):
        row = SimpleNamespace(x=10, y=10, w=52, h=52, grid=(10, 10), price=lambda unit: (7.0, True))
        for view in (app._ScanView(scan_rows(self.app.repo, "Divine Orb")), app._IconView([row], 0)):
            with self.subTest(view=type(view).__name__):
                self.app._show(view)
                self.assertIn("หายเองใน 30 วิ", self.overlay.status)
                self.overlay.root.advance(29)
                self.assertTrue(self.overlay.items)
                self.overlay.root.advance(1)
                self.assertEqual((self.overlay.items, self.app._view), ([], None))

    def test_zero_keeps_prices_until_the_key_is_pressed(self):
        self.app.config.auto_hide = 0
        self.show_scan()
        self.overlay.root.advance(3600)
        self.assertEqual(self.overlay.texts, ["1"])
        self.app._toggle()
        self.assertEqual(self.overlay.items, [])

    def test_changing_currency_restarts_the_countdown(self):
        self.app.config.auto_hide = 10
        self.show_scan()
        self.overlay.root.advance(9)
        self.app._cycle_currency()
        self.overlay.root.advance(9)
        self.assertTrue(self.overlay.items)
        self.overlay.root.advance(1)
        self.assertEqual(self.overlay.items, [])

    def test_popup_always_disappears_even_when_auto_hide_is_off(self):
        self.app.config.auto_hide = 0
        self.app._on_clipboard()
        self.overlay.root.advance(14)
        self.assertTrue(self.overlay.items)
        self.overlay.root.advance(1)
        self.assertEqual(self.overlay.items, [])

    def test_relaunch_signal_opens_settings(self):
        with mock.patch.object(app, "_settings_requested", side_effect=[True, False]), \
                mock.patch.object(self.app, "_open_settings") as opened:
            self.app._poll()
            self.app._poll()
        opened.assert_called_once_with()


class TestPopup(AppCase):
    def test_popup_is_relative_to_the_game_monitor(self):
        self.monitor, self.cursor = (-1920, 0, 1920, 1080), (-900, 500)
        self.app._on_clipboard()
        self.assertEqual(self.overlay.rect, self.monitor)
        self.assertEqual((self.overlay.items[0].x, self.overlay.items[0].y), (1044, 500))

    def test_every_line_stays_on_screen_at_the_bottom_edge(self):
        self.cursor = (1900, 1079)
        self.app._on_clipboard()
        self.app._view.trade = "กำลังถาม"
        self.app._render_view()
        self.assertEqual(len(self.overlay.items), 2)
        self.assertLess(max(i.y for i in self.overlay.items), 1080)

    def test_trade_price_without_rate_is_shown_in_divine(self):
        from poe_price.trade import TradePrice

        self.app._on_clipboard()
        self.app.config.currency = "exalted"
        self.app.repo.league = "ไม่มีราคา"
        price = mock.Mock(spec=TradePrice, divine_value=2.0, count=1, total=1)
        self.post(("trade", (self.app._view.token, price)))
        self.assertEqual((self.overlay.items[-1].text, self.overlay.items[-1].unit), ("2", "divine"))

    def test_trade_is_no_longer_wanted_once_another_item_is_copied(self):
        self.app.config.trade_enabled = True
        self.app._on_clipboard()
        token = self.app._view.token
        self.assertTrue(self.app._trade_wanted(token))
        self.app._on_clipboard()
        self.assertFalse(self.app._trade_wanted(token))


class TestClipboard(AppCase):
    def poll(self, seq):
        with mock.patch.object(clipboard, "clipboard_sequence", lambda: seq):
            self.app._poll_clipboard()

    def test_busy_clipboard_is_retried(self):
        self.poll(1)
        self.overlay.root.clip = tk.TclError("clipboard cannot be opened, another application grabbed it")
        self.poll(2)
        self.assertIsNone(self.app._view)
        self.overlay.root.clip = ITEM
        self.poll(2)
        self.assertEqual(self.overlay.texts, ["2"])

    def test_text_copied_outside_the_game_is_never_read(self):
        self.poll(1)
        self.in_game = False
        with mock.patch.object(self.overlay.root, "clipboard_get") as read:
            self.poll(2)
            self.in_game = True   # สลับกลับเข้าเกมโดยไม่ได้ก๊อปใหม่
            self.poll(2)
        read.assert_not_called()
        self.poll(3)              # ก๊อปในเกมหลังจากนั้นยังใช้ได้ปกติ
        self.assertEqual(self.overlay.texts, ["2"])

    def test_leaving_the_game_stops_the_retry(self):
        self.poll(1)
        self.overlay.root.clip = tk.TclError("clipboard cannot be opened, another application grabbed it")
        self.poll(2)
        self.in_game = False
        with mock.patch.object(self.overlay.root, "clipboard_get") as read:
            self.poll(2)
        read.assert_not_called()

    def test_retry_gives_up_and_non_text_is_read_once(self):
        busy = tk.TclError("clipboard cannot be opened, another application grabbed it")
        not_text = tk.TclError('CLIPBOARD selection doesn\'t exist or form "STRING" not defined')
        for error, most in ((busy, app._CLIP_RETRIES + 1), (not_text, 1)):
            self.app._clip_seq = None
            self.poll(1)
            with mock.patch.object(self.overlay.root, "clipboard_get", side_effect=error) as read:
                for _ in range(50):
                    self.poll(2)
            self.assertEqual(read.call_count, most)


class TestFetchStatus(AppCase):
    def fetch(self, fetch_type, ended=None):
        index = LeagueIndex((League("L", False), League("New", False)),
                            (League(ended, False),) if ended else ())
        with mock.patch("poe_price.client.fetch_league_index", lambda: index), \
                mock.patch.object(repository, "fetch_type", fetch_type):
            started = len(self.threads)
            self.app._refetch()
            self.post()
            self.run_threads(started)
        return self.overlay.status

    def run_threads(self, start):
        """ทำงานของ thread ที่ App เริ่มตั้งแต่ลำดับ start จนไม่มีเพิ่ม."""
        while start < len(self.threads):
            target, args = self.threads[start]
            target(*args)
            self.post()
            start += 1

    @staticmethod
    def _fail(league, t, timeout):
        raise PriceFetchError(f"{t}: down")

    def test_failed_refresh_says_so_and_keeps_prices(self):
        status = self.fetch(self._fail)
        self.assertIn("ดึงราคาไม่ได้", status)
        self.assertNotIn("พร้อม", status)
        self.assertEqual(self.app.repo.item_count, 1)

    def test_partial_failure_names_the_category(self):
        def fetch_type(league, t, timeout):
            return self._fail(league, t, timeout) if t == "Runes" else DIVINE
        self.assertIn("ดึงไม่ได้ 1 หมวด (Runes)", self.fetch(fetch_type))

    def test_new_league_that_cannot_be_fetched_has_no_prices(self):
        self.app._apply_settings({"league": "New"})
        status = self.fetch(self._fail)
        self.assertIn("ดึงราคาลีก New ไม่ได้", status)
        self.assertIsNone(self.app.repo.get("Divine Orb"))

    def test_league_the_user_picks_while_the_old_one_ends_is_kept(self):
        class Index(LeagueIndex):
            def successor(_self, league):  # ผู้ใช้กดบันทึกหลังโปรแกรมอ่านลีกไปแล้ว ก่อนย้ายลีก
                if self.app.repo.league == "Old":
                    self.app._apply_settings({"league": "New"})
                return super().successor(league)

        index = Index((League("L", False), League("New", False)), (League("Old", False),))
        self.app.config.league = self.app.repo.league = "Old"
        with mock.patch("poe_price.client.fetch_league_index", lambda: index):
            self.app._refetch()
            self.post()
            self.run_threads(0)
        self.assertEqual((self.app.config.league, self.app.repo.league, self.app.repo.snapshot.league,
                          self.app.repo.item_count), ("New", "New", "New", 1))

    def test_auto_refresh_still_starts_when_the_first_fetch_finds_an_ended_league(self):
        index = LeagueIndex((League("L", False), League("New", False)), (League("Old", False),))
        for picked, want in ((None, "L"), ("New", "New")):
            with self.subTest(picked=picked), \
                    mock.patch("poe_price.client.fetch_league_index", lambda: index), \
                    mock.patch.object(self.app.repo, "_schedule") as schedule:
                self.app.config.league = self.app.repo.league = "Old"
                started = len(self.threads)
                self.app._initial_fetch()
                if picked:
                    self.app._apply_settings({"league": picked})
                self.post()
                self.run_threads(started)
                schedule.assert_called_once()
                self.assertEqual((self.app.repo.league, self.app.repo.item_count), (want, 1))
                self.assertIn("พร้อม", self.overlay.status)

    def test_ended_session_league_moves_without_touching_the_saved_one(self):
        self.app.repo.league = "Old"
        self.app.config.league = "New"
        self.fetch(lambda *_a: DIVINE, ended="Old")
        self.assertEqual((self.app.repo.league, self.app.config.league), ("L", "New"))

    def test_ended_league_switches_and_hides_old_prices(self):
        self.show_scan()
        self.app.config.league = self.app.repo.league = "Old"
        status = self.fetch(lambda *_a: DIVINE, ended="Old")
        self.assertIn("ลีก Old จบแล้ว", status)
        self.assertEqual((self.app.config.league, self.overlay.items), ("L", []))


class TestSettings(AppCase):
    def test_only_changed_values_are_applied(self):
        self.app.config.currency = "chaos"   # กด F6 ระหว่างที่ฟอร์มเปิดอยู่
        self.app._apply_settings({"window_alpha": 100})
        self.assertEqual((self.app.config.currency, self.app.config.window_alpha), ("chaos", 100))

    def test_new_league_applies_even_when_config_cannot_be_saved(self):
        with mock.patch.object(AppConfig, "save", side_effect=PermissionError("locked")):
            self.app._apply_settings({"league": "New"})
        self.assertEqual(self.app.repo.league, "New")
        self.assertEqual(self.threads[-1][0], self.app._refetch)

    def test_second_press_raises_the_open_window(self):
        window = mock.Mock(winfo_exists=lambda: True)
        with mock.patch("poe_price.settings.open_settings", return_value=window) as opened:
            self.app._open_settings()
            self.app._open_settings()
        self.assertEqual(opened.call_count, 1)
        window.lift.assert_called_once_with()

    def test_league_override_is_not_saved(self):
        overridden = app.App(AppConfig(league="L"), league="Standard")
        self.assertEqual((overridden.repo.league, overridden.config.league), ("Standard", "L"))


class TestWorkers(AppCase):
    def test_workers_release_busy_when_they_fail(self):
        with mock.patch.object(capture, "capture_screen", side_effect=OSError("x")), \
                mock.patch("poe_price.icon_scan.icon_index", side_effect=OSError("x")):
            self.app._engine = object()
            for worker in (self.app._scan_once, self.app._icon_scan_once):
                self.app._busy = True
                worker()
                self.assertFalse(self.app._busy)

    def test_debug_file_leaves_out_lines_that_are_not_items(self):
        rows = scan_rows(self.app.repo, "Divine Orb", "@From Someone: secret")
        for show_unmatched in (False, True):
            self.app.config.show_unmatched = show_unmatched
            with mock.patch("builtins.open", mock.mock_open()) as opened, \
                    mock.patch("poe_price.config.data_dir", return_value="."):
                self.app._dump_debug(rows)
            text = "".join(c.args[0] for c in opened().write.call_args_list)
            self.assertIn("Divine Orb", text)
            self.assertEqual("secret" in text, show_unmatched)


if __name__ == "__main__":
    unittest.main()
