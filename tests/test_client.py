"""เทสต์ parse_response — ป้อน JSON ตัวอย่าง ไม่ยิงเน็ตจริง."""

import email.message
import io
import json
import os
import sys
import unittest
import urllib.error
import urllib.request
import urllib.response
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from poe_price import client
from poe_price.client import (
    ALL_TYPES,
    BASE_URL,
    EXCHANGE_TYPES,
    ITEM_BASE_URL,
    UNIQUE_TYPES,
    PriceFetchError,
    build_request,
    fetch_league_index,
    fetch_type,
    open_url,
    parse_item_response,
    parse_response,
    variant_key,
)

# จำลองรูปร่าง response ของ poe.ninja PoE2 exchange/current/overview
# ลีกนี้ primary = divine, มี rate exalted ต่อ 1 divine.
_SAMPLE_DIVINE = json.dumps(
    {
        "items": [
            {"id": "a1", "name": "Divine Orb"},
            {"id": "a2", "name": "Exalted Orb"},
            {"id": "a3", "name": "Mirror of Kalandra"},
            {"id": "a4", "name": "Brand New Item"},  # ยังไม่มีข้อมูลซื้อขาย
        ],
        "lines": [
            {"id": "a1", "primaryValue": 1.0},
            {"id": "a2", "primaryValue": 0.005},
            {"id": "a3", "primaryValue": 250.0},
            {"id": "a4", "primaryValue": None},
        ],
        "core": {"primary": "divine", "rates": {"exalted": 200.0, "chaos": 1.0}},
    }
)

# ลีก hardcore: primary = exalted, divine แพงเกินจึงคิดราคาเป็น exalted.
_SAMPLE_EXALTED = json.dumps(
    {
        "items": [{"id": "b1", "name": "Divine Orb"}],
        "lines": [{"id": "b1", "primaryValue": 200.0}],
        "core": {"primary": "exalted", "rates": {"divine": 0.005}},
    }
)


class TestParseResponse(unittest.TestCase):
    def test_divine_primary_prices(self):
        prices = parse_response(_SAMPLE_DIVINE)
        self.assertEqual(prices["divine orb"].divine_value, 1.0)
        self.assertEqual(prices["divine orb"].exalted_value, 200.0)

    def test_cheap_item_keeps_full_precision(self):
        # ปัดก่อนคูณจำนวนทำให้ของ 500 ชิ้นราคารวมเป็น 0
        prices = parse_response(json.dumps({
            "items": [{"id": "s", "name": "Scroll of Wisdom"}],
            "lines": [{"id": "s", "primaryValue": 0.0001}],
            "core": {"primary": "divine", "rates": {"exalted": 300.0, "chaos": 25.0}},
        }))
        self.assertAlmostEqual(prices["scroll of wisdom"].value("exalted") * 500, 15.0)
        self.assertAlmostEqual(prices["scroll of wisdom"].value("chaos") * 500, 1.25)

    def test_missing_rate_has_no_value_instead_of_a_guess(self):
        for core, known in (({"primary": "divine"}, "divine"), ({"primary": "exalted"}, "exalted")):
            entry = parse_response(json.dumps({
                "items": [{"id": "m", "name": "Mirror"}], "lines": [{"id": "m", "primaryValue": 250}],
                "core": core}))["mirror"]
            values = {u: entry.value(u) for u in ("divine", "exalted", "chaos")}
            self.assertEqual(values, {"divine": None, "exalted": None, "chaos": None, known: 250.0})

    def test_malformed_rows_do_not_drop_the_category(self):
        prices = parse_response(json.dumps({
            "items": [None, {"id": "a", "name": "Divine Orb"}, {"id": "b", "name": "Bad Orb"}],
            "lines": [None, {"id": "b", "primaryValue": "n/a"}, {"id": "a", "primaryValue": 1.0}],
            "core": {"primary": "divine"}}))
        self.assertEqual(list(prices), ["divine orb"])

    def test_high_value_item(self):
        prices = parse_response(_SAMPLE_DIVINE)
        self.assertEqual(prices["mirror of kalandra"].divine_value, 250.0)

    def test_chaos_value_from_rate(self):
        prices = parse_response(_SAMPLE_DIVINE)
        # divine orb: 1.0 divine * chaos_rate(1.0) = 1.0 chaos
        self.assertEqual(prices["divine orb"].chaos_value, 1.0)
        # mirror: 250 divine * 1.0 = 250 chaos
        self.assertEqual(prices["mirror of kalandra"].chaos_value, 250.0)

    def test_null_primary_value_marked_no_market_data(self):
        prices = parse_response(_SAMPLE_DIVINE)
        entry = prices["brand new item"]
        self.assertFalse(entry.has_market_data)
        self.assertEqual(entry.divine_value, 0.0)

    def test_exalted_primary_league(self):
        prices = parse_response(_SAMPLE_EXALTED)
        # primaryValue 200 exalted -> divine = 200 * 0.005 = 1.0
        self.assertEqual(prices["divine orb"].exalted_value, 200.0)
        self.assertEqual(prices["divine orb"].divine_value, 1.0)

    def test_keys_are_normalized(self):
        prices = parse_response(_SAMPLE_DIVINE)
        self.assertIn("mirror of kalandra", prices)
        self.assertNotIn("Mirror of Kalandra", prices)


