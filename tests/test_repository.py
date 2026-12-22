"""เทสต์ PriceRepository.fetch — แทน fetch_type ด้วยของปลอม ไม่ยิงเน็ตจริง."""

import os
import sys
import threading
import time
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from poe_price import repository
from poe_price.client import PriceFetchError, variant_key
from poe_price.models import PriceEntry
from poe_price.repository import PriceRepository


def _fake_fetch(data):
    def fetch(league, exchange_type, timeout):
        value = data[exchange_type]
        if isinstance(value, Exception):
            raise value
        return value
    return fetch


class TestFetchMerge(unittest.TestCase):
    def test_earlier_type_wins_on_duplicate_name(self):
        # exchange (มาก่อน) ต้องชนะยูนีคแบบคร่าว ๆ ที่ชื่อชนกัน ไม่ว่า thread ไหนเสร็จก่อน
        data = {
            "Fragments": {"shared name": PriceEntry(1.0, 1.0, 1.0)},
            "UniqueTablets": {"shared name": PriceEntry(99.0, 99.0, 99.0),
                              "only unique": PriceEntry(2.0, 2.0, 2.0)},
        }
        repo = PriceRepository(league="X", types=("Fragments", "UniqueTablets"))
        with mock.patch.object(repository, "fetch_type", _fake_fetch(data)):
            snap = repo.fetch()
        self.assertEqual(snap.prices["shared name"].divine_value, 1.0)
        self.assertEqual(snap.prices["only unique"].divine_value, 2.0)

    def test_variant_keys_go_to_snapshot_variants(self):
        data = {"UniqueArmours": {"indigon": PriceEntry(0.5, 1, 1),
                                  variant_key("Indigon", "Magus Tiara"): PriceEntry(0.5, 1, 1)}}
        repo = PriceRepository(league="X", types=("UniqueArmours",))
        with mock.patch.object(repository, "fetch_type", _fake_fetch(data)):
            snap = repo.fetch()
        self.assertEqual(list(snap.prices), ["indigon"])  # OCR ไม่เห็น key แยกฐาน
        self.assertIn(variant_key("Indigon", "Magus Tiara"), snap.variants)

    def test_failed_type_skipped(self):
        data = {
            "Currency": {"divine orb": PriceEntry(1.0, 300.0, 25.0)},
            "UniqueWeapons": PriceFetchError("UniqueWeapons: HTTP 404"),
        }
        repo = PriceRepository(league="X", types=("Currency", "UniqueWeapons"))
        with mock.patch.object(repository, "fetch_type", _fake_fetch(data)):
            snap = repo.fetch()
        self.assertEqual(list(snap.prices), ["divine orb"])
        self.assertEqual(snap.failed, ("UniqueWeapons",))


class TestRefresh(unittest.TestCase):
    """ราคาชุดหนึ่งมาจากลีกเดียวเสมอ และหมวดที่ดึงพลาดไม่ทำให้ราคาที่มีอยู่หาย."""

    def setUp(self):
        self.data = {
            "Currency": {"divine orb": PriceEntry(1.0, 300.0, 25.0), "shared": PriceEntry(1.0, 1.0)},
            "UniqueWeapons": {"shared": PriceEntry(99.0, 99.0)},
        }
        self.repo = PriceRepository(league="Old", types=("Currency", "UniqueWeapons"))
        for patch in (mock.patch.object(repository, "fetch_type", self._fetch), mock.patch("builtins.print")):
            patch.start()
            self.addCleanup(patch.stop)
        self.block = {}   # ลีก -> Event ที่ต้องรอก่อนตอบ
        self.repo.fetch()

    def _fetch(self, league, exchange_type, timeout):
        if league in self.block:
            self.block[league].wait(5)
        return _fake_fetch(self.data)(league, exchange_type, timeout)

    def test_failed_category_keeps_its_previous_prices(self):
        for bad in (PriceFetchError("Currency: HTTP 503"), {}):
            self.data["Currency"] = bad
            snap = self.repo.fetch()
            self.assertEqual(snap.failed, ("Currency",))
            self.assertEqual(snap.prices["divine orb"].exalted_value, 300.0)
            self.assertEqual(snap.prices["shared"].divine_value, 1.0)  # ยูนีคไม่แย่งชื่อไป

    def test_total_failure_keeps_prices_and_time(self):
        before = self.repo.snapshot
        self.data = {t: PriceFetchError("down") for t in self.data}
        snap = self.repo.fetch()
        self.assertEqual((snap.prices, snap.fetched_at), (before.prices, before.fetched_at))
        self.assertEqual(snap.failed, self.repo.types)

    def test_changing_league_drops_old_prices_even_if_fetch_fails(self):
        self.repo.league = "New"
        self.assertEqual(self.repo.item_count, 0)
        self.data = {t: PriceFetchError("down") for t in self.data}
        snap = self.repo.fetch()
        self.assertEqual((snap.league, snap.item_count, snap.fetched_at), ("New", 0, None))

    def test_late_result_of_old_league_is_discarded(self):
        self.block["Old"] = threading.Event()
        results = []
        slow = threading.Thread(target=lambda: results.append(self.repo.fetch()))
        slow.start()
        while self.repo._started < 2:
            time.sleep(0.001)
        self.repo.league = "New"
        new = self.repo.fetch()
        self.block["Old"].set()
        slow.join(5)
        self.assertEqual(results, [None])
        self.assertIs(self.repo.snapshot, new)

    def test_stop_during_fetch_prevents_the_next_refresh(self):
        self.block["Old"] = threading.Event()
        worker = threading.Thread(target=self.repo.start_auto_refresh, args=(0.01,))
        worker.start()
        while self.repo._started < 2:
            time.sleep(0.001)
        self.repo.stop()
        self.block["Old"].set()
        worker.join(5)
        time.sleep(0.05)
        self.assertEqual(self.repo._started, 2)


if __name__ == "__main__":
    unittest.main()
