"""เทสต์ fuzzy matching — port มาจาก FuzzyMatchTests.cs ของต้นฉบับ + เคส resolve.
รันแบบ offline ล้วน."""

import os
import sys
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from poe_price import matcher
from poe_price.matcher import (
    FUZZY_THRESHOLD,
    best_fuzzy,
    levenshtein,
    resolve,
    try_resolve_gem_key,
)
from poe_price.models import PriceEntry, PriceSnapshot


def _snapshot(*names: str) -> PriceSnapshot:
    """สร้าง snapshot จากรายชื่อ key (สมมติราคา 1 divine ทุกตัว)."""
    prices = {n: PriceEntry(1.0, 100.0) for n in names}
    by_len: dict[int, list[str]] = {}
    for k in prices:
        by_len.setdefault(len(k), []).append(k)
    return PriceSnapshot(prices=prices, keys_by_length=by_len, fetched_at=0.0)


class TestLevenshtein(unittest.TestCase):
    def test_known_distances(self):
        self.assertEqual(levenshtein("", ""), 0)
        self.assertEqual(levenshtein("abc", "abc"), 0)
        self.assertEqual(levenshtein("abc", "abd"), 1)
        self.assertEqual(levenshtein("kitten", "sitting"), 3)
        self.assertEqual(levenshtein("vision", "viswn"), 2)


class TestSimilarityThreshold(unittest.TestCase):
    def _score(self, a: str, b: str) -> float:
        return 1.0 - levenshtein(a, b) / max(len(a), len(b))

    def test_absorbs_misreads_but_not_wrong_items(self):
        cases = [
            ("greater viswn rune", "greater vision rune", True),
            ("greater reblrth rune", "greater rebirth rune", True),
            ("grgater inspiration rune", "greater inspiration rune", True),
            ("greater vision rune", "greater rebirth rune", False),  # คนละไอเทม ห้าม match
        ]
        for ocr, key, should in cases:
            with self.subTest(ocr=ocr):
                self.assertEqual(self._score(ocr, key) > FUZZY_THRESHOLD, should)


class TestGemResolution(unittest.TestCase):
    def test_pins_type_and_level(self):
        cases = [
            ("uncut spirit gem level 19", "uncut spirit gem level 19"),
            ("uncut skill gem level 7", "uncut skill gem level 7"),
            ("uncut support gem level 3", "uncut support gem level 3"),
            ("uncot spirit gem level 19", "uncut spirit gem level 19"),  # boilerplate เพี้ยน
        ]
        for ocr, expected in cases:
            with self.subTest(ocr=ocr):
                is_gem, key = try_resolve_gem_key(ocr)
                self.assertTrue(is_gem)
                self.assertEqual(key, expected)

    def test_gem_without_level_recognised_but_no_key(self):
        is_gem, key = try_resolve_gem_key("uncut spirit gem")
        self.assertTrue(is_gem)
        self.assertIsNone(key)

    def test_non_gem_returns_false(self):
        for ocr in ("greater vision rune", "exalted orb"):
            with self.subTest(ocr=ocr):
                is_gem, key = try_resolve_gem_key(ocr)
                self.assertFalse(is_gem)
                self.assertIsNone(key)


class TestBestFuzzy(unittest.TestCase):
    def test_finds_near_match(self):
        snap = _snapshot("greater vision rune", "greater rebirth rune")
        found = best_fuzzy(snap.keys_by_length, "greater viswn rune")
        self.assertIsNotNone(found)
        self.assertEqual(found[0], "greater vision rune")

    def test_no_match_below_threshold(self):
        snap = _snapshot("mirror of kalandra")
        self.assertIsNone(best_fuzzy(snap.keys_by_length, "exalted orb"))


