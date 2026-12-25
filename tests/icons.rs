//! โหมดจำรูปบนหน้าจอจำลอง (ไอคอนและจอสร้างขึ้นเอง ไม่ใช้รูปจากเกม).

use std::collections::BTreeSet;
use std::error::Error;
use std::sync::Arc;

use poe_price_check::geometry::Area;
use poe_price_check::icon_match::layout::{Grid, Layout, find_grids, find_slots};
use poe_price_check::icon_match::library::{IconLibrary, IconSource};
use poe_price_check::icon_match::matching::{IconHit, match_layout};
use poe_price_check::icon_match::numeral::{Tier, read_tier};
use poe_price_check::icon_match::{CELL, COARSE, CellKind};
use poe_price_check::icon_scan::{IconIndex, IconScan, scan_icons};
use poe_price_check::image::Image;
use poe_price_check::models::{Currency, PriceEntry, PriceMap, PriceSnapshot, Rates};

type Outcome = Result<(), Box<dyn Error>>;
type Colour = [u8; 3];

const DARK: Colour = [10, 12, 14];
const LINE: Colour = [30, 52, 62];
const NAVY: Colour = [52, 6, 6];
const WHITE: Colour = [255, 255, 255];
const BLACK: Colour = [0, 0, 0];
const GOLD: Colour = [40, 130, 180];
const NUMERAL: Colour = [225, 225, 225];

/// ตัวเลขสุ่มที่ได้ชุดเดิมทุกครั้ง (SplitMix64).
struct Random(u64);

impl Random {
    fn byte(&mut self) -> u8 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (mixed ^ (mixed >> 31)) as u8
    }
}

/// ไอคอนลายก้อนสีสุ่มก้อนละ 4px บนพื้นใส ขอบใส 4px ให้เห็นพื้นของช่อง.
#[derive(Clone)]
struct Icon {
    key: Arc<str>,
    pixels: Vec<u8>,
    cols: usize,
    rows: usize,
}

impl Icon {
    fn new(key: &str, (cols, rows): (usize, usize), seed: u64) -> Self {
        const BLOCK: usize = 4;
        let (width, height) = (cols * CELL, rows * CELL);
        let mut random = Random(seed);
        let blocks: Vec<Colour> = (0..(width / BLOCK) * (height / BLOCK))
            .map(|_| [random.byte(), random.byte(), random.byte()])
            .collect();
        let inside = |at: usize, length: usize| (BLOCK..length - BLOCK).contains(&at);
        let pixels = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let [b, g, r] = blocks[y / BLOCK * (width / BLOCK) + x / BLOCK];
                if inside(x, width) && inside(y, height) { [b, g, r, 255] } else { [0; 4] }
            })
            .collect();
        Icon { key: key.into(), pixels, cols, rows }
    }

    fn renamed(&self, key: &str) -> Self {
        Icon { key: key.into(), ..self.clone() }
    }

    /// สีเดิมแต่มืดลง ก้อนสีสว่างที่บังเอิญเรียงกันจะได้ไม่ดูเหมือนขีดของเลขโรมัน.
    fn dim(mut self) -> Self {
        for value in self.pixels.as_chunks_mut::<4>().0.iter_mut().flat_map(|pixel| &mut pixel[..3]) {
            *value = (u16::from(*value) * 2 / 5) as u8;
        }
        self
    }

    fn image(&self) -> Option<Image> {
        Image::new(self.pixels.clone(), self.cols * CELL, self.rows * CELL)
    }
}

fn library<'a>(icons: impl IntoIterator<Item = &'a Icon>) -> IconLibrary {
    IconLibrary::new(icons.into_iter().filter_map(|icon| {
        let picture = icon.image()?;
        Some(IconSource { key: icon.key.clone(), coarse: picture.shrink(CELL / COARSE), picture })
    }))
}

/// ไอคอนที่ใช้ในเทสต์ส่วนใหญ่: `small0..6` ช่องเดียว และ `armour0..3` ขนาด 2x3.
fn icons() -> Vec<Icon> {
    let small = (0..6).map(|n| Icon::new(&format!("small{n}"), (1, 1), n));
    let armour = (0..3).map(|n| Icon::new(&format!("armour{n}"), (2, 3), 50 + n));
    small.chain(armour).collect()
}

