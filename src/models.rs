//! โครงข้อมูลราคา.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::SystemTime;

/// หน่วยเงินที่ผู้ใช้เลือกให้แสดง.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Currency {
    Divine,
    Exalted,
    Chaos,
}

impl Currency {
    pub const ALL: [Currency; 3] = [Currency::Divine, Currency::Exalted, Currency::Chaos];

    pub fn name(self) -> &'static str {
        match self {
            Currency::Divine => "divine",
            Currency::Exalted => "exalted",
            Currency::Chaos => "chaos",
        }
    }

    pub fn parse(name: &str) -> Option<Currency> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }

    /// หน่วยถัดไปเมื่อกดปุ่มสลับ.
    pub fn next(self) -> Currency {
        match self {
            Currency::Divine => Currency::Exalted,
            Currency::Exalted => Currency::Chaos,
            Currency::Chaos => Currency::Divine,
        }
    }
}

/// ราคาต่อชิ้นในสามสกุล ไม่ปัดเศษ (ปัดเฉพาะตอนแสดง ไม่งั้นของราคาต่ำ x จำนวนมากจะเพี้ยน).
/// `None` ในช่องไหน = response นั้นไม่มีอัตราของสกุลนั้น.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rates {
    pub divine: Option<f64>,
    pub exalted: Option<f64>,
    pub chaos: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PriceEntry {
    /// `None` = poe.ninja รู้จักไอเทมนี้ แต่ยังไม่มีข้อมูลซื้อขาย.
    pub market: Option<Rates>,
    /// ลิงก์รูปไอคอน (โหมดจำรูป) แค่เก็บลิงก์ ไม่ได้โหลด.
    pub icon: Option<Arc<str>>,
}

impl PriceEntry {
    pub fn value(&self, unit: Currency) -> Option<f64> {
        let rates = self.market?;
        match unit {
            Currency::Divine => rates.divine,
            Currency::Exalted => rates.exalted,
            Currency::Chaos => rates.chaos,
        }
    }
}

/// key -> ราคา ที่จำลำดับการใส่ไว้ด้วย (ลำดับมีผลกับชื่อที่โชว์เมื่อหลายชื่อใช้รูปเดียวกัน).
#[derive(Clone, Debug, Default)]
pub struct PriceMap {
    index: HashMap<Arc<str>, usize>,
    items: Vec<(Arc<str>, PriceEntry)>,
}

impl PriceMap {
    pub fn get(&self, key: &str) -> Option<&PriceEntry> {
        self.index.get(key).map(|&i| &self.items[i].1)
    }

    /// ใส่ทับได้ โดยคงลำดับเดิมไว้.
    pub fn insert(&mut self, key: &str, entry: PriceEntry) {
        match self.index.get(key) {
            Some(&i) => self.items[i].1 = entry,
            None => self.push(Arc::from(key), entry),
        }
    }

    pub fn insert_if_absent(&mut self, key: &Arc<str>, entry: &PriceEntry) {
        if !self.index.contains_key(key) {
            self.push(key.clone(), entry.clone());
        }
    }

    fn push(&mut self, key: Arc<str>, entry: PriceEntry) {
        self.index.insert(key.clone(), self.items.len());
        self.items.push((key, entry));
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Arc<str>, &PriceEntry)> {
        self.items.iter().map(|(k, e)| (k, e))
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// ราคาทั้งหมด ณ เวลาหนึ่ง มาจากลีกเดียวเสมอ. เผยแพร่เป็นก้อนเดียว ผู้อ่านจึงไม่เห็นของครึ่งเก่าครึ่งใหม่.
#[derive(Clone, Debug, Default)]
pub struct PriceSnapshot {
    pub league: String,
    pub prices: PriceMap,
    /// ความยาว key (ตัวอักษร) -> key ที่ยาวเท่านั้น ใช้ค้นแบบ fuzzy.
    pub keys_by_length: HashMap<usize, Vec<Arc<str>>>,
    /// ราคายูนีคแยกตามฐาน + corrupted (key จาก `client::variant_key`) ใช้กับโหมด Ctrl+C.
    pub variants: PriceMap,
    /// `None` = ยังไม่เคยดึงสำเร็จ.
    pub fetched_at: Option<SystemTime>,
    /// เวลาที่ดึงของราคาเก่าสุดที่ยังมาจากดิสก์; `None` = ไม่มีราคาจากดิสก์ปนอยู่.
    pub from_disk: Option<SystemTime>,
    /// หมวดที่ดึงรอบล่าสุดไม่ได้ (หมวดที่เคยดึงได้ยังใช้ราคารอบก่อน).
    pub failed: Vec<&'static str>,
}

impl PriceSnapshot {
    pub fn item_count(&self) -> usize {
        self.prices.len()
    }

    pub fn empty(league: &str) -> Self {
        PriceSnapshot { league: league.to_owned(), ..Default::default() }
    }

    pub fn new(league: &str, prices: PriceMap, variants: PriceMap) -> Self {
        let mut keys_by_length: HashMap<usize, Vec<Arc<str>>> = HashMap::new();
        for (key, _) in prices.iter() {
            keys_by_length.entry(key.chars().count()).or_default().push(key.clone());
        }
        PriceSnapshot { league: league.to_owned(), prices, keys_by_length, variants, ..Default::default() }
    }
}