class TestResolve(unittest.TestCase):
    def test_exact(self):
        snap = _snapshot("divine orb", "exalted orb")
        r = resolve(snap, "Divine Orb")
        self.assertTrue(r.matched())
        self.assertEqual(r.method, "exact")
        self.assertTrue(r.exact)

    def test_fuzzy_rescues_misread(self):
        snap = _snapshot("greater vision rune", "greater rebirth rune")
        r = resolve(snap, "greater viswn rune")
        self.assertTrue(r.matched())
        self.assertEqual(r.method, "fuzzy")
        self.assertEqual(r.key, "greater vision rune")

    def test_prefix_match_for_long_name(self):
        snap = _snapshot("greater rune of alacrity")
        r = resolve(snap, "greater rune of alac")  # ≥10 ตัว เป็นต้นของ key
        self.assertTrue(r.matched())
        self.assertEqual(r.method, "prefix")
        self.assertEqual(r.key, "greater rune of alacrity")

    def test_gem_exact_pin(self):
        snap = _snapshot("uncut spirit gem level 19")
        r = resolve(snap, "Uncut Spirit Gem (Level 19)")
        self.assertTrue(r.matched())
        self.assertEqual(r.method, "gem")
        self.assertTrue(r.is_gem)

    def test_gem_unknown_level_does_not_fall_to_fuzzy(self):
        # มีเจมเลเวลอื่นใน snapshot แต่อ่านเลเวลไม่ได้ -> ต้องไม่เดาเป็นเลเวลข้างเคียง
        snap = _snapshot("uncut spirit gem level 19", "uncut spirit gem level 20")
        r = resolve(snap, "uncut spirit gem")
        self.assertFalse(r.matched())
        self.assertTrue(r.is_gem)
        self.assertEqual(r.method, "gem-unknown")

    def test_short_name_no_fuzzy(self):
        # ชื่อสั้น (<6) ไม่เข้า fuzzy -> miss
        snap = _snapshot("vision")
        r = resolve(snap, "visn")
        self.assertFalse(r.matched())
        self.assertEqual(r.method, "miss")

    def test_outright_miss(self):
        snap = _snapshot("divine orb")
        r = resolve(snap, "totally unknown item")
        self.assertFalse(r.matched())
        self.assertEqual(r.method, "miss")


class TestAmbiguousPrefix(unittest.TestCase):
    def test_several_candidates_do_not_pick_one(self):
        snap = _snapshot("omen of sinistral erasure", "omen of sinistral annulment")
        r = resolve(snap, "Omen of Sinistral")
        self.assertFalse(r.matched())
        self.assertIsNone(r.key)
        self.assertEqual(r.method, "ambiguous")

    def test_single_candidate_still_matches(self):
        snap = _snapshot("omen of sinistral erasure", "omen of dextral erasure")
        r = resolve(snap, "Omen of Sinistral")
        self.assertEqual((r.key, r.method), ("omen of sinistral erasure", "prefix"))

    def test_clear_fuzzy_winner_resolves_several_candidates(self):
        snap = _snapshot("omen of amelioration", "omen of amelioration and corruption")
        r = resolve(snap, "Omen of Ameliorati")
        self.assertEqual((r.key, r.method), ("omen of amelioration", "fuzzy"))