# จำลองรูปร่าง response ของ stash/current/item/overview (ยูนีค/แท็บเล็ต):
# ชื่ออยู่ใน line ตรง ๆ และชื่อเดียวกันมีได้หลายบรรทัด.
def _item_sample(lines, core=None):
    return json.dumps({
        "core": core or {"primary": "divine", "rates": {"exalted": 300.0, "chaos": 25.0}},
        "lines": lines,
    })


class TestParseItemResponse(unittest.TestCase):
    def test_name_and_rate_conversion(self):
        prices = parse_item_response(_item_sample([
            {"name": "Mageblood", "primaryValue": 400.0, "listingCount": 2000, "corrupted": False},
        ]))
        entry = prices["mageblood"]
        self.assertEqual(entry.divine_value, 400.0)
        self.assertEqual(entry.exalted_value, 120000.0)
        self.assertEqual(entry.chaos_value, 10000.0)

    def test_duplicate_name_picks_most_listed(self):
        # ฐานปกติขายเยอะกว่า Runemastered มาก -> ผู้เล่นน่าจะถือฐานปกติ
        prices = parse_item_response(_item_sample([
            {"name": "Indigon", "baseType": "Runemastered Magus Tiara", "primaryValue": 29.0,
             "listingCount": 3, "corrupted": False},
            {"name": "Indigon", "baseType": "Magus Tiara", "primaryValue": 0.5,
             "listingCount": 743, "corrupted": False},
        ]))
        self.assertEqual(prices["indigon"].divine_value, 0.5)

    def test_non_corrupted_preferred_over_more_listings(self):
        prices = parse_item_response(_item_sample([
            {"name": "Headhunter", "primaryValue": 100.0, "listingCount": 900, "corrupted": True},
            {"name": "Headhunter", "primaryValue": 360.0, "listingCount": 191, "corrupted": False},
        ]))
        self.assertEqual(prices["headhunter"].divine_value, 360.0)

    def test_priced_line_preferred_over_unpriced(self):
        prices = parse_item_response(_item_sample([
            {"name": "Overseer Tablet", "variant": "Magic", "primaryValue": None, "listingCount": 10000},
            {"name": "Overseer Tablet", "variant": "Normal", "primaryValue": 2.5, "listingCount": 6},
        ]))
        self.assertTrue(prices["overseer tablet"].has_market_data)
        self.assertEqual(prices["overseer tablet"].divine_value, 2.5)

    def test_unpriced_only_is_marked_no_data(self):
        prices = parse_item_response(_item_sample([{"name": "Brand New Unique", "primaryValue": None}]))
        self.assertFalse(prices["brand new unique"].has_market_data)

    def test_bad_lines_skipped(self):
        prices = parse_item_response(_item_sample([
            "not a dict", {"primaryValue": 1.0}, {"name": "", "primaryValue": 1.0},
            {"name": "Ingenuity", "primaryValue": 1.0},
        ]))
        self.assertEqual(list(prices), ["ingenuity"])

    def test_non_object_raises(self):
        with self.assertRaises(ValueError):
            parse_item_response("[]")

    def test_variant_keys_per_base(self):
        # ราคาแยกตามฐาน (ใช้กับ Ctrl+C) — ชื่ออย่างเดียวยังได้ฐานยอดนิยมเหมือนเดิม
        prices = parse_item_response(_item_sample([
            {"name": "Indigon", "baseType": "Runemastered Magus Tiara", "primaryValue": 29.0,
             "listingCount": 3, "corrupted": False},
            {"name": "Indigon", "baseType": "Magus Tiara", "primaryValue": 0.5,
             "listingCount": 743, "corrupted": False},
        ]))
        self.assertEqual(prices["indigon"].divine_value, 0.5)
        self.assertEqual(prices[variant_key("Indigon", "Runemastered Magus Tiara")].divine_value, 29.0)
        self.assertEqual(prices[variant_key("Indigon", "Magus Tiara")].divine_value, 0.5)

    def test_corrupted_variant_has_its_own_price(self):
        prices = parse_item_response(_item_sample([
            {"name": "Headhunter", "baseType": "Heavy Belt", "primaryValue": 20.0, "corrupted": True},
            {"name": "Headhunter", "baseType": "Heavy Belt", "primaryValue": 100.0, "corrupted": False},
        ]))
        self.assertEqual(prices[variant_key("Headhunter", "Heavy Belt")].divine_value, 100.0)
        self.assertEqual(prices[variant_key("Headhunter", "Heavy Belt", corrupted=True)].divine_value, 20.0)


