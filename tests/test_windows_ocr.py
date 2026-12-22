"""เทสต์ลำดับการเลือกภาษาของ Windows OCR — ใช้ OcrEngine/Language ปลอม ไม่เรียก WinRT."""

import os
import sys
import unittest
from types import SimpleNamespace

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from poe_price.ocr.windows_ocr import WindowsOcrEngine


def _language(tag: str) -> SimpleNamespace:
    return SimpleNamespace(language_tag=tag)


class _FakeWinOcr:
    """สร้าง engine ได้เฉพาะภาษาที่ติดตั้ง; engine = tag ของภาษา."""

    def __init__(self, installed: tuple[str, ...], profile: str | None = None) -> None:
        self.available_recognizer_languages = [_language(t) for t in installed]
        self._profile = profile

    def try_create_from_language(self, language):
        installed = [lang.language_tag for lang in self.available_recognizer_languages]
        return language.language_tag if language.language_tag in installed else None

    def try_create_from_user_profile_languages(self):
        return self._profile


class TestLanguageOrder(unittest.TestCase):
    def test_order(self):
        cases = [
            (("ru", "en-GB", "en-US"), "ru", "en-US"),
            (("ru", "en-GB"), "ru", "en-GB"),
            (("th", "ru"), "ru", "ru"),
            (("th", "ru"), None, "th"),
            ((), None, None),
        ]
        for installed, profile, expected in cases:
            with self.subTest(installed=installed, profile=profile):
                engine = WindowsOcrEngine._create_engine(
                    _FakeWinOcr(installed, profile), _language)
                self.assertEqual(engine, expected)


if __name__ == "__main__":
    unittest.main()
