"""เทสต์โหมด Ctrl+C: แยกข้อความไอเทมจากเกม + ตีราคาด้วย snapshot ปลอม (offline)."""

import os
import sys
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from poe_price.client import variant_key
from poe_price.clip_price import divine_to, fmt_price, quote_item
from poe_price.item_text import looks_like_item, parse_item_text
from poe_price.models import PriceEntry, PriceSnapshot

UNIQUE = """Item Class: Belts
Rarity: Unique
Mageblood
Utility Belt
--------
Requires: Level 55
--------
Item Level: 81
--------
Has 2 Charm Slots (implicit)
--------
Legacy of Ruby
--------
Rivers of power coursed through their veins.
"""

UNIQUE_RUNEMASTERED_CORRUPTED = """Item Class: Helmets
Rarity: Unique
Indigon
Runemastered Magus Tiara
--------
Energy Shield: 150
--------
Requires: Level 70
--------
Item Level: 80
--------
Corrupted
"""

UNID = """Item Class: Belts
Rarity: Unique
Utility Belt
--------
Item Level: 81
--------
Unidentified
"""

CURRENCY = """Item Class: Stackable Currency
Rarity: Currency
Divine Orb
--------
Stack Size: 1,234/40
--------
Randomises the numeric values of the random modifiers on an item
--------
Right click this item then left click on another item to apply it.
"""

GEM = """Item Class: Uncut Skill Gems
Rarity: Currency
Uncut Skill Gem
--------
Level: 19
--------
Creates a Skill Gem or Level an existing gem to level 19
"""

RARE = """Item Class: Rings
Rarity: Rare
Doom Loop
Ruby Ring
--------
Item Level: 82
"""


def _snapshot(prices, variants=None):
    by_len = {}
    for k in prices:
        by_len.setdefault(len(k), []).append(k)
    return PriceSnapshot(prices=prices, keys_by_length=by_len, fetched_at=0.0,
                         variants=variants or {})


SNAP = _snapshot(
    {
        "mageblood": PriceEntry(400.0, 120000.0, 10000.0),
        "indigon": PriceEntry(0.01, 3.0, 0.2),
        "divine orb": PriceEntry(1.0, 300.0, 25.0),
        "uncut skill gem level 19": PriceEntry(0.5, 150.0, 12.5),
        "ruby ring": PriceEntry(9.0, 9.0, 9.0),  # ไม่ควรถูกใช้กับ rare
    },
    variants={variant_key("Indigon", "Runemastered Magus Tiara"): PriceEntry(29.0, 8700.0, 725.0)},
)


class TestParseItemText(unittest.TestCase):
    def test_unique_name_and_base(self):
        item = parse_item_text(UNIQUE)
        self.assertEqual((item.rarity, item.name, item.base_type), ("Unique", "Mageblood", "Utility Belt"))
        self.assertFalse(item.corrupted)
        self.assertFalse(item.unidentified)

    def test_corrupted_flag(self):
        self.assertTrue(parse_item_text(UNIQUE_RUNEMASTERED_CORRUPTED).corrupted)

    def test_unidentified_has_only_base(self):
        item = parse_item_text(UNID)
        self.assertTrue(item.unidentified)
        self.assertEqual(item.base_type, "Utility Belt")

    def test_stack_size_with_thousands_separator(self):
        self.assertEqual(parse_item_text(CURRENCY).stack, 1234)

    def test_gem_level_ignores_requirements_level(self):
        self.assertEqual(parse_item_text(GEM).gem_level, 19)
        # "Requires: Level 55" ของยูนีคไม่ใช่เลเวลเจม
        self.assertIsNone(parse_item_text(UNIQUE).gem_level)

    def test_windows_line_endings(self):
        self.assertEqual(parse_item_text(UNIQUE.replace("\n", "\r\n")).name, "Mageblood")

    def test_cannot_use_warning_is_not_the_name(self):
        # รูปแบบนี้อ้างอิงจากเครื่องมือ PoE อื่น ยังไม่ได้เทียบกับตัวเกม PoE2 จริง
        text = UNIQUE_RUNEMASTERED_CORRUPTED.replace(
            "Rarity: Unique\n",
            "Rarity: Unique\nYou cannot use this item. Its stats will be ignored\n--------\n")
        item = parse_item_text(text)
        self.assertEqual((item.name, item.base_type), ("Indigon", "Runemastered Magus Tiara"))
        self.assertTrue(item.corrupted)

    def test_twice_corrupted_is_corrupted(self):
        text = UNIQUE + "--------\nTwice Corrupted\n"
        self.assertTrue(parse_item_text(text).corrupted)

    def test_mod_ending_in_corrupted_is_not_the_flag(self):
        text = UNIQUE + "--------\nItems dropped by Monsters are Corrupted\n"
        self.assertFalse(parse_item_text(text).corrupted)

    def test_not_an_item(self):
        self.assertFalse(looks_like_item("hello world"))
        self.assertIsNone(parse_item_text("https://poe.ninja"))
        self.assertIsNone(parse_item_text("Item Class: Belts\n"))  # ไม่มี Rarity/ชื่อ


