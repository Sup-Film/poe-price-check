"""ทดสอบการจับภาพหลายจอ (offline ล้วน — ปลอม user32/gdi32 ไม่จับจอจริง)."""

import unittest
from unittest import mock

from poe_price import capture


def windows(monitor_rect=None, hwnd=7):
    """user32 ปลอม: จอหลัก 1920x1080; หน้าต่างหน้าสุดอยู่บนจอ monitor_rect (left, top, right, bottom)."""
    user32 = mock.MagicMock()
    user32.GetForegroundWindow.return_value = hwnd
    user32.GetSystemMetrics.side_effect = (1920, 1080).__getitem__
    user32.MonitorFromWindow.return_value = 99 if monitor_rect else None

    def info(monitor, ref):
        r = ref._obj.rcMonitor
        r.left, r.top, r.right, r.bottom = monitor_rect
        return 1

    user32.GetMonitorInfoW.side_effect = info
    return mock.patch.object(capture, "_user32", user32)


class TestForegroundMonitor(unittest.TestCase):
    def test_monitor_left_of_and_above_primary(self):
        with windows((-2560, -360, 0, 1080)):
            self.assertEqual(capture.foreground_monitor_rect(), (-2560, -360, 2560, 1440))

    def test_primary_when_there_is_no_window_or_monitor(self):
        for fake in (windows((1920, 0, 3840, 1080), hwnd=None), windows(None)):
            with fake:
                self.assertEqual(capture.foreground_monitor_rect(), (0, 0, 1920, 1080))


class TestCaptureScreen(unittest.TestCase):
    def capture(self, *args, blit=1):
        gdi32 = mock.MagicMock()
        gdi32.BitBlt.return_value = blit
        gdi32.GetDIBits.return_value = 1
        with windows(), mock.patch.object(capture, "_gdi32", gdi32):
            cap = capture.capture_screen(*args)
        (_, x, y, w, h, _, left, top, _), _ = gdi32.BitBlt.call_args
        return cap, (left, top, w, h)

    def test_captures_the_requested_monitor(self):
        cap, source = self.capture((-64, -8, 64, 32))
        self.assertEqual((source, cap.width, cap.height, len(cap.pixels)), ((-64, -8, 64, 32), 64, 32, 64 * 32 * 4))

    def test_primary_screen_by_default(self):
        self.assertEqual(self.capture()[1], (0, 0, 1920, 1080))

    def test_failed_blit_is_an_error_not_a_black_picture(self):
        with self.assertRaises(OSError):
            self.capture((0, 0, 8, 8), blit=0)


class TestGameInForeground(unittest.TestCase):
    def check(self, hwnd, name):
        def class_name(_hwnd, buffer, _size):
            buffer.value = name
            return len(name)

        user32 = mock.Mock(GetForegroundWindow=lambda: hwnd, GetClassNameW=class_name)
        with mock.patch.object(capture, "_user32", user32):
            return capture.game_in_foreground()

    def test_only_the_game_window_counts(self):
        self.assertTrue(self.check(7, "POEWindowClass"))
        self.assertFalse(self.check(7, "Chrome_WidgetWin_1"))
        self.assertFalse(self.check(None, "POEWindowClass"))


if __name__ == "__main__":
    unittest.main()
