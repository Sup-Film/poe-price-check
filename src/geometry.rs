//! สี่เหลี่ยมที่ใช้ร่วมกัน.

/// พื้นที่เป็นพิกเซลเต็ม. จอทางซ้าย/บนของจอหลักมี `left`/`top` ติดลบได้.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

/// กรอบบนภาพ ละเอียดระดับเศษพิกเซล.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn center_y(&self) -> f64 {
        self.y + self.h / 2.0
    }

    /// กรอบเล็กสุดที่ครอบทั้งสอง.
    pub fn union(&self, other: &Rect) -> Rect {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Rect { x, y, w: self.right().max(other.right()) - x, h: self.bottom().max(other.bottom()) - y }
    }

    pub fn overlaps_horizontally(&self, other: &Rect) -> bool {
        self.x < other.right() && other.x < self.right()
    }

    pub fn overlaps(&self, other: &Rect) -> bool {
        self.overlaps_horizontally(other) && self.y < other.bottom() && other.y < self.bottom()
    }
}