class _FakeServer(urllib.request.HTTPSHandler, urllib.request.HTTPHandler):
    """ตอบทุก URL ตามที่กำหนด โดยไม่ต่อเน็ต และจดว่าถูกขอ URL ไหนบ้าง."""

    def __init__(self, status, body=b"", location=None):
        urllib.request.HTTPSHandler.__init__(self)
        self.reply = status, body, location
        self.requested = []

    def _open(self, req):
        self.requested.append(req.full_url)
        status, body, location = self.reply
        headers = email.message.Message()
        if location:
            headers["Location"] = location
        resp = urllib.response.addinfourl(io.BytesIO(body), headers, req.full_url, status)
        resp.msg = ""
        return resp

    https_open = http_open = _open


class TestNetwork(unittest.TestCase):
    def serve(self, *reply, **kw):
        server = _FakeServer(*reply, **kw)
        patch = mock.patch.object(client, "_opener",
                                  urllib.request.build_opener(server, client._NoRedirect))
        patch.start()
        self.addCleanup(patch.stop)
        return server

    def test_redirects_are_never_followed(self):
        server = self.serve(302, location="https://evil.example/x")
        for fetch in (lambda: fetch_type("L", "Currency"), fetch_league_index):
            with self.assertRaisesRegex(PriceFetchError, "HTTP 302"):
                fetch()
        with self.assertRaises(urllib.error.HTTPError):
            open_url(urllib.request.Request("https://poe.ninja/x"), 5)
        self.assertFalse([u for u in server.requested if "evil" in u])

    def test_html_instead_of_json_names_the_category(self):
        self.serve(200, b"<html>just a moment</html>")
        with self.assertRaisesRegex(PriceFetchError, "^Runes: "):
            fetch_type("L", "Runes")


class TestBuildRequest(unittest.TestCase):
    def test_unique_types_use_item_endpoint(self):
        self.assertTrue(build_request("Standard", "UniqueWeapons").full_url.startswith(ITEM_BASE_URL))
        self.assertTrue(build_request("Standard", "Currency").full_url.startswith(BASE_URL))

    def test_exchange_types_come_first(self):
        # ชื่อซ้ำข้ามหมวด หมวดแรกชนะ — ราคา exchange ต้องชนะราคายูนีคแบบคร่าว ๆ
        self.assertEqual(ALL_TYPES[: len(EXCHANGE_TYPES)], EXCHANGE_TYPES)
        self.assertEqual(set(ALL_TYPES), set(EXCHANGE_TYPES) | set(UNIQUE_TYPES))


if __name__ == "__main__":
    unittest.main()