/// หน้าจอจำลอง.
struct Canvas {
    pixels: Vec<u8>,
    width: usize,
    height: usize,
}

impl Canvas {
    fn new(width: usize, height: usize) -> Self {
        let [b, g, r] = DARK;
        Canvas { pixels: [b, g, r, 255].repeat(width * height), width, height }
    }

    fn put(&mut self, x: usize, y: usize, colour: Colour) {
        let at = (y * self.width + x) * 4;
        self.pixels[at..at + 3].copy_from_slice(&colour);
    }

    fn rect(&mut self, x: usize, y: usize, width: usize, height: usize, colour: Colour) {
        for (y, x) in (y..y + height).flat_map(|y| (x..x + width).map(move |x| (y, x))) {
            self.put(x, y, colour);
        }
    }

    fn paste(&mut self, icon: &Icon, x: usize, y: usize) {
        for (at, pixel) in icon.pixels.as_chunks::<4>().0.iter().enumerate().filter(|(_, pixel)| pixel[3] > 0)
        {
            let width = icon.cols * CELL;
            self.put(x + at % width, y + at / width, [pixel[0], pixel[1], pixel[2]]);
        }
    }

    /// ตารางเส้นน้ำตาล กับของที่วางตาม (คอลัมน์, แถว).
    fn grid(
        &mut self,
        (x, y): (usize, usize),
        (cols, rows): (usize, usize),
        items: &[(&Icon, usize, usize)],
    ) {
        for (icon, col, row) in items {
            self.rect(x + col * CELL, y + row * CELL, icon.cols * CELL, icon.rows * CELL, NAVY);
        }
        for col in 0..=cols {
            self.rect(x + col * CELL, y, 1, rows * CELL + 1, LINE);
        }
        for row in 0..=rows {
            self.rect(x, y + row * CELL, cols * CELL + 1, 1, LINE);
        }
        for (icon, col, row) in items {
            self.paste(icon, x + col * CELL, y + row * CELL);
        }
    }

    /// ช่องเดี่ยวมีกรอบแบบแท็บเงิน.
    fn slot(&mut self, x: usize, y: usize, colour: Colour) {
        self.rect(x - 2, y - 2, CELL + 4, CELL + 4, [60, 90, 110]);
        self.rect(x, y, CELL, CELL, colour);
    }

    /// วาง `other` ที่ขยาย `factor` เท่า โดยมุมซ้ายบนอยู่ที่ (left, top). ส่วนที่ล้นจอถูกตัด.
    fn place(&mut self, other: &Canvas, factor: f64, left: i32, top: i32) {
        for y in 0..self.height {
            for x in 0..self.width {
                let from = |at: usize, start: i32| ((at as f64 - f64::from(start) + 0.5) / factor).floor();
                let (source_x, source_y) = (from(x, left), from(y, top));
                if source_x >= 0.0
                    && source_y >= 0.0
                    && (source_x as usize) < other.width
                    && (source_y as usize) < other.height
                {
                    let at = (source_y as usize * other.width + source_x as usize) * 4;
                    self.put(x, y, [other.pixels[at], other.pixels[at + 1], other.pixels[at + 2]]);
                }
            }
        }
    }

    fn image(self) -> Result<Image, &'static str> {
        Image::new(self.pixels, self.width, self.height).ok_or("ขนาดภาพไม่ตรง")
    }
}

/// มุมซ้ายบนของตารางที่ใช้ในเทสต์การเทียบรูป.
const ORIGIN: (usize, usize) = (20, 30);

/// ภาพที่มีตาราง 12x6 หนึ่งตาราง ก่อนเปลี่ยนเป็น [`Image`].
fn bag(items: &[(&Icon, usize, usize)]) -> Canvas {
    let mut canvas = Canvas::new(440, 260);
    canvas.grid(ORIGIN, (12, 6), items);
    canvas
}

