//! เลขโรมันมุมขวาล่างของช่อง: II = greater, III = perfect.
//!
//! ต้องอ่านจากภาพก่อนย่อ: ขีดหนาแค่ราว 2 พิกเซลที่ 1080p ย่อแล้วขีดติดกันหรือจางจนนับผิด.

use crate::image::Image;

/// ขั้นของ currency ตามเลขโรมันมุมขวาล่าง.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// ไม่มีเลข (เกมไม่เขียน I ให้ขั้นแรก).
    Base,
    Greater,
    Perfect,
}

/// ความขาวที่ลองใช้ตัดขีดออกจากรูป: ขีดจางไม่เท่ากันตามพื้นหลังและความสว่างของจอ.
const WHITE_LEVELS: [u8; 4] = [120, 150, 180, 205];

// ขนาดทั้งหมดข้างล่างเป็นสัดส่วนของช่อง

/// มุมที่เกมเขียนเลข (ซ้าย, ขวา, บน, ล่าง).
const CORNER: [f64; 4] = [0.50, 1.0, 0.58, 0.98];
/// ความสูงของขีด.
const HEIGHT: std::ops::RangeInclusive<f64> = 0.13..=0.27;
const MAX_WIDTH: f64 = 0.09;
/// ระยะระหว่างขีดที่ติดกัน.
const GAP: std::ops::Range<f64> = 0.05..0.16;

/// ขีดตั้งสีขาวหนึ่งขีด หน่วยพิกเซล.
struct Stroke {
    x: f64,
    top: f64,
    height: f64,
    width: usize,
}

impl Stroke {
    /// ขีดถัดไปของเลขตัวเดียวกัน: ระดับเดียวกัน สูงเท่ากัน ห่างพอดี.
    fn is_followed_by(&self, first: &Stroke, next: &Stroke, cell: f64) -> bool {
        let is_thin = |stroke: &Stroke| stroke.width as f64 <= cell * MAX_WIDTH;
        (next.top - first.top).abs() <= (cell * 0.03).max(1.0)
            && (next.height - first.height).abs() <= (cell * 0.05).max(2.0)
            && GAP.contains(&((next.x - self.x) / cell))
            && is_thin(first)
            && is_thin(next)
    }
}

/// อ่านเลขของช่องที่มุมซ้ายบนอยู่ที่ (x, y) และกว้าง `cell` พิกเซลของ `image`.
pub fn read_tier(image: &Image, (x, y): (f64, f64), cell: f64) -> Tier {
    match WHITE_LEVELS.into_iter().map(|level| count(&strokes(image, (x, y), cell, level), cell)).max() {
        Some(2) => Tier::Greater,
        Some(3) => Tier::Perfect,
        _ => Tier::Base,
    }
}

/// จำนวนขีดของเลข II หรือ III; ไม่ใช่เลข = 0.
fn count(strokes: &[Stroke], cell: f64) -> usize {
    let from = |(start, first): (usize, &Stroke)| {
        let pairs = strokes[start..].windows(2);
        1 + pairs.take_while(|pair| pair[0].is_followed_by(first, &pair[1], cell)).count()
    };
    strokes.iter().enumerate().map(from).filter(|count| matches!(count, 2 | 3)).max().unwrap_or(0)
}

fn strokes(image: &Image, (x, y): (f64, f64), cell: f64, level: u8) -> Vec<Stroke> {
    let [left, right, top, bottom] = CORNER.map(|edge| edge * cell);
    let columns = clamped(x + left, image.width())..clamped(x + right, image.width());
    let rows = clamped(y + top, image.height())..clamped(y + bottom, image.height());
    let is_white = |x: usize, y: usize| image.bgr(x, y).into_iter().min() >= Some(level);

    let mut strokes: Vec<Stroke> = Vec::new();
    let mut last = None;
    for x in columns {
        let (mut run, mut longest) = (0, (0, 0));
        for y in rows.clone() {
            run = if is_white(x, y) { run + 1 } else { 0 };
            if run > longest.0 {
                longest = (run, y + 1 - run);
            }
        }
        let (height, top) = (longest.0 as f64, longest.1 as f64);
        if !HEIGHT.contains(&(height / cell)) {
            continue;
        }
        match strokes.last_mut().filter(|_| last == x.checked_sub(1)) {
            // คอลัมน์ติดกัน = ขีดเดียวกันที่หนากว่า 1 พิกเซล: วัดจากคอลัมน์ที่สูงสุด
            Some(stroke) => {
                stroke.width += 1;
                if height > stroke.height {
                    *stroke = Stroke { x: x as f64, top, height, width: stroke.width };
                }
            }
            None => strokes.push(Stroke { x: x as f64, top, height, width: 1 }),
        }
        last = Some(x);
    }
    strokes
}

fn clamped(at: f64, limit: usize) -> usize {
    // as ปัดลง และค่าติดลบกลายเป็น 0
    (at as usize).min(limit)
}
