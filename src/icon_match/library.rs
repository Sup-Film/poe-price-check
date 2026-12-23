//! ไอคอนต้นแบบทั้งหมด จัดกลุ่มตามขนาดช่อง.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use super::stencil::{NAVY, Stencil, least_pixels};
use super::{CELL, COARSE, FINE, Marks};
use crate::image::Image;

/// ขนาดของไอเทมเป็นช่อง (กว้าง, สูง).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Shape {
    pub cols: usize,
    pub rows: usize,
}

impl Shape {
    pub const SINGLE: Shape = Shape { cols: 1, rows: 1 };
}

/// รูปหนึ่งรูป. หลายไอเทมใช้รูปเดียวกันเป๊ะได้ จึงมีหลาย key แต่เทียบครั้งเดียว
/// ไม่งั้นรูปฝาแฝดจะแย่งที่กันในรายชื่อที่คัดไว้ แล้วตัวที่ราคาถูกสุดอาจหลุดไป.
pub struct Icon {
    pub keys: Vec<Arc<str>>,
    coarse: Image,
    fine: Image,
}

impl Icon {
    /// รูปที่ย่อเหลือช่องละ `cell` พิกเซล.
    pub(super) fn scaled(&self, cell: usize) -> &Image {
        if cell == COARSE { &self.coarse } else { &self.fine }
    }
}

/// ไอคอนต้นฉบับหนึ่งไฟล์ก่อนเข้าคลัง: BGRA premultiplied ขนาดช่องละ [`CELL`] พิกเซล.
pub struct IconSource {
    pub key: Arc<str>,
    pub picture: Image,
    /// รูปเดียวกันที่ย่อมาจากต้นฉบับตรง ๆ เหลือช่องละ [`COARSE`] พิกเซล.
    pub coarse: Image,
}

#[derive(Default)]
pub struct IconLibrary {
    groups: BTreeMap<Shape, IconGroup>,
    len: usize,
}

impl IconLibrary {
    pub fn new(sources: impl IntoIterator<Item = IconSource>) -> Self {
        let mut icons: BTreeMap<Shape, Vec<Icon>> = BTreeMap::new();
        let mut known: HashMap<(Shape, Vec<u8>), usize> = HashMap::new();
        let mut len = 0;
        for IconSource { key, picture, coarse } in sources {
            let shape = Shape { cols: picture.width() / CELL, rows: picture.height() / CELL };
            let group = icons.entry(shape).or_default();
            let twin = *known.entry((shape, picture.pixels().to_vec())).or_insert(group.len());
            match group.get_mut(twin) {
                Some(icon) => icon.keys.push(key),
                None => group.push(Icon { keys: vec![key], coarse, fine: picture.shrink(CELL / FINE) }),
            }
            len += 1;
        }
        let groups = icons.into_iter().map(|(shape, icons)| (shape, IconGroup::new(shape, icons))).collect();
        IconLibrary { groups, len }
    }

    /// จำนวนไอคอนที่ใส่เข้ามา (นับรูปฝาแฝดด้วย).
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// ทุกกลุ่ม เรียงตามขนาดช่อง.
    pub(super) fn groups(&self) -> impl Iterator<Item = &IconGroup> {
        self.groups.values()
    }

    pub(super) fn group(&self, shape: Shape) -> Option<&IconGroup> {
        self.groups.get(&shape)
    }
}

pub(super) struct IconGroup {
    pub shape: Shape,
    pub icons: Vec<Icon>,
    coarse: Sheet,
    /// ใช้คัดของใน stash ช่องเล็กเท่านั้น จึงมีเฉพาะของช่องเดียว.
    fine: Option<Sheet>,
}

impl IconGroup {
    fn new(shape: Shape, icons: Vec<Icon>) -> Self {
        let coarse = Sheet::new(&icons, shape, COARSE);
        let fine = (shape == Shape::SINGLE).then(|| Sheet::new(&icons, shape, FINE));
        IconGroup { shape, icons, coarse, fine }
    }

    pub fn sheet(&self, cell: usize) -> &Sheet {
        self.fine.as_ref().filter(|_| cell == FINE).unwrap_or(&self.coarse)
    }
}

/// รูปทุกตัวของกลุ่ม วางบนพื้นน้ำเงินและปัดเหลือ 8 บิต เรียงติดกันให้คัดตัวเลือกได้เร็ว
/// (คะแนนจริงคิดใหม่จาก [`Stencil`]).
pub(super) struct Sheet {
    pub cell: usize,
    width: usize,
    /// ลำดับใน `IconGroup::icons` ของแต่ละแถว (รูปที่ใสหรือเรียบเกินไม่อยู่ในนี้).
    pub members: Vec<usize>,
    colours: Vec<u8>,
    /// 255 = พิกเซลที่ใช้เทียบ, 0 = ไม่ใช้.
    masks: Vec<u8>,
    samples: usize,
}