class TestQuoteItem(unittest.TestCase):
    def test_unique_by_name(self):
        q = quote_item(SNAP, parse_item_text(UNIQUE))
        self.assertEqual(q.total("divine"), 400.0)
        self.assertTrue(q.trade)

    def test_unique_uses_base_and_corrupted_variant(self):
        # รู้ฐาน Runemastered -> ใช้ราคาฐานนั้น ไม่ใช่ราคาฐานยอดนิยม (0.01)
        snap = _snapshot({"indigon": PriceEntry(0.01, 3.0, 0.2)}, variants={
            variant_key("Indigon", "Runemastered Magus Tiara"): PriceEntry(29.0, 8700.0, 725.0),
            variant_key("Indigon", "Runemastered Magus Tiara", True): PriceEntry(5.0, 1500.0, 125.0),
        })
        q = quote_item(snap, parse_item_text(UNIQUE_RUNEMASTERED_CORRUPTED))
        self.assertEqual((q.total("divine"), q.note), (5.0, None))
        self.assertIn("corrupted", q.title)
        plain = UNIQUE_RUNEMASTERED_CORRUPTED.replace("--------\nCorrupted\n", "")
        q = quote_item(snap, parse_item_text(plain))
        self.assertEqual((q.total("divine"), q.note), (29.0, None))

    def test_missing_corrupted_state_says_which_price_is_shown(self):
        q = quote_item(SNAP, parse_item_text(UNIQUE_RUNEMASTERED_CORRUPTED))
        self.assertEqual(q.total("divine"), 29.0)
        self.assertIn("ไม่ corrupted", q.note)
        snap = _snapshot({}, variants={
            variant_key("Indigon", "Runemastered Magus Tiara", True): PriceEntry(5.0, 1500.0, 125.0)})
        plain = UNIQUE_RUNEMASTERED_CORRUPTED.replace("--------\nCorrupted\n", "")
        q = quote_item(snap, parse_item_text(plain))
        self.assertEqual(q.total("divine"), 5.0)
        self.assertIn("corrupted", q.note)
        self.assertNotIn("ไม่", q.note)

    def test_unknown_base_says_price_is_of_another_base(self):
        text = UNIQUE_RUNEMASTERED_CORRUPTED.replace("Runemastered Magus Tiara", "Magus Tiara")
        q = quote_item(SNAP, parse_item_text(text))
        self.assertEqual(q.total("divine"), 0.01)
        self.assertIn("ฐานอื่น", q.note)

    def test_name_price_without_variants_needs_no_note(self):
        self.assertIsNone(quote_item(SNAP, parse_item_text(UNIQUE)).note)

    def test_no_market_data_is_explained(self):
        empty = PriceEntry(None, None, None, has_market_data=False)
        snap = _snapshot({"mageblood": empty, "divine orb": empty})
        for text in (UNIQUE, CURRENCY):
            q = quote_item(snap, parse_item_text(text))
            self.assertIsNone(q.total("divine"))
            self.assertIn("ยังไม่มีข้อมูลซื้อขาย", q.note)

    def test_total_without_rate_is_none(self):
        snap = _snapshot({"divine orb": PriceEntry(1.0, None, None)})
        q = quote_item(snap, parse_item_text(CURRENCY))
        self.assertEqual(q.total("divine"), 1234.0)
        self.assertIsNone(q.total("exalted"))

    def test_unidentified_has_note_and_no_trade(self):
        q = quote_item(SNAP, parse_item_text(UNID))
        self.assertIsNone(q.total("divine"))
        self.assertIn("identify", q.note)
        self.assertFalse(q.trade)

    def test_currency_multiplies_stack(self):
        q = quote_item(SNAP, parse_item_text(CURRENCY))
        self.assertEqual(q.quantity, 1234)
        self.assertEqual(q.total("chaos"), 1234 * 25.0)
        self.assertTrue(q.title.startswith("1234x"))

    def test_gem_level_pinned(self):
        self.assertEqual(quote_item(SNAP, parse_item_text(GEM)).total("divine"), 0.5)

    def test_rare_not_priced_by_base(self):
        q = quote_item(SNAP, parse_item_text(RARE))
        self.assertIsNone(q.total("divine"))
        self.assertFalse(q.trade)

    def test_exact_only_no_fuzzy(self):
        # ข้อความจากเกมเป๊ะอยู่แล้ว — ชื่อใกล้เคียงต้องไม่ได้ราคาของชิ้นอื่น
        text = CURRENCY.replace("Divine Orb", "Divine Orbs")
        self.assertIsNone(quote_item(SNAP, parse_item_text(text)).total("divine"))

    def test_miss_skips_fuzzy_search(self):
        # ฟังก์ชันนี้รันบน Tk thread — ห้ามเสียเวลา Levenshtein ทั้งตารางแล้วทิ้งผล
        text = CURRENCY.replace("Divine Orb", "Divine Orbs")
        with mock.patch("poe_price.matcher.best_fuzzy", side_effect=AssertionError("fuzzy")):
            self.assertIsNone(quote_item(SNAP, parse_item_text(text)).entry)

    def test_fmt_price_never_scientific(self):
        self.assertEqual(fmt_price(134054.2), "134,054")
        self.assertEqual(fmt_price(0.00309), "0.00309")
        self.assertEqual(fmt_price(414.9), "414.9")
        self.assertEqual(fmt_price(25.0), "25")
        self.assertEqual(fmt_price(0.02 / 300), "0.00006667")
        self.assertEqual(fmt_price(0.00001), "0.00001")
        self.assertEqual(fmt_price(999.96), "1,000")
        self.assertEqual(fmt_price(0.0), "0")

    def test_divine_to_units(self):
        self.assertEqual(divine_to("exalted", 2.0, SNAP), 600.0)
        self.assertEqual(divine_to("chaos", 2.0, SNAP), 50.0)
        self.assertEqual(divine_to("divine", 2.0, SNAP), 2.0)

    def test_divine_to_without_rate_is_none(self):
        self.assertIsNone(divine_to("exalted", 2.0, _snapshot({})))
        self.assertIsNone(divine_to("chaos", 2.0, _snapshot({"divine orb": PriceEntry(1.0, 300.0)})))
        self.assertEqual(divine_to("divine", 2.0, _snapshot({})), 2.0)


if __name__ == "__main__":
    unittest.main()
