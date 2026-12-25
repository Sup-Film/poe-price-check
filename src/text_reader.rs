//! คำนวณรอบตัวโมเดลอ่านหนังสือไทย (OpenThai OCR): ภาพ -> ตัวเลขเข้าโมเดล และผลโมเดล -> กรอบบรรทัด / ข้อความ.
//!
//! เขียนตามตัวอย่างใน `runtime/line_engine.py` ของโมเดล เหลือเฉพาะที่ภาพหน้าจอต้องใช้: ตัวหนังสือบนจอไม่เอียงเสมอ
//! จึงใช้กรอบตั้งฉากล้วน. การรันโมเดลจริงอยู่ใน [`crate::win::thai_ocr`].

use std::ops::Range;

use crate::geometry::Rect;
use crate::image::Image;

/// ด้านยาวของภาพที่ป้อนให้ตัวหาบรรทัด.
const PAGE_SIDE: f64 = 1280.0;
/// ด้านของภาพที่ป้อนต้องหารด้วยเลขนี้ลงตัว.
const PAGE_STEP: usize = 32;
const PAGE_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const PAGE_DEVIATION: [f32; 3] = [0.229, 0.224, 0.225];
/// จุดที่ความมั่นใจเกินนี้นับเป็นตัวหนังสือ.
const INK_CHANCE: f32 = 0.3;
/// กรอบที่ความมั่นใจเฉลี่ยต่ำกว่านี้ไม่ใช่บรรทัดจริง.
const BOX_CHANCE: f32 = 0.6;
const MIN_BOX_SIDE: usize = 3;
/// ตัวหาบรรทัดคืนแค่แกนกลางของตัวหนังสือ ต้องขยายกรอบออกเท่านี้.
const GROW: f64 = 1.5;

/// ความสูงของแถบบรรทัดที่ป้อนให้ตัวอ่าน.
pub const STRIP_HEIGHT: usize = 48;
const MAX_STRIP_WIDTH: usize = 3200;
/// ที่ว่างกว้างเกินกี่เท่าของความสูงบรรทัด ถึงนับเป็นคนละข้อความ.
const SPLIT_GAP: f64 = 1.2;

/// ข้อมูลเข้าหรือออกของโมเดล.
pub struct Tensor {
    pub shape: Vec<usize>,
    pub values: Vec<f32>,
}

/// ภาพทั้งจอในขนาดที่ตัวหาบรรทัดรับ.
pub struct Page {
    pub input: Tensor,
    /// ขอบขาวที่เติมรอบภาพ: ตัวหนังสือที่ชิดขอบจอจะได้มีกรอบครบ.
    margin: f64,
    /// พิกเซลของภาพจริงต่อหนึ่งจุดของข้อมูลเข้า.
    scale: (f64, f64),
}

pub fn page(image: &Image) -> Page {
    let shorter = image.width().min(image.height());
    let margin = (shorter / 20).max(8);
    let (width, height) = (image.width() + 2 * margin, image.height() + 2 * margin);
    let shrink = (PAGE_SIDE / width.max(height) as f64).min(4.0);
    let fit = |length: usize| {
        let steps = (length as f64 * shrink / PAGE_STEP as f64).round_ties_even() as usize;
        steps.max(1) * PAGE_STEP
    };
    let (columns, rows) = (fit(width), fit(height));
    let scale = (width as f64 / columns as f64, height as f64 / rows as f64);

    let mut values = vec![0.0; 3 * columns * rows];
    for row in 0..rows {
        let y = (row as f64 + 0.5) * scale.1 - 0.5 - margin as f64;
        for column in 0..columns {
            let x = (column as f64 + 0.5) * scale.0 - 0.5 - margin as f64;
            for (channel, value) in blend(image, x, y, Outside::White).into_iter().enumerate() {
                values[(channel * rows + row) * columns + column] =
                    (value / 255.0 - PAGE_MEAN[channel]) / PAGE_DEVIATION[channel];
            }
        }
    }
    Page { input: Tensor { shape: vec![1, 3, rows, columns], values }, margin: margin as f64, scale }
}

/// นอกขอบภาพถือว่าเป็นสีอะไร.
#[derive(Clone, Copy)]
enum Outside {
    White,
    Edge,
}

