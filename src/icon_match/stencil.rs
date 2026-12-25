//! แม่แบบ: รูปไอคอนที่วางบนพื้นหลังสีหนึ่งแล้ว พร้อมค่าสถิติที่ใช้คิดคะแนน.
//!
//! ภาพและแม่แบบเรียงแบบแยกสี: B ทุกพิกเซล, G ทุกพิกเซล, R ทุกพิกเซล.

use super::{CELL, Marks};
use crate::image::{CHANNELS, Image};

/// พื้นหลังช่องที่มีของ (B, G, R) ใช้ในชั้นคัด.
pub(super) const NAVY: [u8; 3] = [50, 5, 5];
/// พิกเซลไอคอนที่ใสกว่านี้ไม่เอามาเทียบ.
const ALPHA_MIN: u8 = 76;
/// เหลือพิกเซลให้เทียบน้อยกว่าเท่านี้ของช่อง = เทียบไม่ได้.
const LEAST: f64 = 0.05;
/// ส่วนต่างของรูปคล้ายกันต้องแรงกว่าความคลาดเคลื่อนของภาพกี่เท่า.
const VISIBLE: f64 = 1.0;
/// จำนวนค่าที่รวมใน u32 ได้โดยไม่ล้น: 255 x (255 x 255 x 2) x 128 < 2^32.
const SAFE_CHUNK: usize = 128;

pub(super) fn least_pixels(cell: usize) -> f64 {
    ((cell * cell) as f64 * LEAST).max(2.0)
}

pub(super) struct Stencil {
    /// สี x255 จึงเป็นจำนวนเต็มเป๊ะ; พิกเซลที่ไม่ใช้เป็น 0.
    values: Vec<u32>,
    mask: Vec<bool>,
    count: usize,
    mean: f64,
    variance: f64,
}

impl Stencil {
    /// `None` = เหลือพิกเซลให้เทียบน้อยเกินไป หรือรูปเรียบเกินจะเทียบ.
    pub fn new(picture: &Image, cell: usize, marks: Marks, background: [u8; 3]) -> Option<Self> {
        let pixels = picture.width() * picture.height();
        let mut used: Vec<bool> =
            picture.pixels().iter().skip(3).step_by(CHANNELS).map(|&a| a > ALPHA_MIN).collect();
        for (p, used) in used.iter_mut().enumerate() {
            *used &= !marks.hides(p % picture.width(), p / picture.width(), cell);
        }
        let count = used.iter().filter(|&&used| used).count();
        if (count as f64) < least_pixels(cell) {
            return None;
        }

        let mut values = Vec::with_capacity(pixels * 3);
        for (channel, behind) in background.into_iter().enumerate() {
            values.extend(picture.pixels().as_chunks::<CHANNELS>().0.iter().zip(&used).map(
                |(pixel, &used)| {
                    let through = u32::from(255 - pixel[3]) * u32::from(behind);
                    if used { u32::from(pixel[channel]) * 255 + through } else { 0 }
                },
            ));
        }
        let count = count * 3;
        let total: u64 = values.iter().map(|&v| u64::from(v)).sum();
        let squares: u64 = values.iter().map(|&v| u64::from(v) * u64::from(v)).sum();
        let mean = total as f64 / count as f64;
        let variance = squares as f64 - total as f64 * total as f64 / count as f64;
        (variance > 0.5).then(|| Stencil { values, mask: used.repeat(3), count, mean, variance })
    }

    pub fn values(&self) -> &[u32] {
        &self.values
    }

    pub fn mask(&self) -> &[bool] {
        &self.mask
    }

    /// จำนวนค่าที่ใช้เทียบ (พิกเซล x 3 สี).
    pub fn count(&self) -> usize {
        self.count
    }

    /// ความเหมือนของภาพกับแม่แบบ: 1 = เหมือนเป๊ะ, 0 = ไม่เกี่ยวกันหรือภาพเรียบเกินจะเทียบ.
    pub fn score(&self, patch: &[u8]) -> f64 {
        let seen = self.compare(patch);
        let variance = seen.squares as f64 - seen.total * seen.total / self.count as f64;
        if variance <= 1.0 {
            return 0.0;
        }
        (seen.dot - seen.total * self.mean) / (variance * self.variance).sqrt()
    }

    /// ความเข้มของรูปบนจอเทียบกับไอคอนจริง: 1 = เท่ากัน, ใกล้ 0 = จางจนแทบไม่เห็น.
    pub fn strength(&self, patch: &[u8]) -> f64 {
        let seen = self.compare(patch);
        (seen.dot - seen.total * self.mean) / self.variance * 255.0
    }

