//! ตีราคาไอเทมจากข้อความ Ctrl+C. ข้อความจากเกมเป็นชื่อเป๊ะ จึงจับคู่แบบ exact เท่านั้น
//! (fuzzy มีไว้ทน OCR ใช้ที่นี่มีแต่เสี่ยงได้ราคาผิดชิ้น).

use crate::item_text::{ParsedItem, Rarity};
use crate::matcher::{Gem, resolve_gem};
use crate::models::{Currency, PriceEntry, PriceSnapshot};
use crate::ninja::{VARIANT_SEP, variant_key};
use crate::normalizer::normalize;
use crate::thai_names::{self, is_thai};

const NO_PRICE: &str = "ไม่มีราคาใน poe.ninja";
const NO_TRADE_DATA: &str = "poe.ninja ยังไม่มีข้อมูลซื้อขาย";

#[derive(Clone, Debug, PartialEq)]
pub struct ClipQuote {
    pub title: String,
    /// ราคาต่อชิ้น; `None` = ไม่มีราคา ดูเหตุผลใน `note`.
    pub entry: Option<PriceEntry>,
    pub quantity: u32,
    /// เหตุที่ไม่มีราคา หรือข้อควรระวังของราคาที่โชว์.
    pub note: Option<&'static str>,
    /// ถามราคาเทรดของ GGG ได้ไหม (เฉพาะยูนีคที่ identify แล้ว).
    pub tradeable: bool,
}

impl ClipQuote {
    pub fn without_price(title: &str, note: &'static str) -> Self {
        ClipQuote { title: title.to_owned(), entry: None, quantity: 1, note: Some(note), tradeable: false }
    }

    pub fn total(&self, unit: Currency) -> Option<f64> {
        Some(self.entry.as_ref()?.value(unit)? * f64::from(self.quantity))
    }
}

pub fn quote_item(snapshot: &PriceSnapshot, item: &ParsedItem) -> ClipQuote {
    if item.unidentified {
        return ClipQuote::without_price(&item.base_type, "ยังไม่ identify — ตีราคาไม่ได้");
    }
    match item.rarity {
        Rarity::Unique => quote_unique(snapshot, item),
        Rarity::Rare | Rarity::Magic => {
            ClipQuote::without_price(&item.name, "ของ rare/magic ตีราคาตาม mod ไม่ได้")
        }
        Rarity::Gem | Rarity::Other => quote_by_name(snapshot, item),
    }
}

/// แปลงมูลค่าหน่วย divine เป็นหน่วยอื่นด้วยอัตราของ Divine Orb. `None` = ไม่มีอัตราของหน่วยนั้น.
pub fn divine_to(unit: Currency, divine: f64, snapshot: &PriceSnapshot) -> Option<f64> {
    if unit == Currency::Divine {
        return Some(divine);
    }
    Some(divine * snapshot.prices.get("divine orb")?.value(unit)?)
}

fn quote_unique(snapshot: &PriceSnapshot, item: &ParsedItem) -> ClipQuote {
    let (entry, warning) = unique_price(snapshot, item);
    let title = if item.corrupted { format!("{} (corrupted)", item.name) } else { item.name.clone() };
    let note = missing_data_note(entry).or(warning);
    ClipQuote { title, entry: entry.cloned(), quantity: 1, note, tradeable: true }
}

/// (ราคา, ข้อควรระวัง): ฐาน + corrupted ตรง, ฐานเดียวกันอีกสถานะ, แล้วค่อยราคาตามชื่อ.
fn unique_price<'a>(
    snapshot: &'a PriceSnapshot,
    item: &ParsedItem,
) -> (Option<&'a PriceEntry>, Option<&'static str>) {
    let of_base = |corrupted| snapshot.variants.get(&variant_key(&item.name, &item.base_type, corrupted));
    if let Some(entry) = of_base(item.corrupted) {
        return (Some(entry), None);
    }
    if let Some(entry) = of_base(!item.corrupted) {
        let warning = if item.corrupted {
            "ราคาของชิ้นที่ไม่ corrupted"
        } else {
            "ราคาของชิ้นที่ corrupted"
        };
        return (Some(entry), Some(warning));
    }
    let name = normalize(&item.name);
    let entry = snapshot.prices.get(&name);
    let prefix = format!("{name}{VARIANT_SEP}");
    let has_other_base = entry.is_some() && snapshot.variants.iter().any(|(key, _)| key.starts_with(&prefix));
    (entry, has_other_base.then_some("ราคาของฐานอื่น"))
}

fn quote_by_name(snapshot: &PriceSnapshot, item: &ParsedItem) -> ClipQuote {
    let entry = price_key(item).and_then(|key| match resolve_gem(&key) {
        Gem::Key(gem) => snapshot.prices.get(&gem),
        Gem::Unknown => None,
        Gem::No => snapshot.prices.get(&key),
    });
    let title = if item.stack > 1 { format!("{}x {}", item.stack, item.name) } else { item.name.clone() };
    ClipQuote {
        title,
        entry: entry.cloned(),
        quantity: item.stack,
        note: missing_data_note(entry),
        tradeable: false,
    }
}

/// `None` = ชื่อไทยที่ไม่อยู่ในตาราง. ห้ามเดาจากส่วนที่เป็นอังกฤษ: "Exalted Orb ชั้นสูง" ไม่ใช่ "Exalted Orb".
fn price_key(item: &ParsedItem) -> Option<String> {
    let name = &item.name;
    if is_thai(name) {
        // เกมเขียนเลเวลของเจมไว้คนละบรรทัดกับชื่อ แต่ในตารางเลเวลเป็นส่วนหนึ่งของชื่อ
        let with_level =
            item.gem_level.and_then(|level| thai_names::exact(&format!("{name} (เลเวล {level})")));
        return with_level.or_else(|| thai_names::exact(name)).map(str::to_owned);
    }
    Some(match item.gem_level {
        Some(level) if !name.to_lowercase().contains("level") => normalize(&format!("{name} Level {level}")),
        _ => normalize(name),
    })
}

fn missing_data_note(entry: Option<&PriceEntry>) -> Option<&'static str> {
    match entry {
        None => Some(NO_PRICE),
        Some(entry) if entry.market.is_none() => Some(NO_TRADE_DATA),
        Some(_) => None,
    }
}