/// สี (B, G, R) ที่ตำแหน่งเศษพิกเซล เฉลี่ยจาก 4 พิกเซลรอบ ๆ.
fn blend(image: &Image, x: f64, y: f64, outside: Outside) -> [f32; 3] {
    let (left, top) = (x.floor(), y.floor());
    let (right_share, bottom_share) = ((x - left) as f32, (y - top) as f32);
    let (last_x, last_y) = (image.width() as i64 - 1, image.height() as i64 - 1);
    let pixel = |x: i64, y: i64| {
        let (inside_x, inside_y) = (x.clamp(0, last_x), y.clamp(0, last_y));
        match outside {
            Outside::White if (inside_x, inside_y) != (x, y) => [255.0; 3],
            _ => image.bgr(inside_x as usize, inside_y as usize).map(f32::from),
        }
    };
    let (left, top) = (left as i64, top as i64);
    let above = (pixel(left, top), pixel(left + 1, top));
    let below = (pixel(left, top + 1), pixel(left + 1, top + 1));
    std::array::from_fn(|channel| {
        let mix = |a: f32, b: f32, share: f32| a + (b - a) * share;
        let above = mix(above.0[channel], above.1[channel], right_share);
        let below = mix(below.0[channel], below.1[channel], right_share);
        mix(above, below, bottom_share)
    })
}

impl Page {
    /// กรอบของแต่ละบรรทัด เป็นพิกเซลของภาพจริง. `chances` = ผลของตัวหาบรรทัด หนึ่งค่าต่อหนึ่งจุดของข้อมูลเข้า.
    pub fn line_boxes(&self, image: &Image, chances: &[f32]) -> Vec<Rect> {
        let (rows, columns) = (self.input.shape[2], self.input.shape[3]);
        if chances.len() != rows * columns {
            return Vec::new();
        }
        let (right, bottom) = (image.width() as f64 - 1.0, image.height() as f64 - 1.0);
        blobs(chances, columns)
            .into_iter()
            .filter(|blob| blob.is_text(chances, columns))
            .map(|blob| {
                let (w, h) = ((blob.x.len() - 1) as f64, (blob.y.len() - 1) as f64);
                let grow = w * h * GROW / (2.0 * (w + h));
                let across = |at: f64| (at * self.scale.0 - self.margin).clamp(0.0, right);
                let down = |at: f64| (at * self.scale.1 - self.margin).clamp(0.0, bottom);
                let (x, y) = (across(blob.x.start as f64 - grow), down(blob.y.start as f64 - grow));
                let end = (blob.x.end as f64 - 1.0 + grow, blob.y.end as f64 - 1.0 + grow);
                Rect { x, y, w: across(end.0) - x, h: down(end.1) - y }
            })
            .filter(|line| line.w >= 2.0 && line.h >= 2.0)
            .fold(Vec::new(), join_neighbours)
    }
}

/// รวมกรอบที่อยู่บรรทัดเดียวกันและห่างกันไม่ถึง [`SPLIT_GAP`]: ชื่อที่ถูกหั่นเป็นสองกรอบต้องอ่านเป็นชื่อเดียว
/// ไม่งั้น "Exalted Orb ชั้นสูง" จะเหลือแค่ "Exalted Orb" ซึ่งเป็นของคนละชิ้น.
fn join_neighbours(mut lines: Vec<Rect>, mut line: Rect) -> Vec<Rect> {
    let same_line = |a: &Rect, b: &Rect| {
        let (shorter, taller) = (a.h.min(b.h), a.h.max(b.h));
        let shared = a.bottom().min(b.bottom()) - a.y.max(b.y);
        let gap = a.x.max(b.x) - a.right().min(b.right());
        shared > 0.6 * shorter && taller < 2.0 * shorter && gap < SPLIT_GAP * shorter
    };
    while let Some(at) = lines.iter().position(|other| same_line(other, &line)) {
        line = line.union(&lines.swap_remove(at));
    }
    lines.push(line);
    lines
}

/// กลุ่มจุดที่ติดกัน.
struct Blob {
    x: Range<usize>,
    y: Range<usize>,
}

impl Blob {
    fn is_text(&self, chances: &[f32], columns: usize) -> bool {
        if self.x.len().min(self.y.len()) <= MIN_BOX_SIDE {
            return false;
        }
        let total: f32 =
            self.y.clone().map(|y| chances[y * columns..][self.x.clone()].iter().sum::<f32>()).sum();
        total / (self.x.len() * self.y.len()) as f32 >= BOX_CHANCE
    }
}