fn hits_in(canvas: Canvas, size: (usize, usize), library: &IconLibrary, kind: &CellKind) -> Vec<IconHit> {
    let grid = Grid::new(ORIGIN.0 as f64, ORIGIN.1 as f64, size.0, size.1);
    let image = canvas.image().unwrap_or_else(|reason| panic!("{reason}"));
    match_layout(&image, &Layout::Grid(grid), library, kind)
}

/// (คอลัมน์, แถว, ชื่อที่เป็นไปได้).
type Found = BTreeSet<(usize, usize, Vec<String>)>;

fn found(hits: &[IconHit]) -> Found {
    let cell = |at: i32, origin: usize| (at as usize + CELL / 2 - origin) / CELL;
    hits.iter()
        .map(|hit| {
            let mut names: Vec<String> = hit.icons.iter().map(|key| key.to_string()).collect();
            names.sort();
            (cell(hit.x, ORIGIN.0), cell(hit.y, ORIGIN.1), names)
        })
        .collect()
}

fn expect(items: &[(usize, usize, &[&str])]) -> Found {
    items
        .iter()
        .map(|(col, row, names)| (*col, *row, names.iter().map(|name| name.to_string()).collect()))
        .collect()
}

fn scan_bag(items: &[(&Icon, usize, usize)], library: &IconLibrary) -> Found {
    found(&hits_in(bag(items), (12, 6), library, &CellKind::NORMAL))
}

// ---- หาตาราง ----

#[test]
fn grids_should_be_found_at_any_offset() -> Outcome {
    let mut canvas = Canvas::new(900, 520);
    canvas.grid((21, 40), (12, 9), &[]);
    canvas.grid((450, 75), (12, 5), &[]);
    let mut grids = find_grids(&canvas.image()?, 12);
    grids.sort_by(|a, b| a.x.total_cmp(&b.x));
    let sizes: Vec<_> = grids.iter().map(|grid| (grid.cols, grid.rows)).collect();
    assert_eq!(sizes, [(12, 9), (12, 5)]);
    for (grid, (x, y)) in grids.iter().zip([(21.0, 40.0), (450.0, 75.0)]) {
        assert!((grid.x - x).abs() <= 1.0 && (grid.y - y).abs() <= 1.0, "{grid:?}");
    }
    Ok(())
}

#[test]
fn last_cell_should_line_up_when_cells_are_slightly_larger() -> Outcome {
    const PITCH: f64 = 32.3;
    let line = |origin: f64, index: usize| (origin + index as f64 * PITCH).round() as usize;
    let mut canvas = Canvas::new(520, 260);
    (0..13).for_each(|col| canvas.rect(line(30.0, col), 40, 1, 162, LINE));
    (0..6).for_each(|row| canvas.rect(30, line(40.0, row), 389, 1, LINE));
    let grids = find_grids(&canvas.image()?, 12);
    assert_eq!(grids.iter().map(|grid| (grid.cols, grid.rows)).collect::<Vec<_>>(), [(12, 5)]);
    let (x, y) = Layout::Grid(grids[0]).cell(11, 4);
    assert!((f64::from(x) - (30.0 + 11.0 * PITCH)).abs() <= 1.5, "x = {x}");
    assert!((f64::from(y) - (40.0 + 4.0 * PITCH)).abs() <= 1.5, "y = {y}");
    Ok(())
}

#[test]
fn scenery_should_not_be_taken_for_a_grid() -> Outcome {
    let mut random = Random(1);
    let noise = (0..400 * 300 * 4).map(|_| random.byte()).collect();
    let noise = Image::new(noise, 400, 300).ok_or("ขนาดภาพไม่ตรง")?;
    assert!(find_grids(&noise, 12).is_empty());
    assert!(find_grids(&Canvas::new(400, 300).image()?, 12).is_empty());
    Ok(())
}

// ---- เทียบรูป ----

#[test]
fn items_should_be_identified_and_strangers_left_blank() {
    let icons = icons();
    let library = library(&icons);
    let items = [(&icons[2], 0, 0), (&icons[7], 1, 0), (&icons[4], 5, 4)];
    let expected = expect(&[(0, 0, &["small2"]), (1, 0, &["armour1"]), (5, 4, &["small4"])]);
    assert_eq!(scan_bag(&items, &library), expected);
    assert!(scan_bag(&[(&Icon::new("stranger", (1, 1), 999), 3, 3)], &library).is_empty());
    assert!(scan_bag(&[], &library).is_empty());
}

