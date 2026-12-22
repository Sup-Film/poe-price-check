"""เทสต์อ่าน/เขียน config — ใช้โฟลเดอร์ชั่วคราว ไม่แตะ config จริงของผู้ใช้."""

import json
import os
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from poe_price.config import AppConfig


class TestConfig(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = os.path.join(folder.name, "config.json")
        patch = mock.patch("builtins.print")
        patch.start()
        self.addCleanup(patch.stop)

    def write(self, data: bytes):
        with open(self.path, "wb") as f:
            f.write(data)

    def test_round_trip(self):
        config = AppConfig(league="Standard", currency="chaos", toggle_key="F10", trade_enabled=True)
        config.save(self.path)
        self.assertEqual(AppConfig.load(self.path), config)

    def test_wrong_types_fall_back_per_field(self):
        self.write(json.dumps({"league": None, "window_alpha": "ทึบ", "clipboard_mode": 0,
                               "currency": "chaos", "region": 5, "scan_interval": "x"}).encode())
        self.assertEqual(AppConfig.load(self.path), AppConfig(currency="chaos"))

    def test_auto_hide(self):
        for saved, want in (({}, 30), ({"auto_hide": 0}, 0), ({"auto_hide": -5}, 0)):
            self.write(json.dumps(saved).encode())
            self.assertEqual(AppConfig.load(self.path).auto_hide, want)

    def test_unreadable_file_is_kept_aside(self):
        for data in (b'{"league": "Stan', b"[]", '{"league": "ลีก"}'.encode("cp874")):
            self.write(data)
            self.assertEqual(AppConfig.load(self.path), AppConfig())
            with open(self.path + ".bad", "rb") as f:
                self.assertEqual(f.read(), data)

    def test_interrupted_save_keeps_the_old_file(self):
        AppConfig(league="Standard").save(self.path)
        with mock.patch("poe_price.config.json.dump", side_effect=OSError("disk full")):
            with self.assertRaises(OSError):
                AppConfig(league="New").save(self.path)
        self.assertEqual(AppConfig.load(self.path).league, "Standard")


if __name__ == "__main__":
    unittest.main()