    /// ภาพเหมือนแม่แบบนี้มากกว่า `other` "ชัดเจน" ไหม ดูเฉพาะจุดที่สองรูปต่างกัน.
    /// rune/essence หลายตัวต่างกันแค่ลายเล็ก ๆ ตรงกลาง คะแนนรวมทั้งรูปจึงแทบเท่ากัน.
    pub fn clearly_beats(&self, other: &Stencil, patch: &[u8]) -> bool {
        const MIN_SHARED: usize = 60;
        let shared: Vec<usize> = (0..self.mask.len()).filter(|&i| self.mask[i] && other.mask[i]).collect();
        if shared.len() < MIN_SHARED {
            return false;
        }
        let seen: Vec<f64> = shared.iter().map(|&i| f64::from(patch[i])).collect();
        let (mine, theirs) = (self.normalized(&shared), other.normalized(&shared));
        let shift = self.mean / self.variance.sqrt() - other.mean / other.variance.sqrt();
        let differences: Vec<f64> = mine.iter().zip(&theirs).map(|(a, b)| (a - b - shift).abs()).collect();
        let mut ordered = differences.clone();
        ordered.sort_by(f64::total_cmp);
        let cut = ordered[ordered.len() - (shared.len() / 12).max(30)];

        let (mine, theirs) = (fitted(&mine, &seen), fitted(&theirs, &seen));
        let noise = seen.iter().zip(&mine).map(|(s, m)| (s - m).powi(2)).sum::<f64>() / seen.len() as f64;
        let mut picked = 0.0;
        let (mut apart, mut my_error, mut their_error) = (0.0, 0.0, 0.0);
        for k in (0..seen.len()).filter(|&k| differences[k] >= cut) {
            picked += 1.0;
            apart += (mine[k] - theirs[k]).powi(2);
            my_error += (seen[k] - mine[k]).powi(2);
            their_error += (seen[k] - theirs[k]).powi(2);
        }
        // จุดที่ต่างกันต้องเด่นกว่าความคลาดเคลื่อนของภาพ ไม่งั้น (เช่นตัวเลขทับลายที่ต่างพอดี) คือเดา
        apart >= VISIBLE * noise * picked && my_error < 0.6 * their_error
    }

    fn normalized(&self, at: &[usize]) -> Vec<f64> {
        let deviation = self.variance.sqrt();
        at.iter().map(|&i| f64::from(self.values[i]) / deviation).collect()
    }

    fn compare(&self, patch: &[u8]) -> Comparison {
        let (mut dot, mut total, mut squares) = (0_u64, 0_u64, 0_u64);
        let chunks =
            patch.chunks(SAFE_CHUNK).zip(self.values.chunks(SAFE_CHUNK)).zip(self.mask.chunks(SAFE_CHUNK));
        for ((patch, values), mask) in chunks {
            let (mut chunk_dot, mut chunk_total, mut chunk_squares) = (0_u32, 0_u32, 0_u32);
            for ((&seen, &value), &used) in patch.iter().zip(values).zip(mask) {
                let seen = u32::from(seen) * u32::from(used);
                chunk_dot += seen * value;
                chunk_total += seen;
                chunk_squares += seen * seen;
            }
            dot += u64::from(chunk_dot);
            total += u64::from(chunk_total);
            squares += u64::from(chunk_squares);
        }
        Comparison { dot: dot as f64, total: total as f64, squares }
    }
}

struct Comparison {
    dot: f64,
    total: f64,
    squares: u64,
}

/// แม่แบบที่ปรับความสว่าง/contrast ให้เข้ากับภาพแล้ว.
fn fitted(template: &[f64], seen: &[f64]) -> Vec<f64> {
    let count = seen.len() as f64;
    let mean = |values: &[f64]| values.iter().sum::<f64>() / count;
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
    let (template_mean, seen_mean) = (mean(template), mean(seen));
    let variance = dot(template, template) - count * template_mean * template_mean;
    let gain = if variance > 1e-9 {
        (dot(template, seen) - count * template_mean * seen_mean) / variance
    } else {
        0.0
    };
    template.iter().map(|value| seen_mean + gain * (value - template_mean)).collect()
}

/// พื้นที่ `cols` x `rows` ช่องที่เริ่มจาก (x, y) ย่อเหลือช่องละ `cell` พิกเซล เรียงแบบแยกสี.
/// `None` = เลยขอบภาพ.
pub(super) fn patch(image: &Image, x: i32, y: i32, size: (usize, usize), cell: usize) -> Option<Vec<u8>> {
    let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
    let (width, height) = size;
    if x + width > image.width() || y + height > image.height() {
        return None;
    }
    let step = CELL / cell;
    let mut out = Vec::with_capacity(width * height * 3 / (step * step));
    for channel in 0..3 {
        for row in (y..y + height).step_by(step) {
            out.extend(
                (x..x + width).step_by(step).map(|column| image.block_mean(column, row, channel, step)),
            );
        }
    }
    Some(out)
}
