//! จำไอเทมจาก "รูปไอคอน" ในตาราง (Ritual, กระเป๋า, stash). การคำนวณล้วน ไม่แตะจอหรือเน็ต.
//!
//! ทำงานบนภาพที่ย่อให้ 1 ช่อง = [`CELL`] พิกเซลแล้ว:
//!   1. [`layout`]   หาตารางช่องจากเส้นคั่น และช่องเดี่ยวจากพื้นน้ำเงินที่มีขอบครบ
//!   2. [`matching`] ช่องที่มีของ เทียบกับรูปทุกตัวใน [`library`] ที่ขนาดช่องเท่ากัน
//!
//! [`numeral`] อ่านเลข II / III จากภาพก่อนย่อ.
//!
//! การเทียบทำสองชั้น: ชั้นหยาบคัดเหลือไม่กี่ตัว แล้วชั้นละเอียดตัดสิน.
//! คะแนน = normalized correlation รวมทุกช่องสี (1.0 = เหมือนเป๊ะ) จึงทนความสว่างต่างกัน
//! แต่ยังแยก omen ที่รูปทรงเดียวกันคนละสีได้.

pub mod layout;
pub mod library;
pub mod matching;
pub mod numeral;
pub(crate) mod parallel;
mod stencil;
pub mod tabs;

/// พิกเซลต่อช่อง หลังย่อภาพแล้ว.
pub const CELL: usize = 32;
/// พิกเซลต่อช่องของชั้นหยาบ.
pub const COARSE: usize = 8;
/// พิกเซลต่อช่องของชั้นละเอียด. ละเอียดกว่านี้กลับแย่ลง เพราะเหลื่อมแค่เศษพิกเซลลายเล็ก ๆ ก็ไม่ตรงกันแล้ว.
pub const FINE: usize = 16;

/// ส่วนของช่องที่ตัวเลขทับ หน่วย 1/32 ช่อง.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cover {
    pub left: u8,
    pub top: u8,
    pub right: u8,
    pub bottom: u8,
}

impl Cover {
    const fn new(left: u8, top: u8, right: u8, bottom: u8) -> Self {
        Cover { left, top, right, bottom }
    }

    fn area(self) -> usize {
        usize::from(self.right - self.left) * usize::from(self.bottom - self.top)
    }

    /// พิกเซล (x, y) ของรูปที่ย่อเหลือช่องละ `cell` พิกเซล ถูกทับไหม (ปัดขอบออก).
    fn hides(self, x: usize, y: usize, cell: usize) -> bool {
        let start = |edge: u8| usize::from(edge) * cell / CELL;
        let end = |edge: u8| (usize::from(edge) * cell).div_ceil(CELL);
        (start(self.left)..end(self.right)).contains(&x) && (start(self.top)..end(self.bottom)).contains(&y)
    }
}

/// ทุกส่วนของช่องที่ไม่เอามาเทียบ.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Marks([Option<Cover>; 2]);

impl Marks {
    const NONE: Marks = Marks([None, None]);

    fn area(self) -> usize {
        self.0.into_iter().flatten().map(Cover::area).sum()
    }

    fn hides(self, x: usize, y: usize, cell: usize) -> bool {
        self.0.into_iter().flatten().any(|cover| cover.hides(x, y, cell))
    }
}

/// ตำแหน่งตัวเลขในช่องแต่ละแบบ.
#[derive(Clone, Copy, Debug)]
pub enum NumberPlace {
    /// ซ้ายบน กว้างได้หลายแบบตามจำนวนหลัก (เรียงจากแคบ) ลองแบบที่เป็นไปได้ทั้งหมด.
    Corner(&'static [Marks]),
    /// ทับกลางรูป จึงหาตำแหน่งจริงจากภาพ.
    OverPicture,
}

/// ช่องแบบหนึ่งของเกม.
#[derive(Clone, Copy, Debug)]
pub struct CellKind {
    /// ขนาดช่องเทียบกับช่องปกติ.
    pub size: f64,
    /// ตารางกว้างสุดกี่ช่อง.
    pub cols: usize,
    numbers: NumberPlace,
    /// พิกเซลต่อช่องของชั้นคัดตัวเลือก.
    look: usize,
    /// ชั้นละเอียดลองกี่ตัวต่อช่อง.
    tries: usize,
    /// มั่นใจพอเมื่อคะแนนถึง `sure` หรือถึง `clear` และทิ้งห่างที่สอง `gap`.
    sure: f64,
    clear: f64,
    gap: f64,
    /// รูปจางกว่าไอคอนจริงต่ำกว่าเท่านี้ = เกมวาดไว้บอกว่าช่องนี้ของอะไร ไม่มีของ.
    faded: Option<f64>,
}

/// ขวาล่าง: เลข level / ขั้นของ currency (II, III) / ตรา "จองไว้" ของ Ritual.
const LOWER_RIGHT: Option<Cover> = Some(Cover::new(15, 18, 32, 32));

const fn upper_left(right: u8) -> Marks {
    Marks([Some(Cover::new(0, 0, right, 11)), LOWER_RIGHT])
}

impl CellKind {
    pub const NORMAL: CellKind = CellKind {
        size: 1.0,
        cols: 12,
        numbers: NumberPlace::Corner(&[upper_left(9), upper_left(18), upper_left(25)]),
        look: COARSE,
        tries: 32,
        sure: 0.84,
        clear: 0.80,
        gap: 0.10,
        faded: None,
    };
    /// แท็บเงิน ฯลฯ: เกมวาดรูปจาง ๆ ไว้ในช่องที่ยังไม่มีของ.
    pub const SINGLE: CellKind = CellKind { faded: Some(0.5), ..Self::NORMAL };
    /// แท็บ essence: เหมือนแท็บเงิน แต่ช่องเล็กกว่า.
    pub const ESSENCE: CellKind = CellKind { size: 0.88, ..Self::SINGLE };
    /// stash 24x24: ตัวเลขใหญ่เท่าเดิมในช่องที่เล็กลงครึ่งหนึ่ง จึงเหลือรูปให้เทียบน้อย.
    pub const SMALL: CellKind = CellKind {
        size: 0.5,
        cols: 24,
        numbers: NumberPlace::OverPicture,
        look: FINE,
        tries: 12,
        sure: 0.90,
        clear: 0.87,
        gap: 0.04,
        faded: None,
    };
}