fn blobs(chances: &[f32], columns: usize) -> Vec<Blob> {
    let rows = chances.len() / columns;
    let mut waiting: Vec<bool> = chances.iter().map(|&chance| chance > INK_CHANCE).collect();
    let mut found = Vec::new();
    let mut queue = Vec::new();
    for start in 0..waiting.len() {
        if !std::mem::take(&mut waiting[start]) {
            continue;
        }
        let (x, y) = (start % columns, start / columns);
        let mut blob = Blob { x: x..x + 1, y: y..y + 1 };
        queue.push((x, y));
        while let Some((x, y)) = queue.pop() {
            blob.x = blob.x.start.min(x)..blob.x.end.max(x + 1);
            blob.y = blob.y.start.min(y)..blob.y.end.max(y + 1);
            for next_y in y.saturating_sub(1)..(y + 2).min(rows) {
                for next_x in x.saturating_sub(1)..(x + 2).min(columns) {
                    if std::mem::take(&mut waiting[next_y * columns + next_x]) {
                        queue.push((next_x, next_y));
                    }
                }
            }
        }
        found.push(blob);
    }
    found
}

/// ภาพหนึ่งบรรทัด: ตัวหนังสือดำบนพื้นขาว สูง [`STRIP_HEIGHT`] เสมอ.
pub struct Strip {
    pub bounds: Rect,
    width: usize,
    gray: Vec<u8>,
}

/// ภาพเดิมที่ยืดแนวนอน สำหรับอ่านซ้ำ: ตัวเลขซ้ำที่ชิดกัน ("11") จะห่างพอให้นับได้.
pub fn stretched(image: &Image, bounds: Rect) -> Strip {
    strip(image, bounds, 1.4)
}

/// ตัดบรรทัดออกจากภาพ แยกตรงที่ว่างกว้าง ๆ (สองคอลัมน์ที่ตัวหาบรรทัดรวมเป็นกรอบเดียว).
pub fn strips(image: &Image, line: Rect) -> Vec<Strip> {
    let whole = strip(image, line, 1.0);
    let texts = whole.texts();
    let is_whole = |text: &Range<usize>| {
        let gap = (SPLIT_GAP * STRIP_HEIGHT as f64) as usize;
        text.start < gap && whole.width - text.end < gap
    };
    if whole.width < 4 * STRIP_HEIGHT || texts.is_empty() || (texts.len() == 1 && is_whole(&texts[0])) {
        return vec![whole];
    }
    let pad = 0.15 * STRIP_HEIGHT as f64;
    let at = |column: f64| line.x + (column / whole.width as f64).clamp(0.0, 1.0) * line.w;
    texts
        .into_iter()
        .map(|text| {
            let (x, right) = (at(text.start as f64 - pad), at(text.end as f64 + pad));
            strip(image, Rect { x, w: right - x, ..line }, 1.0)
        })
        .collect()
}

fn strip(image: &Image, bounds: Rect, stretch: f64) -> Strip {
    let width = (STRIP_HEIGHT as f64 * stretch * bounds.w / bounds.h)
        .ceil()
        .clamp(1.0, MAX_STRIP_WIDTH as f64) as usize;
    let mut gray = Vec::with_capacity(width * STRIP_HEIGHT);
    for row in 0..STRIP_HEIGHT {
        let y = bounds.y + (row as f64 + 0.5) * bounds.h / STRIP_HEIGHT as f64 - 0.5;
        for column in 0..width {
            let x = bounds.x + (column as f64 + 0.5) * bounds.w / width as f64 - 0.5;
            let [blue, green, red] = blend(image, x, y, Outside::Edge);
            gray.push((0.114 * blue + 0.587 * green + 0.299 * red).round() as u8);
        }
    }
    flatten(&mut gray, width);
    Strip { bounds, width, gray }
}

/// ทำให้เป็นตัวหนังสือดำบนพื้นขาว ไม่ว่าเดิมสีอะไร: พื้นหลังของแต่ละคอลัมน์ดูจากขอบบนและล่างของบรรทัด.
fn flatten(gray: &mut [u8], width: usize) {
    const EDGE: usize = STRIP_HEIGHT / 6;
    let backdrop: Vec<u8> = (0..width)
        .map(|x| {
            let rows = (0..EDGE).chain(STRIP_HEIGHT - EDGE..STRIP_HEIGHT);
            let mut edge: Vec<u8> = rows.map(|y| gray[y * width + x]).collect();
            edge.sort_unstable();
            edge[EDGE - 1].midpoint(edge[EDGE])
        })
        .collect();
    let half = STRIP_HEIGHT / 2;
    let smooth: Vec<u8> = (0..width)
        .map(|x| {
            let near = |step: usize| backdrop[(x + step).saturating_sub(half).min(width - 1)];
            let mut window: Vec<u8> = (0..=2 * half).map(near).collect();
            *window.select_nth_unstable(half).1
        })
        .collect();

    let mut counts = [0_usize; 256];
    for (at, value) in gray.iter_mut().enumerate() {
        *value = value.abs_diff(smooth[at % width]);
        counts[usize::from(*value)] += 1;
    }
    // ความต่างที่ 98% ของจุดไม่เกิน = ดำสนิท
    let enough = gray.len() * 98 / 100;
    let mut seen = 0;
    let darkest = counts.iter().position(|&count| {
        seen += count;
        seen >= enough
    });
    let full = darkest.unwrap_or(255).max(24) as f32;
    for value in gray {
        *value = 255 - (f32::from(*value) * 255.0 / full).min(255.0) as u8;
    }
}

