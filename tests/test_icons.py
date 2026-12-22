"""ทดสอบคลังไอคอน: โหลด/แคช (offline ล้วน — ปลอม network กับตัวถอดรหัส)."""

import io
import os
import tempfile
import time
import unittest
import urllib.error
from unittest import mock

from poe_price import icons
from poe_price.icon_match import CELL, COARSE
from poe_price.icons import IconStore, download

NINJA = "https://assets.poe.ninja/{}.webp"
CDN = "https://web.poecdn.com/{}.png"


def cached(url):
    """ไฟล์ cache ของช่องเดียว; สีขึ้นกับ url เพื่อให้แต่ละรูปต่างกัน."""
    seed = sum(url.encode()) % 251
    pixels = bytes((x * 7 + seed) % 256 if x % 4 != 3 else 255 for x in range(CELL * CELL * 4))
    return bytes((1, 1)) + pixels + bytes(COARSE * COARSE * 4)


class Response:
    def __init__(self, body, headers):
        self.body, self.headers = body, headers

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False

    def read(self, n):
        return self.body[:n]


class TestDownload(unittest.TestCase):
    URL = NINJA.format("x")

    def get(self, body, headers):
        with mock.patch.object(icons, "open_url", lambda req, timeout: Response(body, headers)):
            return download(self.URL)

    def test_short_body_is_an_error(self):
        with self.assertRaises(OSError):
            self.get(b"half", {"Content-Length": "10"})

    def test_complete_body_with_or_without_length(self):
        self.assertEqual(self.get(b"whole", {"Content-Length": "5"}), b"whole")
        self.assertEqual(self.get(b"whole", {}), b"whole")


class StoreTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = folder.name
        self.calls = []
        patcher = mock.patch("builtins.print")
        patcher.start()
        self.addCleanup(patcher.stop)

    def store(self, error=lambda url: None):
        def fetch(url):
            self.calls.append(url)
            if (exc := error(url)) is not None:
                raise exc
            return url.encode()

        return IconStore(self.folder, fetch, lambda raw: cached(raw.decode()))

    def put(self, name, age_days=0.0):
        path = os.path.join(self.folder, name)
        with open(path, "wb") as f:
            f.write(b"x")
        then = time.time() - age_days * 86400
        os.utime(path, (then, then))
        return name


class TestFailures(StoreTest):
    def test_failed_counts_the_last_load_and_progress_counts_successes(self):
        urls = [NINJA.format(n) for n in range(30)]
        broken = set(urls[:4])
        down = lambda url: ValueError("bad") if url in broken else None  # noqa: E731
        store, progress = self.store(down), []
        self.assertEqual(len(store.load(urls, lambda done, total: progress.append((done, total)))), 26)
        self.assertEqual((store.failed, progress[-1]), (4, (26, 30)))
        broken.clear()
        self.assertEqual(len(store.load(urls)), 30)
        self.assertEqual(store.failed, 0)

    def test_url_outside_allowed_hosts_counts_as_missing(self):
        store = self.store()
        store.load([NINJA.format(1), "https://evil.com/x.png"])
        self.assertEqual(store.failed, 1)

    def test_dead_host_is_abandoned_and_the_other_still_loads(self):
        dead = [NINJA.format(n) for n in range(100)]
        alive = [CDN.format(n) for n in range(20)]
        for error in (TimeoutError(), urllib.error.URLError("refused")):
            self.calls.clear()
            with tempfile.TemporaryDirectory() as self.folder:
                store = self.store(lambda url: error if "ninja" in url else None)
                self.assertEqual(len(store.load(dead + alive)), 20)
                self.assertEqual(store.failed, 100)
            tried = sum("ninja" in url for url in self.calls)
            self.assertLessEqual(tried, icons._HOST_STRIKES + icons._WORKERS)

    def test_missing_icons_do_not_abandon_the_host(self):
        urls = [NINJA.format(n) for n in range(40)]
        gone = {url: urllib.error.HTTPError(url, 404, "Not Found", None, io.BytesIO()) for url in urls[:-1]}
        for error in gone.values():
            self.addCleanup(error.close)
        store = self.store(gone.get)
        self.assertEqual(len(store.load(urls)), 1)
        self.assertEqual((store.failed, len(self.calls)), (39, 40))


class TestCacheFiles(StoreTest):
    URL = NINJA.format("x")

    def test_cache_of_the_old_naming_is_fetched_again(self):
        store = self.store()
        new = os.path.basename(store._path(self.URL))
        old = new.replace(".v2.bgra", ".bgra")
        with open(os.path.join(self.folder, old), "wb") as f:
            f.write(cached(self.URL))
        store.load([self.URL])
        self.assertEqual(self.calls, [self.URL])
        self.assertEqual(os.listdir(self.folder), [new])

    def test_old_unwanted_files_are_removed_after_a_complete_load(self):
        store = self.store()
        other = os.path.basename(store._path(NINJA.format("other")))
        recent = os.path.basename(store._path(NINJA.format("recent")))
        store.load([self.URL])
        wanted = os.path.basename(store._path(self.URL))
        os.utime(store._path(self.URL), (0, 0))
        self.put(other, age_days=31)
        self.put(other + ".tmp", age_days=1)
        keep = {wanted, self.put(recent, age_days=2), self.put("notes.txt", age_days=400)}
        store.load([self.URL])
        self.assertEqual(set(os.listdir(self.folder)), keep)

    def test_nothing_is_pruned_when_something_failed(self):
        store = self.store(lambda url: OSError("offline"))
        stale = self.put(os.path.basename(store._path(NINJA.format("other"))), age_days=90)
        store.load([self.URL])
        self.assertEqual(os.listdir(self.folder), [stale])


if __name__ == "__main__":
    unittest.main()
