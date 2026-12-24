//! F9 ในเกมภาษาไทย ตั้งแต่ภาพจนถึงราคา ด้วยโมเดลจริง (`tests/thai.png` เป็นภาพจำลอง ไม่ใช่ภาพจากเกม).

use std::error::Error;
use std::sync::Arc;

use poe_price_check::matcher::Match;
use poe_price_check::models::{Currency, PriceEntry, PriceMap, PriceSnapshot, Rates};
use poe_price_check::scan::price_lines;
use poe_price_check::win::imaging::Picture;
use poe_price_check::win::thai_ocr::read_lines;

fn snapshot(names: &[&str]) -> PriceSnapshot {
    let mut prices = PriceMap::default();
    for (name, value) in names.iter().zip(1_u32..) {
        let rates = Rates { divine: Some(f64::from(value)), exalted: None, chaos: None };
        prices.insert_if_absent(&Arc::from(*name), &PriceEntry { market: Some(rates), icon: None });
    }
    PriceSnapshot { prices, ..Default::default() }
}

#[test]
fn thai_picture_should_be_priced_as_the_right_items() -> Result<(), Box<dyn Error>> {
    let picture = Picture::open(include_bytes!("thai.png"))?;
    let (width, height) = picture.size()?;
    let lines = read_lines(&picture.scaled(width, height)?)?;
    // exalted orb ธรรมดามีราคาด้วย: ชั้นสูงต้องไม่ถูกจับเป็นตัวธรรมดา
    let names =
        ["exalted orb", "greater exalted orb", "chaos orb", "rune of vitality", "soul core of azcapa"];
    let mut rows = price_lines(&snapshot(&names), lines);
    rows.sort_by(|a, b| a.line.bounds.y.total_cmp(&b.line.bounds.y));
    let found: Vec<(&str, f64)> = rows
        .iter()
        .filter_map(|row| match &row.result {
            Match::Found { key, .. } => Some((&**key, row.total(Currency::Divine)?)),
            _ => None,
        })
        .collect();
    let expected = [
        ("greater exalted orb", 3.0 * 2.0),
        ("chaos orb", 3.0),
        ("rune of vitality", 12.0 * 4.0),
        ("soul core of azcapa", 5.0),
    ];
    assert_eq!(found, expected);
    Ok(())
}