impl Strip {
    pub fn width(&self) -> usize {
        self.width
    }

    /// ช่วงคอลัมน์ของข้อความที่มีที่ว่างกว้างคั่น.
    fn texts(&self) -> Vec<Range<usize>> {
        let gap = SPLIT_GAP * STRIP_HEIGHT as f64;
        let mut texts: Vec<Range<usize>> = Vec::new();
        for x in 0..self.width {
            if (0..STRIP_HEIGHT).all(|y| self.gray[y * self.width + x] >= 128) {
                continue;
            }
            match texts.last_mut() {
                Some(text) if ((x - text.end) as f64) < gap => text.end = x + 1,
                _ => texts.push(x..x + 1),
            }
        }
        texts
    }
}

/// รวมหลายบรรทัดเป็นข้อมูลเข้าก้อนเดียว บรรทัดที่สั้นกว่าเติมสีกลางทางขวา.
pub fn strip_batch(strips: &[Strip]) -> Tensor {
    let width = strips.iter().map(|strip| strip.width).max().unwrap_or(0).max(16);
    let plane = STRIP_HEIGHT * width;
    let mut values = vec![0.0; strips.len() * 3 * plane];
    for (strip, page) in strips.iter().zip(values.chunks_exact_mut(3 * plane)) {
        for (row, pixels) in strip.gray.chunks_exact(strip.width).enumerate() {
            for (x, &pixel) in pixels.iter().enumerate() {
                page[row * width + x] = f32::from(pixel) / 127.5 - 1.0;
            }
        }
        let (gray, copies) = page.split_at_mut(plane);
        copies.chunks_exact_mut(plane).for_each(|copy| copy.copy_from_slice(gray));
    }
    Tensor { shape: vec![strips.len(), 3, STRIP_HEIGHT, width], values }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub text: String,
    /// ความมั่นใจเฉลี่ยต่อตัวอักษร 0-1.
    pub confidence: f32,
    /// ตัวอักษรแรกและตัวสุดท้ายอยู่คอลัมน์ไหนของแถบ.
    span: (usize, usize),
}

impl Reading {
    /// อ่านครบทั้งแถบไหม. มีหมึกเลยตัวอักษรแรกหรือตัวสุดท้ายออกไปไกล = มีข้อความที่อ่านไม่ออก.
    pub fn covers(&self, strip: &Strip) -> bool {
        const LOOSE: usize = STRIP_HEIGHT * 3 / 4;
        let texts = strip.texts();
        let ends = texts.first().zip(texts.last());
        ends.is_none_or(|(first, last)| first.start + LOOSE >= self.span.0 && self.span.1 + LOOSE >= last.end)
    }
}

/// จำนวนคอลัมน์ของแถบต่อการทายหนึ่งครั้งของตัวอ่าน.
const COLUMNS_PER_STEP: usize = 8;

/// ผลของตัวอ่าน -> ข้อความ. ตัวอ่านทายทีละช่วงแคบ ๆ ตัวเดียวกันที่ติดกันนับเป็นตัวเดียว และช่วงที่ทาย 0 คือไม่มีอะไร.
pub fn decode(output: &Tensor, letters: &[char]) -> Vec<Reading> {
    let &[_, steps, classes] = output.shape.as_slice() else { return Vec::new() };
    if steps == 0 || classes == 0 {
        return Vec::new();
    }
    output.values.chunks_exact(steps * classes).map(|line| decode_line(line, classes, letters)).collect()
}

