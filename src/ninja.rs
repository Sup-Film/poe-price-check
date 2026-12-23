//! หมวดราคาของ poe.ninja + แปลง JSON ที่ได้เป็นราคา. ไม่ต่อเน็ต (ส่วนดึงจริงอยู่ใน `client`).

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

use crate::models::{PriceEntry, PriceMap, Rates};
use crate::normalizer::normalize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CategoryKind {
    /// ของที่ซื้อขายใน exchange: `items[]` บอกชื่อ `lines[]` บอกราคา.
    Exchange,
    /// ยูนีค: ชื่ออยู่ใน `lines[]` ตรง ๆ และชื่อเดียวมีได้หลายบรรทัด.
    Unique,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Category {
    pub name: &'static str,
    pub kind: CategoryKind,
}

const fn exchange(name: &'static str) -> Category {
    Category { name, kind: CategoryKind::Exchange }
}

const fn unique(name: &'static str) -> Category {
    Category { name, kind: CategoryKind::Unique }
}

/// ทุกหมวดที่ดึง. ลำดับสำคัญ: ชื่อซ้ำข้ามหมวด หมวดที่มาก่อนชนะ (exchange ก่อนยูนีค).
/// ชื่อ type บางตัวไม่ตรงกับหน้าเว็บ: omens = Ritual, abyssal-bones = Abyss, liquid-emotions = Delirium.
///
/// ห้ามเพิ่ม PrecursorTablets: ชื่อเป็นแค่ฐาน ("Expedition Tablet") ทำให้ป้ายเมนู "Expedition"
/// ในเกมไป prefix match แล้วได้ราคาผิด.
pub const CATEGORIES: [Category; 23] = [
    exchange("Currency"),
    exchange("Fragments"),
    exchange("UncutGems"),
    exchange("LineageSupportGems"),
    exchange("Essences"),
    exchange("SoulCores"),
    exchange("Idols"),
    exchange("Runes"),
    exchange("Expedition"),
    exchange("Verisium"),
    exchange("Ritual"),
    exchange("Abyss"),
    exchange("Breach"),
    exchange("Delirium"),
    exchange("Forgemarks"),
    unique("UniqueWeapons"),
    unique("UniqueArmours"),
    unique("UniqueAccessories"),
    unique("UniqueFlasks"),
    unique("UniqueCharms"),
    unique("UniqueJewels"),
    unique("UniqueSanctumRelics"),
    unique("UniqueTablets"),
];

/// ตัวคั่นใน key ของราคาแยกตามฐาน. `normalize` ลบ "|" ทิ้งเสมอ จึงไม่ชนกับ key ปกติ.
pub const VARIANT_SEP: char = '|';

/// key ราคายูนีคแยกตามฐาน + corrupted.
pub fn variant_key(name: &str, base: &str, corrupted: bool) -> String {
    let suffix = if corrupted { "|corrupted" } else { "" };
    format!("{}{VARIANT_SEP}{}{suffix}", normalize(name), normalize(base))
}

pub fn parse_prices(kind: CategoryKind, raw: &str) -> Result<PriceMap, String> {
    let response: Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    if !response.is_object() {
        return Err("overview ไม่ใช่ JSON object".into());
    }
    Ok(match kind {
        CategoryKind::Exchange => parse_exchange(&response),
        CategoryKind::Unique => parse_uniques(&response),
    })
}

fn parse_exchange(response: &Value) -> PriceMap {
    let items: HashMap<String, (&str, Option<Arc<str>>)> = list(response, "items")
        .filter_map(|item| Some((id_of(item)?, (text(item, "name")?, text(item, "image").map(Arc::from)))))
        .collect();
    let converter = Converter::of(response);
    let mut prices = PriceMap::default();
    for line in list(response, "lines") {
        let Some((name, icon)) = id_of(line).and_then(|id| items.get(&id)) else { continue };
        let Some(value) = primary_value(line) else { continue };
        let key = normalize(name);
        if !key.is_empty() {
            prices.insert(&key, converter.entry(value, icon.clone()));
        }
    }
    prices
}

/// บรรทัดไหนน่าจะเป็นชิ้นที่ผู้เล่นถืออยู่ที่สุด: ไม่ corrupted, มีราคา, แล้วขายกันเยอะสุด.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
struct Rank {
    clean: bool,
    priced: bool,
    listings: f64,
}

fn parse_uniques(response: &Value) -> PriceMap {
    let converter = Converter::of(response);
    let mut ranks: HashMap<String, Rank> = HashMap::new();
    let mut prices = PriceMap::default();
    for line in list(response, "lines") {
        let Some(value) = primary_value(line) else { continue };
        let name = normalize(text(line, "name").unwrap_or_default());
        if name.is_empty() {
            continue;
        }
        let corrupted = line.get("corrupted").and_then(Value::as_bool).unwrap_or(false);
        let listings = line.get("listingCount").and_then(Value::as_f64).unwrap_or(0.0);
        let rank = Rank { clean: !corrupted, priced: value.is_some(), listings };
        let base = text(line, "baseType").map(normalize).filter(|base| !base.is_empty());
        let variant = base.map(|base| variant_key(&name, &base, corrupted));
        for key in std::iter::once(name).chain(variant) {
            if ranks.get(&key).is_none_or(|best| rank > *best) {
                prices.insert(&key, converter.entry(value, text(line, "icon").map(Arc::from)));
                ranks.insert(key, rank);
            }
        }
    }
    prices
}

/// แปลง primaryValue เป็นสามสกุล. `rates[x]` = กี่ x เท่ากับ 1 หน่วยของสกุล primary.
struct Converter {
    per_primary: Rates,
}

impl Converter {
    fn of(response: &Value) -> Self {
        let core = response.get("core");
        let primary = core.and_then(|c| text(c, "primary")).filter(|p| !p.is_empty()).unwrap_or("divine");
        let rate = |unit: &str| {
            if unit == primary {
                return Some(1.0);
            }
            core?.get("rates")?.get(unit)?.as_f64().filter(|rate| *rate != 0.0)
        };
        Converter {
            per_primary: Rates { divine: rate("divine"), exalted: rate("exalted"), chaos: rate("chaos") },
        }
    }

    fn entry(&self, value: Option<f64>, icon: Option<Arc<str>>) -> PriceEntry {
        let market = value.map(|value| {
            let convert = |rate: Option<f64>| rate.map(|rate| value * rate);
            Rates {
                divine: convert(self.per_primary.divine),
                exalted: convert(self.per_primary.exalted),
                chaos: convert(self.per_primary.chaos),
            }
        });
        PriceEntry { market, icon }
    }
}

/// `None` = ค่าผิดรูป ต้องข้ามบรรทัดนี้; `Some(None)` = รู้จักไอเทมแต่ยังไม่มีการซื้อขาย.
fn primary_value(line: &Value) -> Option<Option<f64>> {
    match line.get("primaryValue") {
        None | Some(Value::Null) => Some(None),
        Some(value) => value.as_f64().map(Some),
    }
}

/// id เป็นได้ทั้งข้อความและตัวเลข.
fn id_of(value: &Value) -> Option<String> {
    value.get("id").filter(|id| !id.is_null()).map(Value::to_string)
}

fn text<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field)?.as_str()
}

