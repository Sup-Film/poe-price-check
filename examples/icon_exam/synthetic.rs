//! วางไอคอนช่องเดียวทุกตัวในคลังลงตาราง: เหลื่อมเศษพิกเซล สว่างเพี้ยน มีจุดรบกวน และมีเลขจำนวน.
//! มีเฉลยแน่นอนเพราะวางเอง แต่ตัวเลขเป็นฟอนต์ปลอม.

use std::collections::{BTreeSet, HashMap};
use std::f64::consts::TAU;
use std::sync::Arc;

use poe_price_check::icon_match::layout::{Grid, Layout};
use poe_price_check::icon_match::library::IconSource;
use poe_price_check::icon_match::matching::match_layout;
use poe_price_check::icon_match::{CELL, CellKind};
use poe_price_check::image::Image;

use crate::world::World;
use crate::{Outcome, Report, side_by_side};

const COLS: usize = 12;
const ROWS: usize = 8;
const MARGIN: usize = 20;
const WIDTH: usize = 2 * MARGIN + COLS * CELL;
const HEIGHT: usize = 2 * MARGIN + ROWS * CELL;
const NAVY: [f64; 3] = [50.0, 5.0, 5.0];
/// เลขที่สุ่มใส่ในช่อง ("" = ไม่มีเลข). ตัวท้ายกว้างเกินช่องเล็ก.
const NUMBERS: [&str; 8] = ["", "1", "2", "7", "10", "25", "75", "210"];

pub fn run(world: &World, kind: &CellKind) -> Outcome<Report> {
    let icons: Vec<IconSource> = world
        .index
        .icons
        .iter()
        .filter_map(|url| world.store.read(url))
        .filter(|icon| icon.picture.width() == CELL && icon.picture.height() == CELL)
        .collect();
    let mut twins: HashMap<&[u8], BTreeSet<Arc<str>>> = HashMap::new();
    for icon in &icons {
        twins.entry(icon.picture.pixels()).or_default().insert(icon.key.clone());
    }

    let small = kind.size < 1.0;
    let numbers = if small { &NUMBERS[..NUMBERS.len() - 1] } else { &NUMBERS };
    let layout = Layout::Grid(Grid::new(MARGIN as f64, MARGIN as f64, COLS, ROWS));
    let mut random = Random(5);
    let mut report = Report::default();
    let batches: Vec<&[IconSource]> = icons.chunks(COLS * ROWS).collect();
    // วาดทีละภาพ: ตัวเลขสุ่มต้องออกมาเรียงเหมือนเดิมทุกครั้ง
    let mut screens = Vec::new();
    for batch in &batches {
        let mut screen = Screen::new();
        let light = Light::random(&mut random);
        let numbers: Vec<&str> = batch.iter().map(|_| numbers[random.below(numbers.len())]).collect();
        for (place, (icon, number)) in batch.iter().zip(&numbers).enumerate() {
            let (x, y) = (MARGIN + place % COLS * CELL, MARGIN + place / COLS * CELL);
            screen.draw(&icon.picture, x, y, &light, &mut random);
            screen.write(number, x, y, small);
        }
        screens.push((screen.image()?, numbers));
    }
    let found = side_by_side(&screens, |_, (screen, _)| match_layout(screen, &layout, &world.library, kind));
    for ((batch, (_, numbers)), hits) in batches.iter().zip(&screens).zip(found) {
        for (place, (icon, number)) in batch.iter().zip(numbers).enumerate() {
            let cell = |at: i32| (at as usize + CELL / 2 - MARGIN) / CELL;
            let hit = hits.iter().find(|hit| (cell(hit.x), cell(hit.y)) == (place % COLS, place / COLS));
            let same = &twins[icon.picture.pixels()];
            match hit {
                None => report.count("เว้นว่าง"),
                Some(hit) if hit.icons.iter().all(|key| same.contains(key)) => report.count("ถูก"),
                Some(hit) if hit.icons.iter().any(|key| same.contains(key)) => report.count("แยกไม่ออก"),
                Some(hit) => {
                    let (item, answer) = (world.name_of(&icon.key), world.name_of(&hit.icons[0]));
                    report.note("ผิด", format!("{item} (เลข {number:?}) -> {answer} {:.3}", hit.score));
                }
            }
        }
    }
    Ok(report)
}

