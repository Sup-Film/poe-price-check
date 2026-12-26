//! เกมภาษาไทย: F9 ตั้งแต่ภาพจนถึงราคาด้วยโมเดลจริง (`tests/thai.png` เป็นภาพจำลอง ไม่ใช่ภาพจากเกม)
//! และ Ctrl+C ตั้งแต่ข้อความจนถึงราคา.

use std::error::Error;
use std::sync::Arc;

use poe_price_check::clip_price::{ClipQuote, quote_item};
use poe_price_check::item_text::parse_item_text;
use poe_price_check::matcher::Match;
use poe_price_check::models::{Currency, PriceEntry, PriceMap, PriceSnapshot, Rates};
use poe_price_check::ninja::variant_key;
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

/// ราคาของข้อความที่เกมก๊อปให้ เมื่อ `names` ราคา 1, 2, 3… divine.
fn copied(names: &[&str], text: &str) -> Option<ClipQuote> {
    Some(quote_item(&snapshot(names), &parse_item_text(text)?))
}

fn currency(class: &str, name: &str, detail: &str) -> String {
    format!("ชนิดไอเทม: {class}\r\nความหายาก: เงินตรา\r\n{name}\r\n--------\r\n{detail}\r\n--------\r\nใช้")
}

/// ข้อความนี้ก๊อปจากเกมจริง (มาจากเทสต์ของ KEWI-hub ใน nokranger/poe-price-check).
const REAL_UNIQUE: &str = "ชนิดไอเทม: ไม้กายสิทธิ์\nความหายาก: ยูนิค\nGrasp of Undeath\nGalvanic Wand\n--------\n\
    ต้องการ: เลเวล 25, 46 Int\n--------\nเลเวลไอเทม: 65\n--------\nให้สกิล: ลักมานา เลเวล 14\n";

#[test]
fn copied_thai_unique_should_be_priced_by_its_english_name() {
    let quote = copied(&["grasp of undeath"], REAL_UNIQUE).unwrap();
    assert_eq!((&*quote.title, quote.total(Currency::Divine)), ("Grasp of Undeath", Some(1.0)));
    assert!(quote.tradeable);

    let corrupted = format!("{REAL_UNIQUE}--------\nมีมลทินคู่");
    assert_eq!(copied(&[], &corrupted).unwrap().title, "Grasp of Undeath (corrupted)");
    // มอดที่ลงท้ายด้วยคำเดียวกันไม่นับ
    let modded = format!("{REAL_UNIQUE}--------\nไอเทมนี้มีมลทิน");
    assert_eq!(copied(&[], &modded).unwrap().title, "Grasp of Undeath");
}

#[test]
fn copied_unique_with_a_thai_base_should_get_the_price_of_that_base() {
    let (right, other) = (
        variant_key("Clear Skies", "Delirium Tablet", false),
        variant_key("Clear Skies", "Breach Tablet", false),
    );
    let mut prices = snapshot(&["clear skies"]);
    prices.variants = snapshot(&[&other, &right]).prices;
    let item = parse_item_text("ชนิดไอเทม: แผ่นหิน\nความหายาก: ยูนิค\nClear Skies\nแผ่นหินเดลิเรียม").unwrap();
    // Trade API ต้องได้ชื่อฐานเป็นอังกฤษ
    assert_eq!(item.base_type, "Delirium Tablet");
    let quote = quote_item(&prices, &item);
    assert_eq!((quote.total(Currency::Divine), quote.note), (Some(2.0), None));
}

#[test]
fn copied_thai_stack_should_never_get_the_price_of_the_plain_orb() {
    let names = ["exalted orb", "greater exalted orb"];
    let quote = |name| copied(&names, &currency("เงินตรารวมกองได้", name, "ขนาดกอง: 1,200/20")).unwrap();
    assert_eq!(quote("Exalted Orb ชั้นสูง").total(Currency::Divine), Some(2400.0));
    assert_eq!(quote("Exalted Orb ชั้นสูง").title, "1200x Exalted Orb ชั้นสูง");
    assert_eq!(quote("Exalted Orb").total(Currency::Divine), Some(1200.0));
    // รู้จักแต่ไม่มีราคา, ไม่อยู่ในตาราง, และชื่อที่ไม่ครบ
    for name in ["Exalted Orb ไร้ที่ติ", "Exalted Orb ใหม่เอี่ยม", "Exalted Orb ชั้น"]
    {
        assert_eq!(quote(name).total(Currency::Divine), None, "{name}");
        assert!(quote(name).note.is_some());
    }
}

#[test]
fn copied_thai_uncut_gem_should_use_its_own_level() {
    let names = ["uncut spirit gem level 1", "uncut spirit gem level 19"];
    let quote = |name, detail| {
        copied(&names, &currency("หินพลังวิญญาณหยาบ", name, detail)).unwrap().total(Currency::Divine)
    };
    assert_eq!(quote("หินพลังวิญญาณหยาบ", "เลเวล: 19"), Some(2.0));
    assert_eq!(quote("หินพลังวิญญาณหยาบ (เลเวล 19)", "x"), Some(2.0));
    assert_eq!(quote("หินพลังวิญญาณหยาบ", "เลเวล: 18"), None);
    // เลเวลตัวละครไม่ใช่เลเวลของเจม
    assert_eq!(quote("หินพลังวิญญาณหยาบ", "เงื่อนไข:\nเลเวล: 19"), None);
}

#[test]
fn copied_thai_gear_should_say_why_it_has_no_price() {
    let note = |text| copied(&["utility belt", "gold ring"], text).unwrap().note.unwrap();
    let unknown = note("ชนิดไอเทม: เข็มขัด\nความหายาก: ยูนิค\nUtility Belt\n--------\nยังไม่ได้ตรวจสอบ");
    assert!(unknown.contains("identify"));
    assert!(note("ชนิดไอเทม: แหวน\nความหายาก: แรร์\nDoom Loop\nGold Ring").contains("rare"));
    assert!(note("ชนิดไอเทม: แหวน\nความหายาก: เมจิก\nGold Ring").contains("rare"));

    let moved = "ชนิดไอเทม: เข็มขัด\nความหายาก: ยูนิค\nคุณไม่สามารถใช้ไอเทมชิ้นนี้ได้ Stats ของไอเทมนี้จะไม่มีผล\n\
        --------\nMageblood\nUtility Belt\n--------\nมีมลทิน";
    assert_eq!(copied(&["mageblood"], moved).unwrap().title, "Mageblood (corrupted)");
}

#[test]
fn every_thai_name_should_be_priced_as_itself_when_copied() {
    for line in include_str!("../src/thai_names.tsv").lines() {
        let (key, name) = line.split_once('\t').unwrap();
        let quote = copied(&[key], &currency("เงินตรา", name, "x")).unwrap();
        // เจมที่ยังไม่ตัดราคาต่างกันตามเลเวล ไม่รู้เลเวลจึงบอกราคาไม่ได้
        let no_level = key.starts_with("uncut") && !key.contains("level");
        assert_eq!(quote.total(Currency::Divine), (!no_level).then_some(1.0), "{name}");
    }
}