#[test]
fn identical_pictures_should_be_reported_together() {
    let mut icons = icons();
    let twins: Vec<Icon> = (0..12).map(|n| icons[0].renamed(&format!("twin{n:02}"))).collect();
    icons.extend(twins);
    let mut names = vec!["small0".to_owned()];
    names.extend((0..12).map(|n| format!("twin{n:02}")));
    assert_eq!(scan_bag(&[(&icons[0], 0, 0)], &library(&icons)), Found::from([(0, 0, names)]));
}

#[test]
fn stack_number_should_not_hide_the_item() {
    let icons = icons();
    let mut canvas = bag(&[(&icons[3], 0, 0)]);
    canvas.rect(ORIGIN.0 + 2, ORIGIN.1 + 2, 17, 9, WHITE);
    let hits = hits_in(canvas, (12, 6), &library(&icons), &CellKind::NORMAL);
    assert_eq!(found(&hits), expect(&[(0, 0, &["small3"])]));
}

#[test]
fn reserved_item_should_be_seen_through_its_gold_frame() {
    let icons = icons();
    let mut canvas = bag(&[(&icons[5], 4, 2)]);
    let (x, y) = (ORIGIN.0 + 4 * CELL, ORIGIN.1 + 2 * CELL);
    canvas.rect(x + 1, y + 1, 30, 2, GOLD);
    canvas.rect(x + 1, y + 29, 30, 2, GOLD);
    canvas.rect(x + 1, y + 1, 2, 30, GOLD);
    canvas.rect(x + 29, y + 1, 2, 30, GOLD);
    canvas.rect(x + 20, y + 20, 11, 11, GOLD);
    let hits = hits_in(canvas, (12, 6), &library(&icons), &CellKind::NORMAL);
    assert_eq!(found(&hits), expect(&[(4, 2, &["small5"])]));
}

/// ขีดหนา 2 พิกเซล เว้น 2 พิกเซลแบบจอ 1080p: ย่อภาพแล้วขีดติดกัน จึงต้องอ่านจากภาพเต็ม.
#[test]
fn roman_numeral_should_give_the_tier() -> Outcome {
    for height in [1080, 1200, 1440] {
        let cell = f64::from(height) * 52.67 / 1080.0;
        let part = |ratio: f64| (ratio * cell).round() as usize;
        for (strokes, tier) in [(0, Tier::Base), (1, Tier::Base), (2, Tier::Greater), (3, Tier::Perfect)] {
            let mut canvas = Canvas::new(200, 200);
            canvas.rect(60, 70, part(1.0), part(1.0), NAVY);
            for stroke in 0..strokes {
                canvas.rect(60 + part(0.85) - stroke * part(0.08), 70 + part(0.72), 2, part(0.19), NUMERAL);
            }
            // แสงในรูปที่ไม่ได้เรียงเป็นขีดเท่ากัน ห้ามถูกนับ
            canvas.rect(60 + part(0.55), 70 + part(0.60), 2, part(0.15), WHITE);
            assert_eq!(read_tier(&canvas.image()?, (60.0, 70.0), cell), tier, "{height}p {strokes} ขีด");
        }
    }
    Ok(())
}

