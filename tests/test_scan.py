"""เทสต์ scan logic แบบ offline — ใช้ fake OCR + repo ที่ยัดราคาเอง ไม่แตะหน้าจอ/เน็ต."""

import io
import os
import sys
import unittest
from contextlib import redirect_stderr, redirect_stdout
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from poe_price.models import PriceEntry, PriceSnapshot
from poe_price.ocr.base import OcrLine, OcrResult, OcrWord
from poe_price.repository import PriceRepository
from poe_price.scan import ScanRow, _main, parse_quantity, scan_lines


def _line(text: str, x: float = 0, y: float = 0) -> OcrLine:
    # บรรทัดที่มีคำเดียวครอบทั้งข้อความ (พอสำหรับเทสต์ bbox/center_y)
    return OcrLine(text=text, words=(OcrWord(text, x, y, 100.0, 20.0),))


def _repo(*names: str) -> PriceRepository:
    prices = {n: PriceEntry(2.0, 200.0) for n in names}
    by_len: dict[int, list[str]] = {}
    for k in prices:
        by_len.setdefault(len(k), []).append(k)
    repo = PriceRepository(league="Test")
    repo._snapshot = PriceSnapshot(prices=prices, keys_by_length=by_len, fetched_at=0.0)
    return repo


class TestParseQuantity(unittest.TestCase):
    def test_no_quantity(self) -> None:
        self.assertEqual(parse_quantity("Chaos Orb"), (1, "Chaos Orb"))

    def test_leading_nx(self):
        self.assertEqual(parse_quantity("5x Chaos Orb"), (5, "Chaos Orb"))
        self.assertEqual(parse_quantity("12X Divine Orb"), (12, "Divine Orb"))

    def test_requires_x_separator(self):
        # ในเกมจำนวนเป็นรูป "Nx" เสมอ — บังคับมี x เพื่อกันตัดชื่อที่ขึ้นต้นด้วยตัวอักษรผิด
        # (เช่น "Body Rune" ไม่ควรโดนมองว่ามีจำนวนนำหน้า)
        self.assertEqual(parse_quantity("Body Rune"), (1, "Body Rune"))
        self.assertEqual(parse_quantity("3 Greater Vision Rune"), (1, "3 Greater Vision Rune"))

    def test_does_not_eat_level_numbers(self):
        # "level 20" ไม่ใช่จำนวนนำหน้า (ไม่ได้ขึ้นต้นด้วยเลข)
        self.assertEqual(parse_quantity("Uncut Skill Gem Level 20"), (1, "Uncut Skill Gem Level 20"))

    def test_ocr_misread_digit_prefix(self):
        # OCR อ่าน "1x" เพี้ยนเป็น "lx" / "Ix" / "ix" -> ต้องยังตัดออกเป็นจำนวน 1
        self.assertEqual(parse_quantity("lx Prismatic Alloy"), (1, "Prismatic Alloy"))
        self.assertEqual(parse_quantity("Ix Prismatic Alloy"), (1, "Prismatic Alloy"))
        self.assertEqual(parse_quantity("ix Swift Alloy"), (1, "Swift Alloy"))

    def test_spaced_digits_and_no_space_after_x(self):
        cases = [
            ("1 Ox Greater Vision Rune", (10, "Greater Vision Rune")),
            ("1 lx Greater Vision Rune", (11, "Greater Vision Rune")),
            ("5xChaos Orb", (5, "Chaos Orb")),
            ("10xGreater Vision Rune", (10, "Greater Vision Rune")),
        ]
        for text, expected in cases:
            with self.subTest(text=text):
                self.assertEqual(parse_quantity(text), expected)

    def test_names_starting_with_digit_like_letters_are_kept(self):
        for text in ("Ixchel's Temptation", "Oxidised Rune", "Sx", "Soul Core of Tacati",
                     "Body Rune", "Vex Rune"):
            with self.subTest(text=text):
                self.assertEqual(parse_quantity(text), (1, text))

    def test_undecodable_prefix_is_stripped_as_unknown(self):
        for prefix in ("nx", "Zx", "1nx", "n×"):
            with self.subTest(prefix=prefix):
                self.assertEqual(parse_quantity(f"{prefix} Greater Vision Rune"),
                                 (None, "Greater Vision Rune"))