fn list<'a>(value: &'a Value, field: &str) -> impl Iterator<Item = &'a Value> {
    value.get(field).and_then(Value::as_array).into_iter().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Currency;

    #[test]
    fn exchange_should_convert_rates_and_skip_only_bad_rows() {
        let raw = r#"{"core": {"primary": "divine", "rates": {"exalted": 100}},
            "items": [{"id": 1, "name": "Exalted Orb", "image": "u"}, {"id": 2, "name": "New Orb"}, {"id": 3}],
            "lines": [{"id": 1, "primaryValue": 0.5}, {"id": 2, "primaryValue": null},
                      {"id": 3, "primaryValue": 1}, {"id": 1, "primaryValue": "?"}, 7]}"#;
        let prices = parse_prices(CategoryKind::Exchange, raw).unwrap();
        let exalted = prices.get("exalted orb").unwrap();
        // ไม่มีอัตรา chaos = ไม่มีราคา chaos ห้ามเดา
        assert_eq!(Currency::ALL.map(|unit| exalted.value(unit)), [Some(0.5), Some(50.0), None]);
        assert!(prices.get("new orb").is_some_and(|entry| entry.market.is_none()));
        assert_eq!(prices.len(), 2);
    }

    #[test]
    fn unique_should_prefer_clean_then_priced_then_most_listed() {
        let line = |value: &str, corrupted: bool, listings: u32| {
            format!(
                r#"{{"name": "Belt", "baseType": "Sash", "primaryValue": {value}, "corrupted": {corrupted}, "listingCount": {listings}}}"#
            )
        };
        let lines = [line("9", true, 99), line("null", false, 50), line("2", false, 5), line("3", false, 7)];
        let raw = format!(r#"{{"lines": [{}]}}"#, lines.join(","));
        let prices = parse_prices(CategoryKind::Unique, &raw).unwrap();
        let divine = |key: &str| prices.get(key).and_then(|entry| entry.value(Currency::Divine));
        assert_eq!(divine("belt"), Some(3.0));
        assert_eq!(divine(&variant_key("Belt", "Sash", true)), Some(9.0));
    }

    #[test]
    fn web_page_instead_of_json_should_be_an_error() {
        assert!(parse_prices(CategoryKind::Exchange, "<html>").is_err());
        assert!(parse_prices(CategoryKind::Exchange, "[]").is_err());
    }
}
