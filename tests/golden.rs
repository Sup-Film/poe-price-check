//! คำตอบต้องเหมือนชุดอ้างอิงใน `golden.json` ซึ่งได้จากเวอร์ชัน Python (v0.1.14) กับราคาจริงหนึ่งวัน
//! รวมชื่อที่จงใจทำให้เพี้ยนแบบที่ OCR อ่านผิด. ถ้าตั้งใจเปลี่ยนคำตอบ ให้แก้เฉพาะแถวที่เปลี่ยน.

use std::error::Error;

use poe_price_check::clip_price::quote_item;
use poe_price_check::expedition::lookup;
use poe_price_check::format::{compact_price, price};
use poe_price_check::item_text::parse_item_text;
use poe_price_check::matcher::{Match, Method, resolve};
use poe_price_check::models::{Currency, PriceEntry, PriceMap, PriceSnapshot, Rates};
use poe_price_check::scan::{Quantity, split_quantity};
use poe_price_check::specials::match_special;
use serde_json::{Value, json};

type Outcome = Result<(), Box<dyn Error>>;

fn golden() -> Result<Value, serde_json::Error> {
    serde_json::from_str(include_str!("golden.json"))
}

fn rows<'a>(golden: &'a Value, part: &str) -> &'a [Value] {
    let rows = golden[part].as_array().map(Vec::as_slice).unwrap_or_default();
    assert!(!rows.is_empty(), "ไม่มีชุดอ้างอิง {part}");
    rows
}

fn prices(golden: &Value, part: &str) -> PriceMap {
    let mut prices = PriceMap::default();
    for row in rows(golden, part) {
        let value = |at: usize| row[1][at].as_f64();
        let known = row[1].as_array().is_some_and(|values| values.iter().any(Value::is_number));
        let rates = Rates { divine: value(0), exalted: value(1), chaos: value(2) };
        let entry = PriceEntry { market: known.then_some(rates), icon: None };
        prices.insert(row[0].as_str().unwrap_or_default(), entry);
    }
    prices
}

fn snapshot(golden: &Value) -> PriceSnapshot {
    PriceSnapshot::new("Golden", prices(golden, "prices"), prices(golden, "variants"))
}

/// ทุกแถวของ `part` ต้องได้คำตอบเดิม.
fn check(golden: &Value, part: &str, answer: impl Fn(&Value) -> Value) {
    let differences: Vec<String> = rows(golden, part)
        .iter()
        .map(|row| (&row[0], &row[1], answer(&row[0])))
        .filter(|(_, expected, got)| !same(expected, got))
        .map(|(question, expected, got)| format!("{question}\n  เดิม {expected}\n  ได้  {got}"))
        .collect();
    assert!(differences.is_empty(), "{part} ต่างจากเดิม {}:\n{}", differences.len(), differences.join("\n"));
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap_or(f64::NAN), b.as_f64().unwrap_or(f64::NAN));
            (a - b).abs() <= 1e-9 * a.abs().max(1.0)
        }
        _ => a == b,
    }
}

#[test]
fn names_should_match_the_same_items() -> Outcome {
    let golden = golden()?;
    let snapshot = snapshot(&golden);
    check(&golden, "names", |name| {
        let result = resolve(&snapshot, name.as_str().unwrap_or_default());
        let (key, score) = match &result {
            Match::Found { key, method: Method::Fuzzy(score), .. } => (Some(&**key), Some(*score)),
            Match::Found { key, .. } => (Some(&**key), None),
            _ => (None, None),
        };
        json!([result.method_name(), key, score])
    });
    Ok(())
}

#[test]
fn lines_should_give_the_same_quantity_special_and_rumour() -> Outcome {
    check(&golden()?, "lines", |line| {
        let line = line.as_str().unwrap_or_default();
        let (quantity, name) = split_quantity(line);
        let quantity = match quantity {
            Quantity::Unstated => json!(1),
            Quantity::Count(count) => json!(count),
            Quantity::Unreadable => Value::Null,
        };
        let special = match_special(line).map(|special| special.text);
        json!([quantity, name, special, lookup(line).map(|rumour| rumour.name)])
    });
    Ok(())
}

#[test]
fn copied_items_should_get_the_same_quote() -> Outcome {
    let golden = golden()?;
    let snapshot = snapshot(&golden);
    check(&golden, "items", |text| {
        let Some(item) = parse_item_text(text.as_str().unwrap_or_default()) else { return Value::Null };
        let quote = quote_item(&snapshot, &item);
        let totals = Currency::ALL.map(|unit| quote.total(unit));
        json!([quote.title, quote.quantity, quote.note, quote.tradeable, totals])
    });
    Ok(())
}

#[test]
fn numbers_should_be_written_the_same_way() -> Outcome {
    check(&golden()?, "numbers", |number| {
        let number = number.as_f64().unwrap_or_default();
        json!([price(number), compact_price(number)])
    });
    Ok(())
}
