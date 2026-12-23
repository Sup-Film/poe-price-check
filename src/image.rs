//! ภาพ BGRA ในหน่วยความจำ.

use crate::geometry::Area;

pub const CHANNELS: usize = 4;

/// พิกเซล BGRA เรียงบนลงล่าง ยาว `width * height * 4` เสมอ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pixels: Vec<u8>,
    width: usize,
    height: usize,
}

impl Image {
    /// `None` = ขนาดไม่ตรงกับจำนวนพิกเซล.
    pub fn new(pixels: Vec<u8>, width: usize, height: usize) -> Option<Self> {
        (pixels.len() == width * height * CHANNELS).then_some(Image { pixels, width, height })
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    /// (B, G, R) ของพิกเซล.
    #[inline]
    pub fn bgr(&self, x: usize, y: usize) -> [u8; 3] {
        let at = (y * self.width + x) * CHANNELS;
        [self.pixels[at], self.pixels[at + 1], self.pixels[at + 2]]
    }

    #[inline]
    pub fn green(&self, x: usize, y: usize) -> u8 {
        self.pixels[(y * self.width + x) * CHANNELS + 1]
    }

    /// ตัดเฉพาะพื้นที่ (ส่วนที่เลยขอบภาพถูกตัดทิ้ง).
    pub fn crop(&self, area: Area) -> Image {
        let clamp = |value: i32, limit: usize| usize::try_from(value).unwrap_or(0).min(limit);
        let (left, right) = (clamp(area.left, self.width), clamp(area.left + area.width, self.width));
        let (top, bottom) = (clamp(area.top, self.height), clamp(area.top + area.height, self.height));
        let stride = self.width * CHANNELS;
        let pixels = (top..bottom)
            .flat_map(|y| &self.pixels[y * stride + left * CHANNELS..y * stride + right * CHANNELS])
            .copied()
            .collect();
        Image { pixels, width: right - left, height: bottom - top }
    }

    /// ย่อลง `step` เท่า โดยเฉลี่ยทั้งบล็อก (ปัดลง).
    pub fn shrink(&self, step: usize) -> Image {
        let (width, height) = (self.width / step, self.height / step);
        let mut pixels = Vec::with_capacity(width * height * CHANNELS);
        for y in 0..height {
            for x in 0..width {
                pixels.extend((0..CHANNELS).map(|c| self.block_mean(x * step, y * step, c, step)));
            }
        }
        Image { pixels, width, height }
    }

    /// ค่าเฉลี่ย (ปัดลง) ของช่องสี `channel` ในบล็อก `step` x `step` ที่เริ่มจาก (x, y).
    #[inline]
    pub fn block_mean(&self, x: usize, y: usize, channel: usize, step: usize) -> u8 {
        let mut sum = 0;
        for row in y..y + step {
            let start = (row * self.width + x) * CHANNELS + channel;
            for column in 0..step {
                sum += usize::from(self.pixels[start + column * CHANNELS]);
            }
        }
        (sum / (step * step)) as u8
    }
}