/// ขวดสองใบต่างกันแค่ฝา: เลขหลักเดียวไม่บังฝา ต้องแยกออก; เลขสามหลักบังฝามิด ต้องบอกว่าแยกไม่ออก.
#[test]
fn lookalikes_should_be_told_apart_only_when_the_difference_shows() {
    let mut icons = icons();
    let mut twin = icons[0].renamed("other-cap");
    for (y, x) in (4..11).flat_map(|y| (10..18).map(move |x| (y, x))) {
        let at = (y * CELL + x) * 4;
        twin.pixels[at..at + 3].iter_mut().for_each(|value| *value = 255 - *value);
    }
    icons.push(twin.clone());
    let library = library(&icons);
    let cases: [(usize, &[&str]); 2] = [(1, &["other-cap"]), (3, &["other-cap", "small0"])];
    for (digits, names) in cases {
        let mut canvas = bag(&[(&twin, 2, 1)]);
        let (x, y) = (ORIGIN.0 + 2 * CELL, ORIGIN.1 + CELL);
        canvas.rect(x + 1, y + 1, 6 * digits, 10, BLACK);
        (0..digits).for_each(|digit| canvas.rect(x + 3 + 6 * digit, y + 2, 2, 8, WHITE));
        let hits = hits_in(canvas, (12, 6), &library, &CellKind::NORMAL);
        assert_eq!(found(&hits), expect(&[(2, 1, names)]), "เลข {digits} หลัก");
    }
}

#[test]
fn small_cells_should_be_read_under_their_number() {
    let icons = icons();
    let mut canvas = Canvas::new(860, 860);
    let items: Vec<_> = icons[..6].iter().enumerate().map(|(n, icon)| (icon, n, 2 * n)).collect();
    canvas.grid(ORIGIN, (24, 24), &items);
    for (_, col, row) in &items {
        let (x, y) = (ORIGIN.0 + col * CELL, ORIGIN.1 + row * CELL);
        canvas.rect(x + 8, y + 9, 6, 14, BLACK);
        canvas.rect(x + 10, y + 10, 2, 11, WHITE);
    }
    let hits = hits_in(canvas, (24, 24), &library(&icons), &CellKind::SMALL);
    let expected: Found = (0..6).map(|n| (n, 2 * n, vec![format!("small{n}")])).collect();
    assert_eq!(found(&hits), expected);
}

// ---- ช่องเดี่ยว (แท็บเงิน) ----

#[test]
fn only_filled_slots_should_be_found() -> Outcome {
    let filled = [(40, 60), (77, 60), (200, 101), (200, 300)];
    let mut canvas = Canvas::new(700, 656);
    filled.iter().for_each(|&(x, y)| canvas.slot(x, y, NAVY));
    [(114, 60), (240, 101)].iter().for_each(|&(x, y)| canvas.slot(x, y, [12, 20, 28]));
    let slots = find_slots(&canvas.image()?, &[]);
    assert_eq!(slots.len(), filled.len(), "{slots:?}");
    for (x, y) in filled {
        let near = |&(a, b): &(i32, i32)| (a - x as i32).abs() <= 2 && (b - y as i32).abs() <= 2;
        assert!(slots.iter().any(near), "ไม่เจอช่องที่ ({x}, {y}) ใน {slots:?}");
    }
    Ok(())
}

/// เกมวาดรูปจาง ๆ ไว้ในช่องที่ยังไม่มีของ ห้ามขึ้นราคา.
#[test]
fn faded_picture_of_a_missing_item_should_stay_blank() -> Outcome {
    let icon = Icon::new("orb", (1, 1), 1);
    let mut faded = icon.clone();
    for pixel in faded.pixels.as_chunks_mut::<4>().0 {
        for (value, blue) in pixel.iter_mut().zip(NAVY) {
            *value = ((u32::from(*value) * 4 + u32::from(blue) * 6) / 10) as u8;
        }
    }
    let mut canvas = Canvas::new(700, 656);
    for (icon, x) in [(&icon, 40), (&faded, 77)] {
        canvas.slot(x, 60, NAVY);
        canvas.paste(icon, x, 60);
    }
    let layout = Layout::Slots(vec![(40, 60), (77, 60)]);
    let hits = match_layout(&canvas.image()?, &layout, &library([&icon]), &CellKind::SINGLE);
    let [hit] = hits.as_slice() else { panic!("ต้องเจอชิ้นเดียว: {hits:?}") };
    assert!(hit.x < 60, "ขึ้นราคาในช่องที่ว่าง");
    Ok(())
}

// ---- ทั้งเส้น: ภาพจอขนาดจริง -> ราคา ----

