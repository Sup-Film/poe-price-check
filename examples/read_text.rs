//! อ่านตัวหนังสือไทยจากไฟล์ภาพ แล้วพิมพ์ทีละบรรทัด: x, y, กว้าง, สูง, ข้อความ, จำนวน, ชื่อของที่ F9 จะตีราคาให้.
//!
//! ใช้: `read_text <ภาพ>...` แต่ละภาพขึ้นต้นด้วย `# <ไฟล์> <มิลลิวินาที>`. ไม่ต่อเน็ต: ถือว่าของทุกชิ้นในตารางชื่อไทย
//! กับ orb ธรรมดาที่เกมภาษาไทยใช้ชื่ออังกฤษมีราคาหมด.

use std::error::Error;
use std::sync::Arc;
use std::time::Instant;

use poe_price_check::matcher::Match;
use poe_price_check::models::{PriceEntry, PriceMap, PriceSnapshot};
use poe_price_check::scan::price_lines;
use poe_price_check::win::imaging::Picture;
use poe_price_check::win::thai_ocr::read_lines;

/// ชื่อที่เหมือนกันทั้งสองภาษา และเป็นช่วงต้นของชื่อไทยของชิ้นอื่น.
const PLAIN: [&str; 5] =
    ["exalted orb", "chaos orb", "regal orb", "orb of transmutation", "orb of augmentation"];

fn main() -> Result<(), Box<dyn Error>> {
    let mut prices = PriceMap::default();
    let named = include_str!("../src/thai_names.tsv").lines().filter_map(|line| line.split('\t').next());
    for key in named.chain(PLAIN) {
        prices.insert_if_absent(&Arc::from(key), &PriceEntry { market: None, icon: None });
    }
    let snapshot = PriceSnapshot { prices, ..Default::default() };

    for path in std::env::args().skip(1) {
        let picture = Picture::open(&std::fs::read(&path)?)?;
        let (width, height) = picture.size()?;
        let image = picture.scaled(width, height)?;
        let started = Instant::now();
        let lines = read_lines(&image)?;
        println!("# {path} {}", started.elapsed().as_millis());
        for row in price_lines(&snapshot, lines) {
            let key = if let Match::Found { key, .. } = &row.result { key } else { "" };
            let (b, text) = (row.line.bounds, &row.line.text);
            println!("{:.0}\t{:.0}\t{:.0}\t{:.0}\t{text}\t{:?}\t{key}", b.x, b.y, b.w, b.h, row.quantity);
        }
    }
    Ok(())
}