class TestScanLines(unittest.TestCase):
    def test_matches_and_totals(self):
        repo = _repo("divine orb", "chaos orb")
        ocr = OcrResult(lines=(_line("Divine Orb", y=10), _line("5x Chaos Orb", y=30)))
        rows = scan_lines(repo, ocr)
        self.assertEqual(len(rows), 2)

        divine = next(r for r in rows if r.result.key == "divine orb")
        self.assertEqual(divine.quantity, 1)
        self.assertEqual(divine.total("divine"), 2.0)

        chaos = next(r for r in rows if r.result.key == "chaos orb")
        self.assertEqual(chaos.quantity, 5)
        self.assertEqual(chaos.total("divine"), 10.0)  # 2.0 * 5
        self.assertEqual(chaos.total("exalted"), 1000.0)
        self.assertIsNone(chaos.total("chaos"))  # ไม่มีอัตรา chaos

    def test_unmatched_line(self):
        repo = _repo("divine orb")
        rows = scan_lines(repo, OcrResult(lines=(_line("some random label"),)))
        self.assertFalse(rows[0].matched)
        self.assertIsNone(rows[0].total("divine"))

    def test_unknown_quantity_totals_one_item(self):
        repo = _repo("chaos orb")
        rows = scan_lines(repo, OcrResult(lines=(_line("nx Chaos Orb"),)))
        self.assertIsNone(rows[0].quantity)
        self.assertEqual(rows[0].total("divine"), 2.0)

    def test_no_market_data_has_no_total(self):
        entry = PriceEntry(0.0, 0.0, has_market_data=False)
        repo = _repo("chaos orb")
        result = scan_lines(repo, OcrResult(lines=(_line("Chaos Orb"),)))[0].result
        row = ScanRow(line=_line("x"), quantity=3,
                      result=type(result)("chaos orb", entry, method="exact"))
        self.assertIsNone(row.total("divine"))

    def test_fuzzy_line_from_ocr_noise(self):
        repo = _repo("greater vision rune")
        rows = scan_lines(repo, OcrResult(lines=(_line("greater viswn rune"),)))
        self.assertTrue(rows[0].matched)
        self.assertEqual(rows[0].result.key, "greater vision rune")
        self.assertEqual(rows[0].result.method, "fuzzy")


class TestCli(unittest.TestCase):
    def _run(self) -> tuple[int, str]:
        out = io.StringIO()
        with redirect_stdout(out), redirect_stderr(out):
            code = _main(["Test"])
        return code, out.getvalue()

    def test_discarded_fetch_fails_cleanly(self):
        with mock.patch.object(PriceRepository, "fetch", return_value=None):
            code, _ = self._run()
        self.assertEqual(code, 1)

    def test_rows_without_price_or_quantity(self):
        repo = _repo("chaos orb")
        repo._snapshot.prices["divine orb"] = PriceEntry(None, 5.0)
        rows = scan_lines(repo, OcrResult(lines=(_line("nx Chaos Orb"), _line("3x Divine Orb"))))
        with mock.patch.object(PriceRepository, "fetch", return_value=repo._snapshot), \
                mock.patch("poe_price.ocr.create_default_engine"), \
                mock.patch("poe_price.scan.scan_region", return_value=rows):
            code, out = self._run()
        self.assertEqual(code, 0)
        self.assertIn("?x chaos orb", out)
        self.assertIn("?      3x divine orb", out)
        self.assertIn("2 divine", out)


if __name__ == "__main__":
    unittest.main()