/// ค่าสถิติของรูปหนึ่งเมื่อเว้นส่วนที่ตัวเลขทับ.
#[derive(Clone, Copy)]
pub(super) struct RowStats {
    count: f64,
    mean: f64,
    variance: f64,
}

/// ชั้นคัด: เหลือพิกเซลน้อยกว่าเท่านี้ของช่อง คะแนนเชื่อไม่ได้.
const THIN: f64 = 0.10;

impl Sheet {
    fn new(icons: &[Icon], shape: Shape, cell: usize) -> Self {
        let samples = shape.cols * shape.rows * cell * cell * 3;
        let mut sheet = Sheet {
            cell,
            width: shape.cols * cell,
            members: Vec::new(),
            colours: Vec::new(),
            masks: Vec::new(),
            samples,
        };
        for (i, icon) in icons.iter().enumerate() {
            let Some(stencil) = Stencil::new(icon.scaled(cell), cell, Marks::NONE, NAVY) else { continue };
            sheet.members.push(i);
            sheet.colours.extend(stencil.values().iter().map(|value| ((value + 127) / 255) as u8));
            sheet.masks.extend(stencil.mask().iter().map(|&used| if used { 255 } else { 0 }));
        }
        sheet
    }

    /// ค่าสถิติของทุกรูป เรียงตาม `members`. `None` = เหลือพิกเซลน้อยเกินจะเทียบ หรือเรียบเกินไป.
    pub fn stats(&self, marks: Marks) -> Vec<Option<RowStats>> {
        let visible = self.visible(marks);
        self.rows()
            .map(|(colours, masks)| {
                let (mut count, mut total, mut squares) = (0_u32, 0_u32, 0_u32);
                for ((&colour, &mask), &seen) in colours.iter().zip(masks).zip(&visible) {
                    let colour = u32::from(colour & seen);
                    count += u32::from(mask & seen & 1);
                    total += colour;
                    squares += colour * colour;
                }
                let (count, total) = (f64::from(count), f64::from(total));
                if count < 3.0 * least_pixels(self.cell) {
                    return None;
                }
                let variance = f64::from(squares) - total * total / count;
                (variance > 1.0).then_some(RowStats { count, mean: total / count, variance })
            })
            .collect()
    }

    /// รูปผอมที่พอเว้นส่วนตัวเลขแล้วแทบไม่เหลือให้คัดในขนาดนี้ (ลำดับใน `IconGroup::icons`).
    pub fn thin(&self, stats: &[Option<RowStats>]) -> impl Iterator<Item = usize> {
        let least = 3.0 * (self.cell * self.cell) as f64 * THIN;
        let is_thin = move |stats: &Option<RowStats>| stats.is_none_or(|stats| stats.count < least);
        self.members.iter().zip(stats).filter(move |(_, stats)| is_thin(stats)).map(|(&member, _)| member)
    }

    /// คะแนนของภาพกับทุกรูป เรียงตาม `members`. เทียบไม่ได้ = 0.
    pub fn scores(&self, patch: &[u8], marks: Marks, stats: &[Option<RowStats>]) -> Vec<f64> {
        let patch: Vec<u8> =
            patch.iter().zip(self.visible(marks)).map(|(&value, seen)| value & seen).collect();
        self.rows()
            .zip(stats)
            .map(|((colours, masks), stats)| stats.map_or(0.0, |stats| stats.score(&patch, colours, masks)))
            .collect()
    }

    fn rows(&self) -> impl Iterator<Item = (&[u8], &[u8])> {
        self.colours.chunks_exact(self.samples).zip(self.masks.chunks_exact(self.samples))
    }

    /// 255 = มองเห็น, 0 = ตัวเลขทับ (เรียงแบบแยกสีเหมือนภาพที่เอามาเทียบ).
    fn visible(&self, marks: Marks) -> Vec<u8> {
        let pixels = self.samples / 3;
        (0..self.samples)
            .map(|i| i % pixels)
            .map(|p| if marks.hides(p % self.width, p / self.width, self.cell) { 0 } else { 255 })
            .collect()
    }
}

impl RowStats {
    fn score(self, patch: &[u8], colours: &[u8], masks: &[u8]) -> f64 {
        let (mut dot, mut total, mut squares) = (0_u32, 0_u32, 0_u32);
        for ((&value, &colour), &mask) in patch.iter().zip(colours).zip(masks) {
            let value = u32::from(value & mask);
            dot += value * u32::from(colour);
            total += value;
            squares += value * value;
        }
        let total = f64::from(total);
        let variance = f64::from(squares) - total * total / self.count;
        if variance <= 1.0 {
            return 0.0;
        }
        (f64::from(dot) - total * self.mean) / (variance * self.variance).sqrt()
    }
}
