"""ทดสอบโหมดจำรูป (offline ล้วน — ไอคอนและหน้าจอสร้างขึ้นเอง ไม่ใช้รูปจากเกม)."""

import os
import random
import tempfile
import unittest

from poe_price.capture import Capture
from poe_price.client import parse_item_response, parse_response
from poe_price.config import AppConfig
from poe_price.icon_match import (CELL, COARSE, NORMAL, SINGLE, SMALL, Grid, IconLibrary, IconTemplate, find_grids, find_slots,
                                  match_grid, shrink)
from poe_price.icon_scan import IconRow, by_tier, crop, fmt_compact, icon_index, pick_grids, scan_icons
from poe_price.icons import IconStore, allowed, cell_shape, download
from poe_price.models import PriceEntry, PriceSnapshot


def make_icon(key, w=1, h=1, seed=0):
    """ไอคอนสุ่ม: ก้อนสีขนาด 4px บนพื้นใส (ขอบใส 4px ให้เห็นพื้นหลังช่อง)."""
    rnd = random.Random(seed)
    pw, ph = w * CELL, h * CELL
    blocks = {}
    px = bytearray()
    for y in range(ph):
        for x in range(pw):
            if 4 <= x < pw - 4 and 4 <= y < ph - 4:
                b = blocks.setdefault((x // 4, y // 4), [rnd.randrange(256) for _ in range(3)])
                px += bytes((*b, 255))
            else:
                px += b"\0\0\0\0"
    return IconTemplate(key, w, h, bytes(px))


class Screen:
    """หน้าจอจำลอง: พื้นมืด + ตารางเส้นน้ำตาล + ของในช่อง."""

    def __init__(self, w, h):
        self.w, self.h = w, h
        self.px = bytearray(bytes((10, 12, 14, 255)) * (w * h))

    def rect(self, x, y, w, h, bgr):
        for j in range(y, y + h):
            self.px[(j * self.w + x) * 4:(j * self.w + x + w) * 4] = bytes((*bgr, 255)) * w

    def grid(self, x, y, cols, rows, items=()):
        for icon, i, j in items:
            self.rect(x + i * CELL, y + j * CELL, icon.w * CELL, icon.h * CELL, (52, 6, 6))
        for i in range(cols + 1):
            self.rect(x + i * CELL, y, 1, rows * CELL + 1, (30, 52, 62))
        for j in range(rows + 1):
            self.rect(x, y + j * CELL, cols * CELL + 1, 1, (30, 52, 62))
        for icon, i, j in items:
            self.paste(icon, x + i * CELL, y + j * CELL)

    def paste(self, icon, x, y):
        pw = icon.w * CELL
        for j in range(icon.h * CELL):
            for i in range(pw):
                s = (j * pw + i) * 4
                if icon.pixels[s + 3]:
                    d = ((y + j) * self.w + x + i) * 4
                    self.px[d:d + 3] = icon.pixels[s:s + 3]

    @property
    def pixels(self):
        return bytes(self.px)


class TestFindGrids(unittest.TestCase):
    def test_finds_two_grids_at_different_offsets(self):
        s = Screen(900, 520)
        s.grid(21, 40, 12, 9)
        s.grid(450, 75, 12, 5)
        grids = find_grids(s.pixels, s.w, s.h)
        self.assertEqual({(g.cols, g.rows) for g in grids}, {(12, 9), (12, 5)})
        for g in grids:
            want = (21, 40) if g.rows == 9 else (450, 75)
            self.assertLessEqual(abs(g.x - want[0]), 1)
            self.assertLessEqual(abs(g.y - want[1]), 1)

    def test_measures_real_pitch_when_scale_is_slightly_off(self):
        # ขนาดหน้าต่างคลาดเล็กน้อย -> ช่องห่างกัน 32.3px แทน 32 ช่องท้ายต้องไม่เหลื่อม
        s = Screen(520, 260)
        for i in range(13):
            s.rect(round(30 + i * 32.3), 40, 1, 162, (30, 52, 62))
        for j in range(6):
            s.rect(30, round(40 + j * 32.3), 389, 1, (30, 52, 62))
        (grid,) = find_grids(s.pixels, s.w, s.h)
        self.assertEqual((grid.cols, grid.rows), (12, 5))
        x, y = grid.cell(11, 4)
        self.assertLessEqual(abs(x - (30 + 11 * 32.3)), 1.5)
        self.assertLessEqual(abs(y - (40 + 4 * 32.3)), 1.5)

    def test_no_grid_on_plain_or_noisy_screen(self):
        plain = Screen(400, 300)
        self.assertEqual(find_grids(plain.pixels, 400, 300), [])
        noise = random.Random(1).randbytes(400 * 300 * 4)
        self.assertEqual(find_grids(noise, 400, 300), [])


class TestMatchGrid(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.icons = [make_icon(f"small{n}", seed=n) for n in range(6)]
        cls.icons += [make_icon(f"armour{n}", 2, 3, seed=50 + n) for n in range(3)]
        cls.library = IconLibrary(cls.icons)

    def scan(self, items, library=None):
        s = Screen(440, 260)
        s.grid(20, 30, 12, 6, items)
        hits = match_grid(s.pixels, s.w, s.h, Grid(20, 30, 12, 6), library or self.library)
        return {((h.x - 20) // CELL, (h.y - 30) // CELL): h.icons for h in hits}

    def test_identifies_single_and_multi_cell_items(self):
        found = self.scan([(self.icons[2], 0, 0), (self.icons[7], 1, 0), (self.icons[4], 5, 4)])
        self.assertEqual(found, {(0, 0): ("small2",), (1, 0): ("armour1",), (5, 4): ("small4",)})

    def test_unknown_item_is_not_guessed(self):
        self.assertEqual(self.scan([(make_icon("stranger", seed=999), 3, 3)]), {})

    def test_tiny_picture_is_not_seen_inside_a_larger_item(self):
        """รูปเล็กจิ๋วบังเอิญเข้ากับลายบนชุดเกราะ (เคยขึ้นเป็น Breach Splinter บนหมวกของผู้เล่นจริง)."""
        armour = make_icon("unlisted", 2, 2, seed=31)
        px = bytearray(CELL * CELL * 4)
        for y in range(4, 14):  # ชิ้นเล็กที่ตัดมาจากเกราะ แต่เพี้ยนเล็กน้อย
            for x in range(16, 26):
                s, d = (y * 2 * CELL + x) * 4, (y * CELL + x) * 4
                noise = 70 if (x // 2 + y // 2) % 2 else 0
                px[d:d + 4] = bytes((*(min(255, v + noise) for v in armour.pixels[s:s + 3]), 255))
        splinter = IconTemplate("splinter", 1, 1, bytes(px))
        self.assertEqual(self.scan([(armour, 2, 2)], IconLibrary([*self.icons, splinter])), {})

    def test_roman_numeral_gives_the_tier(self):
        for strokes, tier in ((0, 1), (2, 2), (3, 3)):
            s = Screen(440, 260)
            s.grid(20, 30, 12, 6, [(self.icons[3], 4, 2)])
            for k in range(strokes):
                s.rect(20 + 4 * CELL + 27 - 2 * k, 30 + 2 * CELL + 18, 1, 8, (225, 225, 225))
            (hit,) = match_grid(s.pixels, s.w, s.h, Grid(20, 30, 12, 6), self.library)
            self.assertEqual((hit.icons, hit.tier), (("small3",), tier))

    def test_small_cells_with_a_number_across_the_picture(self):
        s = Screen(860, 860)
        s.grid(20, 30, 24, 24, [(self.icons[n], n, 2 * n) for n in range(6)])
        for n in range(6):  # เลขหลักเดียว ขาวขอบดำ กลางช่องฝั่งซ้าย
            x, y = 20 + n * CELL, 30 + 2 * n * CELL
            s.rect(x + 8, y + 9, 6, 14, (0, 0, 0))
            s.rect(x + 10, y + 10, 2, 11, (255, 255, 255))
        hits = match_grid(s.pixels, s.w, s.h, Grid(20, 30, 24, 24), self.library, SMALL)
        self.assertEqual({((h.x - 20) // CELL, (h.y - 30) // CELL): h.icons for h in hits},
                         {(n, 2 * n): (f"small{n}",) for n in range(6)})

    def test_small_cell_mostly_covered_by_a_number_needs_a_better_match(self):
        """ของที่คล้าย small2 แต่ไม่ใช่: เลขหลักเดียวยังพอเชื่อได้ เลขบังเกือบครึ่งช่อง = เว้นว่าง."""
        rnd = random.Random(0)
        px = bytearray(self.icons[2].pixels)
        for at in range(0, len(px), 4):
            if px[at + 3]:
                px[at:at + 3] = bytes(max(0, min(255, v + rnd.randint(-110, 110))) for v in px[at:at + 3])
        lookalike = IconTemplate("lookalike", 1, 1, bytes(px))
        found = []
        for digits in (1, 3):
            s = Screen(860, 860)
            s.grid(20, 30, 24, 24, [(lookalike, 0, 0)])
            s.rect(28, 39, 6 * digits, 14, (0, 0, 0))
            for k in range(digits):
                s.rect(30 + 6 * k, 40, 2, 11, (255, 255, 255))
            hits = match_grid(s.pixels, s.w, s.h, Grid(20, 30, 24, 24), self.library, SMALL)
            found.append([(h.icons, h.score) for h in hits])
        self.assertEqual([[k for k, _ in f] for f in found], [[("small2",)], []])

    def test_empty_cells_give_nothing(self):
        self.assertEqual(self.scan([]), {})

    def test_three_digit_stack_number_does_not_hide_item(self):
        icon = self.icons[3]
        s = Screen(440, 260)
        s.grid(20, 30, 12, 6, [(icon, 0, 0)])
        s.rect(22, 32, 17, 9, (255, 255, 255))  # แทนเลข 460 มุมซ้ายบน
        hits = match_grid(s.pixels, s.w, s.h, Grid(20, 30, 12, 6), self.library)
        self.assertEqual([h.icons for h in hits], [(icon.key,)])

    def test_reserved_item_with_gold_frame_and_badge(self):
        """ของที่จองไว้ใน Ritual: กรอบทองรอบช่อง + ตราวงกลมมุมขวาล่าง."""
        icon = self.icons[5]
        s = Screen(440, 260)
        s.grid(20, 30, 12, 6, [(icon, 4, 2)])
        x, y = 20 + 4 * CELL, 30 + 2 * CELL
        gold = (40, 130, 180)
        for rect in ((x + 1, y + 1, 30, 2), (x + 1, y + 29, 30, 2), (x + 1, y + 1, 2, 30), (x + 29, y + 1, 2, 30),
                     (x + 20, y + 20, 11, 11)):
            s.rect(*rect, gold)
        hits = match_grid(s.pixels, s.w, s.h, Grid(20, 30, 12, 6), self.library)
        self.assertEqual([h.icons for h in hits], [(icon.key,)])

    def test_more_identical_icons_than_the_shortlist_are_all_reported(self):
        base = self.icons[0]
        twins = [IconTemplate(f"twin{n}", 1, 1, base.pixels) for n in range(12)]
        library = IconLibrary([*self.icons, *twins])
        self.assertEqual(set(self.scan([(base, 0, 0)], library)[0, 0]), {"small0", *(t.key for t in twins)})
        self.assertEqual(len(library), len(self.icons) + len(twins))

    def test_large_item_whose_art_hides_its_first_cell(self):
        for w, h in ((2, 3), (2, 1)):
            icon = make_icon("hider", w, h, seed=77)
            px = bytearray(icon.pixels)
            rnd = random.Random(5)
            for y in range(0, CELL, 4):
                for x in range(0, CELL, 4):
                    block = bytes((rnd.randrange(256), rnd.randrange(256), rnd.randrange(256), 255)) * 4
                    for k in range(4):
                        at = ((y + k) * w * CELL + x) * 4
                        px[at:at + 16] = block
            icon = IconTemplate("hider", w, h, bytes(px))
            found = self.scan([(icon, 3, 2), (self.icons[1], 8, 0)], IconLibrary([*self.icons, icon]))
            self.assertEqual(found, {(3, 2): ("hider",), (8, 0): ("small1",)}, (w, h))

    def test_lookalikes_that_differ_only_beside_the_number(self):
        """ขวดสองใบต่างกันแค่ฝา: เลขหลักเดียวไม่บังฝา ต้องแยกออก; เลขสามหลักบังฝามิด ต้องบอกว่าแยกไม่ออก."""
        base = self.icons[0]
        px = bytearray(base.pixels)
        for y in range(4, 11):
            for x in range(10, 18):
                px[(y * CELL + x) * 4:(y * CELL + x) * 4 + 3] = bytes(255 - v for v in px[(y * CELL + x) * 4:(y * CELL + x) * 4 + 3])
        twin = IconTemplate("other-cap", 1, 1, bytes(px))
        library = IconLibrary([*self.icons, twin])
        for digits, expected in ((1, {"other-cap"}), (3, {"other-cap", "small0"})):
            s = Screen(440, 260)
            s.grid(20, 30, 12, 6, [(twin, 2, 1)])
            x, y = 20 + 2 * CELL, 30 + CELL
            s.rect(x + 1, y + 1, 6 * digits, 10, (0, 0, 0))
            for k in range(digits):
                s.rect(x + 3 + 6 * k, y + 2, 2, 8, (255, 255, 255))
            (hit,) = match_grid(s.pixels, s.w, s.h, Grid(20, 30, 12, 6), library)
            self.assertEqual(set(hit.icons), expected, digits)

    def test_near_identical_icons_are_reported_together(self):
        base = self.icons[0]
        twin = IconTemplate("twin", 1, 1, base.pixels)
        found = self.scan([(base, 0, 0)], IconLibrary([*self.icons, twin]))
        self.assertEqual(set(found[0, 0]), {"small0", "twin"})

    def test_item_in_a_grid_flush_with_the_screen_edge(self):
        for x, y in ((0, 0), (640 - 12 * CELL - 1, 360 - 5 * CELL - 1)):
            with self.subTest(x=x, y=y):
                s = Screen(640, 360)
                s.grid(x, y, 12, 5, [(self.icons[0], 0, 0), (self.icons[1], 11, 4)])
                hits = match_grid(s.pixels, s.w, s.h, Grid(x, y, 12, 5), self.library)
                self.assertEqual({(h.x, h.y, h.icons) for h in hits},
                                 {(x, y, (self.icons[0].key,)),
                                  (x + 11 * CELL, y + 4 * CELL, (self.icons[1].key,))})

    def test_offset_of_two_pixels_is_tolerated(self):
        s = Screen(440, 260)
        s.grid(20, 30, 12, 6, [(self.icons[1], 2, 2)])
        hits = match_grid(s.pixels, s.w, s.h, Grid(22, 29, 12, 6), self.library)
        self.assertEqual([h.icons for h in hits], [("small1",)])


class TestIconPrices(unittest.TestCase):
    def row(self, *entries):
        return IconRow(0, 0, 1, 1, tuple(str(i) for i in range(len(entries))), entries, 1.0, (0, 0))

    def test_single_price(self):
        self.assertEqual(self.row(PriceEntry(2.0, 600.0, 50.0)).price("divine"), (2.0, True))

    def test_shared_icon_shows_lowest_and_unsure(self):
        r = self.row(PriceEntry(2.0, 600.0), PriceEntry(0.5, 150.0))
        self.assertEqual(r.price("exalted"), (150.0, False))

    def test_shared_icon_with_similar_price_is_sure(self):
        self.assertEqual(self.row(PriceEntry(1.0, 1.0), PriceEntry(1.1, 1.1)).price("divine"), (1.0, True))

    def test_no_market_data(self):
        none = PriceEntry(0.0, 0.0, has_market_data=False)
        self.assertIsNone(self.row(none).price("divine"))
        self.assertEqual(self.row(none, PriceEntry(1.0, 1.0)).price("divine"), (1.0, False))

    def test_missing_rate_for_unit(self):
        no_chaos = PriceEntry(1.0, 1.0, None)
        self.assertIsNone(self.row(no_chaos).price("chaos"))
        self.assertEqual(self.row(no_chaos, PriceEntry(1.0, 1.0, 2.0)).price("chaos"), (2.0, False))

    def test_similarity_is_judged_in_the_shown_unit(self):
        r = self.row(PriceEntry(None, 0.04), PriceEntry(None, 0.09))
        self.assertEqual(r.price("exalted"), (0.04, False))

    def test_fmt_compact_stays_short(self):
        cases = {134054: "134k", 414.9: "415", 29.14: "29.1", 1.5: "1.5", 0.123: "0.12", 0.05: "0.05",
                 0.04: "0.04", 0.0003: "<.01", 0: "<.01"}
        for value, text in cases.items():
            self.assertEqual(fmt_compact(value), text)

    def test_index_groups_by_icon_and_uses_unique_bases(self):
        e = lambda v, icon: PriceEntry(v, v, v, icon=icon)  # noqa: E731
        snap = PriceSnapshot(
            prices={"chaos orb": e(1, "c"), "perfect chaos orb": e(9, "c"), "indigon": e(2, "i"),
                    "no picture": PriceEntry(1, 1, 1)},
            keys_by_length={},
            variants={"indigon|magus tiara": e(2, "i"), "indigon|runemastered": e(29, "i")})
        index = icon_index(snap)
        self.assertEqual(set(index["c"]), {"chaos orb", "perfect chaos orb"})
        self.assertEqual(set(index["i"]), {"indigon|magus tiara", "indigon|runemastered"})
        self.assertEqual(set(index), {"c", "i"})


class TestIconLinks(unittest.TestCase):
    def test_exchange_and_unique_responses_keep_icon(self):
        ex = parse_response('{"items":[{"id":"a","name":"Chaos Orb","image":"u1"}],'
                            '"lines":[{"id":"a","primaryValue":1}]}')
        self.assertEqual(ex["chaos orb"].icon, "u1")
        un = parse_item_response('{"lines":[{"name":"Indigon","baseType":"Tiara","icon":"u2","primaryValue":1}]}')
        self.assertEqual({e.icon for e in un.values()}, {"u2"})

    def test_only_two_https_hosts_are_allowed(self):
        self.assertTrue(allowed("https://assets.poe.ninja/a.webp"))
        self.assertTrue(allowed("https://web.poecdn.com/a.png"))
        for bad in ("http://web.poecdn.com/a.png", "https://evil.com/a.png", "file:///c:/a.png",
                    "https://web.poecdn.com.evil.com/a.png", "https://web.poecdn.com@evil.com/a.png"):
            self.assertFalse(allowed(bad))
            with self.assertRaises(ValueError):
                download(bad)

    def test_cell_shape(self):
        for size, want in {(47, 47): (1, 1), (94, 141): (2, 3), (47, 189): (1, 4), (188, 47): (4, 1),
                           (108, 108): (1, 1), (80, 80): (1, 1), (212, 420): (2, 4), (316, 212): (3, 2)}.items():
            self.assertEqual(cell_shape(*size), want)


class TestIconStore(unittest.TestCase):
    URL = "https://assets.poe.ninja/x.webp"

    def data(self):
        px = make_icon("x", seed=3).pixels
        return bytes((1, 1)) + px + shrink(px, CELL, CELL, CELL // COARSE)

    def test_downloads_once_then_reads_from_disk(self):
        calls = []

        def fetch(url):
            calls.append(url)
            return b"raw"

        with tempfile.TemporaryDirectory() as folder:
            urls = [self.URL, self.URL, "https://evil.com/x.png"]
            self.assertEqual(len(IconStore(folder, fetch, lambda raw: self.data()).load(urls)), 1)
            self.assertEqual(len(IconStore(folder, fetch, lambda raw: self.data()).load(urls)), 1)
        self.assertEqual(calls, [self.URL])

    def test_failed_and_corrupt_files_are_retried(self):
        with tempfile.TemporaryDirectory() as folder:
            def broken(url):
                raise OSError("offline")

            store = IconStore(folder, broken, lambda raw: self.data())
            self.assertEqual(len(store.load([self.URL])), 0)
            self.assertEqual(store.failed, 1)
            with open(store._path(self.URL), "wb") as f:
                f.write(b"\x01\x01half")
            self.assertEqual(len(IconStore(folder, lambda u: b"", lambda raw: self.data()).load([self.URL])), 1)


class TestScanIcons(unittest.TestCase):
    def test_crop(self):
        s = Screen(6, 4)
        s.rect(2, 1, 2, 2, (1, 2, 3))
        c = crop(Capture(s.pixels, 6, 4), 2, 1, 2, 2)
        self.assertEqual(c.pixels, bytes((1, 2, 3, 255)) * 4)

    def test_pick_grids_keeps_best_fitting_cell_size(self):
        ritual = (Grid(10, 10, 12, 9, 32.0, 32.0), None, 1.0, NORMAL)
        ritual_wrong_scale = (Grid(10, 10, 12, 9, 31.5, 31.6), None, 0.975, NORMAL)
        bag_partial = (Grid(500, 10, 7, 5, 32.4, 32.4), None, 1.0, NORMAL)
        bag = (Grid(488, 10, 12, 5, 32.0, 32.0), None, 0.975, NORMAL)
        picked = pick_grids([ritual, bag_partial, ritual_wrong_scale, bag])
        self.assertEqual({id(p) for p in picked}, {id(ritual), id(bag)})

    def test_blank_screen_has_no_grid(self):
        s = Screen(640, 360)
        self.assertEqual(scan_icons(Capture(s.pixels, 640, 360), IconLibrary(), {}), (0, []))


def paste(screen, canvas, factor, left, top):
    """วาง canvas ลงบน screen ที่ (left, top) ย่อ/ขยาย factor เท่า (เฉลี่ยสีตามพื้นที่ เหมือนที่เกมวาด)."""
    source = canvas.pixels
    for y in range(int(canvas.h * factor)):
        ys = range(int(y / factor), max(int(y / factor) + 1, min(canvas.h, round((y + 1) / factor))))
        for x in range(int(canvas.w * factor)):
            xs = range(int(x / factor), max(int(x / factor) + 1, min(canvas.w, round((x + 1) / factor))))
            at = ((top + y) * screen.w + left + x) * 4
            n = len(ys) * len(xs)
            screen.px[at:at + 3] = bytes(sum(source[(b * canvas.w + a) * 4 + c] for b in ys for a in xs) // n
                                         for c in range(3))


def upscaled(canvas, factor, left, top, width, height):
    """จอ width x height ที่วางภาพ canvas ขยาย factor เท่า โดยมุมซ้ายบนอยู่ที่ (left, top);
    ค่าติดลบ = หน้าต่างล้นออกนอกจอ."""
    screen, source = Screen(width, height), canvas.pixels
    columns = [min(canvas.w - 1, int((x + 0.5) / factor)) * 4 for x in range(round(canvas.w * factor))]
    x0, x1 = max(0, -left), min(len(columns), width - left)
    rows = {}
    for y in range(max(0, -top), min(round(canvas.h * factor), height - top)):
        sy = min(canvas.h - 1, int((y + 0.5) / factor))
        if sy not in rows:
            base = sy * canvas.w * 4
            rows[sy] = b"".join(source[base + c:base + c + 4] for c in columns[x0:x1])
        at = ((top + y) * width + left + x0) * 4
        screen.px[at:at + len(rows[sy])] = rows[sy]
    return Capture(screen.pixels, width, height)


class TestSlots(unittest.TestCase):
    """แท็บเงิน: ช่องเดี่ยวมีกรอบ วางห่างกัน ไม่เป็นตาราง."""

    def screen(self, filled, dim=()):
        s = Screen(700, 656)
        for x, y in (*filled, *dim):
            s.rect(x - 2, y - 2, CELL + 4, CELL + 4, (60, 90, 110))
            s.rect(x, y, CELL, CELL, (52, 6, 6) if (x, y) in filled else (12, 20, 28))
        return s

    def test_finds_filled_slots_only(self):
        filled, dim = [(40, 60), (77, 60), (200, 101), (200, 300)], [(114, 60), (240, 101)]
        s = self.screen(filled, dim)
        slots = find_slots(s.pixels, s.w, s.h, [])
        self.assertEqual(slots.cols, len(filled))
        for x, y in filled:
            self.assertTrue(any(abs(x - a) <= 2 and abs(y - b) <= 2 for a, b in slots.corners), (x, y))

    def test_ignores_cells_of_a_known_grid(self):
        s = self.screen([(40, 60), (77, 60)])
        self.assertIsNone(find_slots(s.pixels, s.w, s.h, [Grid(30, 50, 4, 4)]))

    def test_lone_blue_square_in_the_scenery_is_not_a_slot(self):
        s = self.screen([(40, 60), (77, 60), (300, 400)])
        self.assertEqual(find_slots(s.pixels, s.w, s.h, []).cols, 2)

    def test_faded_picture_of_a_missing_item_is_not_priced(self):
        icon = make_icon("c", seed=1)
        at = [(40, 60), (77, 60)]
        s = self.screen(at)
        s.paste(icon, *at[0])
        faded = bytearray(icon.pixels)
        for i in range(0, len(faded), 4):
            faded[i:i + 3] = bytes((v * 4 + b * 6) // 10 for v, b in zip(faded[i:i + 3], (52, 6, 6)))
        s.paste(IconTemplate("faded", 1, 1, bytes(faded)), *at[1])
        slots = find_slots(s.pixels, s.w, s.h, [])
        self.assertEqual(slots.cols, 2)
        (hit,) = match_grid(s.pixels, s.w, s.h, slots, IconLibrary([icon]), SINGLE)
        self.assertLess(hit.x, 60)

    def test_currency_tab_through_scan_icons(self):
        icons = [make_icon(f"c{n}", seed=n) for n in range(4)]
        at = [(40, 60), (77, 60), (200, 101), (200, 300)]
        s = self.screen(at)
        for icon, (x, y) in zip(icons, at):
            s.paste(icon, x, y)
        # c1 ใช้รูปเดียวกันทั้งสามขั้น และในช่องเขียน II
        for k in range(2):
            s.rect(77 + 27 - 2 * k, 60 + 18, 1, 8, (225, 225, 225))
        entry = PriceEntry(1.0, 1.0)
        index = {icon.key: {icon.key: entry} for icon in icons}
        index["c1"] = {"exalted orb": entry, "greater exalted orb": entry, "perfect exalted orb": entry}
        found, rows = scan_icons(upscaled(s, 52.67 / CELL, 0, 0, 1152, 1080), IconLibrary(icons), index)
        self.assertEqual(found, 1)
        self.assertEqual(sorted(r.names for r in rows), [("c0",), ("c2",), ("c3",), ("greater exalted orb",)])


class TestByTier(unittest.TestCase):
    def test_keeps_the_matching_tier_only(self):
        orbs = {name: PriceEntry(1.0, 1.0) for name in ("chaos orb", "greater chaos orb", "perfect chaos orb")}
        self.assertEqual([list(by_tier(orbs, t)) for t in (1, 2, 3)],
                         [["chaos orb"], ["greater chaos orb"], ["perfect chaos orb"]])
        self.assertEqual(by_tier(orbs, 0), orbs)  # อ่านขั้นไม่ได้ -> ยังเป็นได้ทุกขั้น

    def test_leaves_unrelated_names_alone(self):
        pair = {"greater storm rune": PriceEntry(1.0, 1.0), "storm rune": PriceEntry(1.0, 1.0), "x": PriceEntry(1.0, 1.0)}
        self.assertEqual(by_tier(pair, 1), pair)
        runes = {"greater storm rune": PriceEntry(1.0, 1.0), "storm rune": PriceEntry(1.0, 1.0)}
        self.assertEqual(by_tier(runes, 1), runes)
        single = {"greater storm rune": PriceEntry(1.0, 1.0)}
        self.assertEqual(by_tier(single, 1), single)


class TestScanPositions(unittest.TestCase):
    """ภาพจอสังเคราะห์ -> scan_icons ทั้งเส้น (ใช้ตัวย่อภาพของ Windows จริง)."""

    def check(self, window, screen, factor):
        left, top, width, height = window
        up = height * 52.67 / 1080 * factor / CELL  # พิกเซลจอต่อพิกเซลหลังย่อ
        items = [(make_icon("a", seed=1), 0, 0), (make_icon("big", 2, 3, seed=3), 5, 1),
                 (make_icon("b", seed=2), 11, 5)]
        canvas = Screen(round(width / up), round(height / up))
        canvas.grid(20, 100, 12, 6, items)
        index = {icon.key: {icon.key: PriceEntry(1.0, 1.0)} for icon, _, _ in items}
        grids, rows = scan_icons(upscaled(canvas, up, left, top, *screen),
                                 IconLibrary(icon for icon, _, _ in items), index, window)
        self.assertEqual((grids, sorted(r.names for r in rows)), (1, [("a",), ("b",), ("big",)]))
        found = {r.names[0]: r for r in rows}
        for icon, i, j in items:
            r = found[icon.key]
            self.assertAlmostEqual(r.x, left + (20 + i * CELL) * up, delta=2)
            self.assertAlmostEqual(r.y, top + (100 + j * CELL) * up, delta=2)
            self.assertAlmostEqual(r.w, icon.w * CELL * up, delta=2)
            self.assertAlmostEqual(r.h, icon.h * CELL * up, delta=2)

    def test_small_cell_stash_beside_a_normal_bag(self):
        """stash แบบ 24x24 (ช่องเล็กครึ่งหนึ่ง) เปิดคู่กับกระเป๋า: ต้องได้ราคาทั้งสองตาราง."""
        height = 1080
        cell = 52.67 / 1080 * height
        icons = [make_icon(f"i{n}", seed=n) for n in range(8)]
        # วาด stash เต็มความละเอียด (ช่อง = CELL) แล้วย่อลงจอ; กระเป๋าวาดแยกแล้วขยาย
        stash = Screen(40 + 24 * CELL, 40 + 24 * CELL)
        stash.grid(20, 20, 24, 24, [(icon, n % 4, 3 * n) for n, icon in enumerate(icons)])
        bag = Screen(20 + 12 * CELL + 2, 20 + 5 * CELL + 2)
        bag.grid(10, 10, 12, 5, [(icons[0], 0, 0), (icons[5], 11, 4)])
        screen = Screen(1500, height)
        paste(screen, stash, cell / 2 / CELL, 10, 100)
        paste(screen, bag, cell / CELL, 800, 580)
        index = {icon.key: {icon.key: PriceEntry(1.0, 1.0)} for icon in icons}
        grids, rows = scan_icons(Capture(screen.pixels, 1500, height), IconLibrary(icons), index)
        self.assertEqual(grids, 2)
        self.assertEqual(sorted(r.names for r in rows if r.x < 700), [(f"i{n}",) for n in range(8)])
        self.assertEqual(sorted(r.names for r in rows if r.x > 700), [("i0",), ("i5",)])
        for r in rows:
            self.assertAlmostEqual(r.w, cell / 2 if r.x < 700 else cell, delta=1)

    def test_offset_window_at_ritual_cell_size(self):
        self.check((230, 110, 960, 720), (1280, 880), 1.0)

    def test_offset_window_at_controller_bag_cell_size(self):
        self.check((230, 110, 960, 720), (1280, 880), 54.0 / 52.67)

    def test_window_larger_than_screen_keeps_its_own_height(self):
        self.check((-10, -60, 720, 840), (700, 720), 1.0)


class TestShrink(unittest.TestCase):
    def test_is_the_floored_block_mean(self):
        rnd = random.Random(9)
        for step in (2, 4):
            w, h = 3 * step, 2 * step
            for px in (rnd.randbytes(w * h * 4), bytes((255,)) * (w * h * 4)):
                want = bytes(
                    sum(px[((y + dy) * w + x + dx) * 4 + c] for dy in range(step) for dx in range(step))
                    // step ** 2
                    for y in range(0, h, step) for x in range(0, w, step) for c in range(4))
                self.assertEqual(shrink(px, w, h, step), want)


class TestIconKeyConfig(unittest.TestCase):
    def load(self, text):
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "config.json")
            with open(path, "w", encoding="utf-8") as f:
                f.write(text)
            return AppConfig.load(path)

    def test_default_and_conflict_with_old_settings(self):
        self.assertEqual(self.load("{}").icon_key, "F7")
        old = self.load('{"toggle_key": "F7", "currency_key": "F10"}')
        self.assertEqual((old.toggle_key, old.currency_key, old.icon_key), ("F7", "F10", "F11"))


if __name__ == "__main__":
    unittest.main()