fn index(names: &[(&str, &Icon)]) -> IconIndex {
    let mut prices = PriceMap::default();
    for (name, icon) in names {
        let rates = Rates { divine: Some(1.0), exalted: None, chaos: None };
        prices.insert(name, PriceEntry { market: Some(rates), icon: Some(icon.key.clone()) });
    }
    IconIndex::new(&PriceSnapshot::new("Test", prices, PriceMap::default()))
}

fn names(scan: &IconScan) -> Vec<Vec<&str>> {
    let mut names: Vec<Vec<&str>> =
        scan.rows.iter().map(|row| row.candidates.iter().map(|(name, _)| &**name).collect()).collect();
    names.sort();
    names
}

/// ขนาดช่องของเกมในหน้าต่างสูง `height` เทียบกับ [`CELL`].
fn game_scale(height: i32) -> f64 {
    f64::from(height) * 52.67 / 1080.0 / CELL as f64
}

#[test]
fn prices_should_land_on_the_items_wherever_the_window_is() -> Outcome {
    let (small, big, last) =
        (Icon::new("a", (1, 1), 1), Icon::new("big", (2, 3), 3), Icon::new("b", (1, 1), 2));
    let items = [(&small, 0, 0), (&big, 5, 1), (&last, 11, 5)];
    let index = index(&[("a", &small), ("big", &big), ("b", &last)]);
    let library = library([&small, &big, &last]);
    let windowed = Area { left: 230, top: 110, width: 960, height: 720 };
    let beyond_the_screen = Area { left: -10, top: -60, width: 720, height: 840 };
    let cases = [
        (windowed, (1280, 880), 1.0),
        (windowed, (1280, 880), 54.0 / 52.67),
        (beyond_the_screen, (700, 720), 1.0),
    ];
    for (window, (width, height), scale) in cases {
        let up = game_scale(window.height) * scale;
        let size = |length: i32| (f64::from(length) / up).round() as usize;
        let mut game = Canvas::new(size(window.width), size(window.height));
        game.grid((20, 100), (12, 6), &items);
        let mut screen = Canvas::new(width, height);
        screen.place(&game, up, window.left, window.top);
        let scan = scan_icons(&screen.image()?, &library, &index, Some(window))?;
        assert_eq!(names(&scan), [["a"], ["b"], ["big"]], "{window:?} x{scale}");
        for (icon, col, row) in items {
            let label = scan.rows.iter().find(|found| *found.candidates[0].0 == *icon.key).ok_or("หาย")?;
            let x = f64::from(window.left) + (20 + col * CELL) as f64 * up;
            let y = f64::from(window.top) + (100 + row * CELL) as f64 * up;
            let bounds = label.bounds;
            assert!((bounds.x - x).abs() < 2.0 && (bounds.y - y).abs() < 2.0, "{}: {bounds:?}", icon.key);
            assert!((bounds.w - (icon.cols * CELL) as f64 * up).abs() < 2.0, "{}: {bounds:?}", icon.key);
        }
    }
    Ok(())
}

#[test]
fn numeral_in_a_currency_tab_should_pick_the_tier() -> Outcome {
    let orbs: Vec<Icon> = (0..4).map(|n| Icon::new(&format!("c{n}"), (1, 1), n).dim()).collect();
    let mut tab = Canvas::new(700, 656);
    for (orb, (x, y)) in orbs.iter().zip([(40, 60), (77, 60), (200, 101), (200, 300)]) {
        tab.slot(x, y, NAVY);
        tab.paste(orb, x, y);
    }
    (0..2).for_each(|stroke| tab.rect(77 + 27 - 2 * stroke, 60 + 18, 1, 8, NUMERAL));
    let index = index(&[
        ("c0", &orbs[0]),
        ("exalted orb", &orbs[1]),
        ("greater exalted orb", &orbs[1]),
        ("perfect exalted orb", &orbs[1]),
        ("c2", &orbs[2]),
        ("c3", &orbs[3]),
    ]);
    let mut screen = Canvas::new(1152, 1080);
    screen.place(&tab, game_scale(1080), 0, 0);
    let scan = scan_icons(&screen.image()?, &library(&orbs), &index, None)?;
    assert_eq!(
        (scan.layouts, names(&scan)),
        (1, vec![vec!["c0"], vec!["c2"], vec!["c3"], vec!["greater exalted orb"]])
    );
    Ok(())
}