fn decode_line(chances: &[f32], classes: usize, letters: &[char]) -> Reading {
    let (mut text, mut total, mut count, mut previous) = (String::new(), 0.0, 0_u16, 0);
    let mut span = (0, 0);
    for (at, step) in chances.chunks_exact(classes).enumerate() {
        let best = step.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1));
        let Some((class, chance)) = best else { continue };
        if class != 0 && class != previous {
            // ตัวสุดท้ายต่อจากรายการตัวอักษรคือช่องว่าง
            text.push(letters.get(class - 1).copied().unwrap_or(' '));
            total += chance;
            count += 1;
            span = (if count == 1 { at * COLUMNS_PER_STEP } else { span.0 }, (at + 1) * COLUMNS_PER_STEP);
        }
        previous = class;
    }
    Reading { text, confidence: total / f32::from(count.max(1)), span }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(width: usize, height: usize, shade: u8) -> Vec<u8> {
        [shade, shade, shade, 255].repeat(width * height)
    }

    #[test]
    fn line_boxes_should_come_back_in_picture_pixels() {
        let image = Image::new(plain(1920, 1080, 0), 1920, 1080).unwrap();
        let page = page(&image);
        let (rows, columns) = (page.input.shape[2], page.input.shape[3]);
        assert_eq!((rows, columns), (736, 1280));
        let mut chances = vec![0.0; rows * columns];
        for y in 100..110 {
            chances[y * columns + 200..y * columns + 400].fill(0.9);
        }
        // จุดเล็ก ๆ ไม่ใช่ตัวหนังสือ
        chances[5 * columns + 5] = 0.9;
        let boxes = page.line_boxes(&image, &chances);
        assert_eq!(boxes.len(), 1);
        let line = boxes[0];
        // ขยายกรอบ 6.46 จุด: 199 * 9 * 1.5 / 416 แล้วคูณ 1.584 (แนวนอน) / 1.614 (แนวตั้ง) ลบขอบ 54
        let expected = [252.6, 588.2, 97.0, 132.4];
        for (got, want) in [line.x, line.right(), line.y, line.bottom()].into_iter().zip(expected) {
            assert!((got - want).abs() < 0.5, "{line:?}");
        }
    }

    #[test]
    fn split_name_should_become_one_line_again() {
        let part = |x: f64, w: f64, y: f64| Rect { x, y, w, h: 20.0 };
        let parts = [
            part(100.0, 80.0, 50.0),
            part(300.0, 40.0, 50.0),
            part(190.0, 60.0, 52.0),
            part(100.0, 80.0, 90.0),
        ];
        let mut lines = parts.into_iter().fold(Vec::new(), join_neighbours);
        lines.sort_by(|a, b| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap());
        let ends: Vec<_> = lines.iter().map(|line| (line.x, line.right(), line.y)).collect();
        assert_eq!(ends, [(100.0, 250.0, 50.0), (300.0, 340.0, 50.0), (100.0, 180.0, 90.0)]);
    }

    #[test]
    fn unread_tail_should_be_noticed() {
        let mut pixels = plain(200, 24, 20);
        for y in 7..17 {
            pixels[(y * 200 + 10) * 4..(y * 200 + 190) * 4].fill(230);
        }
        let image = Image::new(pixels, 200, 24).unwrap();
        let whole = &strips(&image, Rect { x: 0.0, y: 0.0, w: 200.0, h: 24.0 })[0];
        let read = |span| Reading { text: "Exalted Orb".into(), confidence: 0.97, span };
        assert!(read((24, 376)).covers(whole));
        assert!(!read((24, 240)).covers(whole));
        assert!(!read((200, 376)).covers(whole));
    }

    #[test]
    fn far_apart_texts_should_become_separate_strips() {
        let mut pixels = plain(400, 24, 20);
        for (from, to) in [(10, 60), (300, 380)] {
            for y in 7..17 {
                pixels[(y * 400 + from) * 4..(y * 400 + to) * 4].fill(230);
            }
        }
        let image = Image::new(pixels, 400, 24).unwrap();
        let found = strips(&image, Rect { x: 0.0, y: 0.0, w: 400.0, h: 24.0 });
        let ends: Vec<(i64, i64)> =
            found.iter().map(|s| (s.bounds.x as i64, s.bounds.right() as i64)).collect();
        assert_eq!(ends, [(6, 63), (296, 383)]);
    }

    #[test]
    fn decode_should_merge_repeats_and_skip_blanks() {
        let step = |class: usize| (0..4).map(move |k| if k == class { 0.7 } else { 0.1 });
        let values: Vec<f32> = [1, 1, 0, 1, 2, 3, 0].into_iter().flat_map(step).collect();
        let output = Tensor { shape: vec![1, 7, 4], values };
        let read = decode(&output, &['ก', 'ข']);
        assert_eq!(read[0].text, "กกข ");
        assert!((read[0].confidence - 0.7).abs() < 1e-6);
    }
}