class TestFuzzyRules(unittest.TestCase):
    def test_tier_must_agree(self):
        cases = [
            ("Lesser Essence of Insulation", "greater essence of insulation"),
            ("Essence of Insulation x", "greater essence of insulation"),
            ("Greater Essence of Insulation", "essence of insulation of"),
            ("Omen of Sinistral Crystallisation", "omen of dextral crystallisation"),
        ]
        for text, only_key in cases:
            with self.subTest(text=text):
                self.assertFalse(resolve(_snapshot(only_key), text).matched())

    def test_misread_tier_word_still_matches(self):
        cases = [
            ("CREATER ESENCE OF THE BODY", "greater essence of the body"),
            ("PERFECT ESSENCE OF ELECTRICITY if", "perfect essence of electricity"),
            ("divlne orb", "divine orb"),
        ]
        snap = _snapshot(
            "greater essence of the body", "lesser essence of the body",
            "greater essence of the mind", "perfect essence of electricity",
            "greater essence of electricity", "divine orb", "regal orb",
        )
        for text, key in cases:
            with self.subTest(text=text):
                self.assertEqual(resolve(snap, text).key, key)

    def test_tier_word_split_by_ocr_still_matches(self):
        snap = _snapshot("lesser rebirth rune", "greater rebirth rune")
        for text, key in (("Le ser Rebirth Rune", "lesser rebirth rune"),
                          ("Gre ter Rebirth Rune", "greater rebirth rune")):
            with self.subTest(text=text):
                self.assertEqual(resolve(snap, text).key, key)

    def test_damaged_word_resembling_a_tier_still_matches(self):
        snap = _snapshot("essence of abrasion")
        for text in ("Essen e of Abrasion", "Esse ce of Abrasion"):
            with self.subTest(text=text):
                self.assertEqual(resolve(snap, text).key, "essence of abrasion")

    def test_lost_distinguishing_letter_is_not_guessed(self):
        snap = _snapshot("greater stone rune", "greater storm rune")
        r = resolve(snap, "Greater Sto e Rune")
        self.assertFalse(r.matched())
        self.assertEqual(r.method, "miss")

    def test_equal_candidates_are_not_guessed(self):
        snap = _snapshot("runic alloy a", "runic alloy b")
        self.assertIsNone(best_fuzzy(snap.keys_by_length, "runic alloy c"))

    def test_single_error_elsewhere_keeps_similar_names(self):
        snap = _snapshot(
            "greater stone rune", "greater storm rune", "runic alloy a", "runic alloy b")
        self.assertEqual(resolve(snap, "Greatcr Stone Rune").key, "greater stone rune")
        self.assertEqual(resolve(snap, "Runlc Alloy B").key, "runic alloy b")

    def test_gem_keys_are_never_fuzzy_matched(self):
        snap = _snapshot("uncut skill gem level 9")
        self.assertFalse(resolve(snap, "unoot skill gem level 9").matched())

    def test_minimum_fuzzy_length(self):
        self.assertEqual(resolve(_snapshot("chance it"), "chanse it").method, "fuzzy")
        self.assertEqual(resolve(_snapshot("annuls x"), "annul x").method, "fuzzy")
        self.assertEqual(resolve(_snapshot("rituals"), "ritual").method, "miss")

    def test_hopeless_candidates_skip_edit_distance(self):
        snap = _snapshot("greater vision rune", *(f"qqqqqqqqqqqqqqqq {n:03d}" for n in range(200)))
        with mock.patch.object(matcher, "levenshtein", wraps=levenshtein) as spy:
            found = best_fuzzy(snap.keys_by_length, "greater viswn rune")
        self.assertEqual(found[0], "greater vision rune")
        self.assertFalse([c for c in spy.call_args_list if "qqqq" in c.args[1]])


class TestDamagedGemLines(unittest.TestCase):
    SNAP = _snapshot("uncut skill gem level 9", "uncut spirit gem level 10")

    def test_damaged_type_word_with_exact_level(self):
        for text, key in (("Uncut 5kill Gem (Level 9)", "uncut skill gem level 9"),
                          ("Uncot Spirlt Gem (Level 10)", "uncut spirit gem level 10")):
            with self.subTest(text=text):
                r = resolve(self.SNAP, text)
                self.assertEqual((r.key, r.method), (key, "gem"))

    def test_damaged_level_is_unknown(self):
        for text in ("Uncut 5kill Gem (Level l9)", "Uncut Spirlt Gem (Level 1g)"):
            with self.subTest(text=text):
                r = resolve(self.SNAP, text)
                self.assertFalse(r.matched())
                self.assertEqual(r.method, "gem-unknown")

    def test_gem_mods_and_labels_are_plain_misses(self):
        for text in ("+2 to Level of all Minion Skill Gems", "Skill Gems", "Support Gems"):
            with self.subTest(text=text):
                r = resolve(self.SNAP, text)
                self.assertFalse(r.is_gem)
                self.assertEqual(r.method, "miss")


if __name__ == "__main__":
    unittest.main()