/// ตัวเลขสุ่มที่ได้ชุดเดิมทุกครั้ง (SplitMix64).
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    /// 0.0 ถึงไม่ถึง 1.0.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.unit() * limit as f64) as usize
    }

    /// ค่าสุ่มแบบระฆังคว่ำ กลางที่ 0.
    fn noise(&mut self, spread: f64) -> f64 {
        let radius = (-2.0 * (1.0 - self.unit()).ln()).sqrt();
        spread * radius * (TAU * self.unit()).cos()
    }
}

/// ความเพี้ยนของภาพหนึ่งภาพ.
struct Light {
    /// เหลื่อมไปกี่ส่วนของพิกเซล.
    shift_x: f64,
    shift_y: f64,
    gain: f64,
}

impl Light {
    fn random(random: &mut Random) -> Self {
        Light { shift_x: random.unit(), shift_y: random.unit(), gain: 0.85 + 0.25 * random.unit() }
    }
}

struct Screen(Vec<u8>);

impl Screen {
    fn new() -> Self {
        Screen([9, 9, 10, 255].repeat(WIDTH * HEIGHT))
    }

    fn put(&mut self, x: usize, y: usize, colour: [u8; 3]) {
        let at = (y * WIDTH + x) * 4;
        self.0[at..at + 3].copy_from_slice(&colour);
    }

    fn draw(&mut self, icon: &Image, left: usize, top: usize, light: &Light, random: &mut Random) {
        let seen = |x: usize, y: usize, channel: usize| {
            if x >= CELL || y >= CELL {
                return NAVY[channel];
            }
            let at = (y * CELL + x) * 4;
            let (value, alpha) = (f64::from(icon.pixels()[at + channel]), f64::from(icon.pixels()[at + 3]));
            (value + NAVY[channel] * (255.0 - alpha) / 255.0).min(255.0)
        };
        let Light { shift_x, shift_y, gain } = *light;
        for (y, x) in (0..CELL).flat_map(|y| (0..CELL).map(move |x| (y, x))) {
            let colour = std::array::from_fn(|channel| {
                let upper = (1.0 - shift_x) * seen(x, y, channel) + shift_x * seen(x + 1, y, channel);
                let lower = (1.0 - shift_x) * seen(x, y + 1, channel) + shift_x * seen(x + 1, y + 1, channel);
                (gain * ((1.0 - shift_y) * upper + shift_y * lower) + random.noise(5.0)) as u8
            });
            self.put(left + x, top + y, colour);
        }
    }

    /// เลขขาวขอบดำ: ช่องปกติอยู่มุมซ้ายบน ช่องเล็กทับกลางรูป.
    fn write(&mut self, number: &str, left: usize, top: usize, small: bool) {
        let (x0, y0, dot_width, dot_height) =
            if small { (left + 7, top + 10, 2.0, 2.2) } else { (left + 2, top + 2, 1.4, 1.6) };
        let mut white = BTreeSet::new();
        for (place, dots) in number.chars().map(font).enumerate() {
            let start = x0 + (place as f64 * (3.0 * dot_width + 0.9)) as usize;
            for y in 0..(5.0 * dot_height) as usize {
                for x in 0..(3.0 * dot_width) as usize {
                    let dot = (y as f64 / dot_height) as usize * 3 + (x as f64 / dot_width) as usize;
                    if dots.as_bytes()[dot] == b'1' {
                        white.insert((start + x, y0 + y));
                    }
                }
            }
        }
        for &(x, y) in &white {
            for (x, y) in (y - 1..=y + 1).flat_map(|y| (x - 1..=x + 1).map(move |x| (x, y))) {
                self.put(x, y, [0; 3]);
            }
        }
        white.into_iter().for_each(|(x, y)| self.put(x, y, [250; 3]));
    }

    fn image(self) -> Result<Image, &'static str> {
        Image::new(self.0, WIDTH, HEIGHT).ok_or("ขนาดภาพไม่ตรง")
    }
}

/// จุด 3x5 ของตัวเลข.
fn font(digit: char) -> &'static str {
    match digit {
        '0' => "111101101101111",
        '1' => "010110010010111",
        '2' => "111001111100111",
        '5' => "111100111001111",
        '7' => "111001010010010",
        _ => "000000000000000",
    }
}