/// แท็บเงินที่รู้ว่าช่องไหนเป็นของอะไร: ช่องที่หาขอบไม่เจอก็ยังมีราคา และรูปที่ใช้ร่วมกันได้ชื่อเดียว.
/// ถ้ารูปไม่ตรงกับชื่อประจำช่อง ต้องเชื่อรูป.
#[test]
fn known_tab_should_settle_what_the_pictures_leave_open() -> Outcome {
    const SLOTS: [(&str, usize, usize); 6] = [
        ("orb of alchemy", 140, 110),
        ("vaal orb", 183, 110),
        ("orb of annulment", 223, 110),
        ("orb of chance", 140, 150),
        ("fracturing orb", 183, 150),
        ("scroll of wisdom", 347, 298),
    ];
    let icons: Vec<Icon> = (0..6).map(|n| Icon::new(&format!("i{n}"), (1, 1), n).dim()).collect();
    let library = library(&icons);
    let scan = |order: [usize; 6]| -> Result<IconScan, Box<dyn Error>> {
        let mut tab = Canvas::new(700, 656);
        for (at, ((_, x, y), icon)) in SLOTS.iter().zip(order).enumerate() {
            // พื้นรอบช่องสุดท้ายสีเดียวกับในช่อง จึงหาขอบไม่เจอ
            if at == 5 {
                tab.rect(x - 10, y - 10, CELL + 20, CELL + 20, NAVY);
            } else {
                tab.slot(*x, *y, NAVY);
            }
            tab.paste(&icons[icon], *x, *y);
        }
        let mut named: Vec<(&str, &Icon)> = SLOTS.iter().map(|slot| slot.0).zip(&icons).collect();
        named.push(("lookalike", &icons[1]));
        let mut screen = Canvas::new(1152, 1080);
        screen.place(&tab, game_scale(1080), 0, 0);
        Ok(scan_icons(&screen.image()?, &library, &index(&named), None)?)
    };
    let mut expected: Vec<Vec<&str>> = SLOTS.iter().map(|slot| vec![slot.0]).collect();
    expected.sort();
    assert_eq!(names(&scan([0, 1, 2, 3, 4, 5])?), expected);

    let shuffled = scan([1, 2, 3, 4, 5, 0])?;
    let mut expected: Vec<Vec<&str>> =
        SLOTS.iter().filter(|slot| slot.0 != "vaal orb").map(|slot| vec![slot.0]).collect();
    expected.push(vec!["vaal orb", "lookalike"]);
    expected.sort();
    assert_eq!(names(&shuffled), expected);
    Ok(())
}

/// ของที่ poe.ninja ไม่มีราคา ต้องจำได้และไม่มีราคา ไม่ใช่ได้ราคาของชิ้นอื่น.
#[test]
fn item_without_a_price_should_be_named_but_not_priced() -> Outcome {
    const NAME: &str = "waystone tier 1";
    let priced = Icon::new("a", (1, 1), 1);
    let known = index(&[("a", &priced)]);
    let link = known
        .icons
        .iter()
        .find(|icon| known.prices_of(std::slice::from_ref(icon)).get(NAME).is_some())
        .ok_or("ไม่มีในรายการ")?;
    let unpriced = Icon::new(link, (1, 1), 2);
    let mut bag = Canvas::new(700, 656);
    bag.grid((20, 100), (12, 6), &[(&unpriced, 2, 1)]);
    let mut screen = Canvas::new(1152, 1080);
    screen.place(&bag, game_scale(1080), 0, 0);
    let scan = scan_icons(&screen.image()?, &library([&priced, &unpriced]), &known, None)?;
    assert_eq!(names(&scan), [[NAME]]);
    assert_eq!(scan.rows[0].price(Currency::Divine), None);

    // poe.ninja มีราคาแล้ว = ใช้ของ poe.ninja
    assert!(!index(&[(NAME, &priced)]).icons.contains(link));
    // ยังไม่ได้ราคาเลย = ยังไม่มีอะไรให้จำ
    assert!(index(&[]).icons.is_empty());
    Ok(())
}
