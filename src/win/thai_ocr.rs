//! อ่านหนังสือไทยปนอังกฤษจากภาพ ด้วยโมเดล OpenThai OCR ที่ฝังมากับโปรแกรม (`models/thai-ocr`).
//!
//! ทำในเครื่องทั้งหมด ไม่ต่อเน็ต. ตัว OCR ของ Windows ([`crate::win::ocr`]) อ่านไทยไม่ได้.

use std::sync::{Mutex, PoisonError};

use windows::core::Result;

use crate::image::Image;
use crate::scan::{OcrLine, Quantity, split_quantity};
use crate::text_reader::{Reading, Strip, decode, page, stretched, strip_batch, strips};
use crate::thai_names::is_thai;
use crate::win::neural::Network;

const FINDER: &[u8] = include_bytes!("../../models/thai-ocr/find.onnx");
const READER: &[u8] = include_bytes!("../../models/thai-ocr/read.onnx");
const LETTERS: &str = include_str!("../../models/thai-ocr/letters.txt");
/// บรรทัดที่มั่นใจน้อยกว่านี้มักเป็นลวดลายบนจอ ไม่ใช่ตัวหนังสือ.
const MIN_CONFIDENCE: f32 = 0.8;
const MIN_LETTERS: usize = 2;
/// อ่านพร้อมกันครั้งละกี่บรรทัด.
const BATCH: usize = 16;
/// ตัวหาบรรทัดกับตัวอ่านที่สร้างรอไว้และยังไม่เคยรัน จึงกินหน่วยความจำนิดเดียว.
static SPARE: Mutex<Option<(Network, Network)>> = Mutex::new(None);

pub fn read_lines(image: &Image) -> std::result::Result<Vec<OcrLine>, String> {
    recognize(image).map_err(|error| format!("อ่านภาษาไทยไม่ได้: {error}"))
}

/// สร้างโมเดลรอไว้เบื้องหลัง การอ่านครั้งหน้าจะได้ไม่ต้องรอ. สร้างไม่สำเร็จ การอ่านครั้งหน้าลองเองแล้วแจ้งผู้ใช้.
///
/// ไม่เก็บโมเดลที่รันแล้วไว้ใช้ซ้ำ: ตัวรันไม่คืนหน่วยความจำของการรัน (หลายร้อย MB) จนกว่าจะทิ้งโมเดล.
pub fn prepare() {
    std::thread::spawn(|| {
        // ถือล็อกระหว่างสร้าง: ถ้าผู้ใช้กดอ่านตอนนี้ จะรอชุดนี้แทนที่จะสร้างซ้ำ
        let mut spare = SPARE.lock().unwrap_or_else(PoisonError::into_inner);
        if spare.is_none() {
            *spare = open().ok();
        }
    });
}

fn open() -> Result<(Network, Network)> {
    Ok((Network::open(FINDER)?, Network::open(READER)?))
}

fn recognize(image: &Image) -> Result<Vec<OcrLine>> {
    let spare = SPARE.lock().unwrap_or_else(PoisonError::into_inner).take();
    let (finder, reader) = match spare {
        Some(networks) => networks,
        None => open()?,
    };
    let page = page(image);
    let chances = finder.run(&page.input)?;
    // คืนหน่วยความจำของตัวหาบรรทัดก่อนเริ่มอ่าน ไม่ให้ยอดสูงสุดรวมของสองตัว
    drop(finder);
    let boxes = page.line_boxes(image, &chances.values);
    let reader = Reader { network: reader, letters: letters() };

    let found = reader.read(boxes.into_iter().flat_map(|line| strips(image, line)).collect())?;
    let mut kept: Vec<(Strip, String)> = Vec::new();
    let mut doubted = Vec::new();
    for (strip, reading) in found {
        let long = reading.text.chars().filter(|c| !c.is_whitespace()).count() >= MIN_LETTERS;
        if !long || reading.confidence < MIN_CONFIDENCE || !reading.covers(&strip) {
            continue;
        }
        if needs_second_look(&reading.text) {
            doubted.push(stretched(image, strip.bounds));
        }
        kept.push((strip, reading.text));
    }

    let second = reader.read(doubted)?;
    let lines = kept.into_iter().filter_map(|(strip, text)| {
        let bounds = strip.bounds;
        if !needs_second_look(&text) {
            return Some(OcrLine { text, bounds });
        }
        let (_, again) = second.iter().find(|(again, _)| again.bounds == bounds)?;
        settle(&text, &again.text).map(|text| OcrLine { text, bounds })
    });
    Ok(lines.collect())
}

fn letters() -> Vec<char> {
    LETTERS.lines().filter_map(|line| line.chars().next()).collect()
}

/// ข้อความที่อ่านผิดนิดเดียวแล้วราคาเปลี่ยน: มีจำนวนหรือตัวเลข หรือไม่มีอักษรไทยเลย (คำไทยต่อท้ายอาจหาย).
fn needs_second_look(text: &str) -> bool {
    text.contains(|c: char| c.is_ascii_digit())
        || !is_thai(text)
        || split_quantity(text).0 != Quantity::Unstated
}

/// ข้อความที่เชื่อได้จากการอ่านสองครั้ง. ชื่อไม่ตรงกัน = `None`, จำนวนไม่ตรงกัน = เหลือแค่ชื่อกับ "?x".
fn settle(first: &str, second: &str) -> Option<String> {
    let first = first.trim();
    let ((count, name), (other_count, other_name)) = (split_quantity(first), split_quantity(second));
    if is_thai(name) != is_thai(other_name) || digits(name) != digits(other_name) {
        return None;
    }
    let written = &first[..first.len() - name.len()];
    let certain = count == other_count && !has_guessed_digit(written);
    Some(if certain { first.to_owned() } else { format!("?x {name}") })
}

/// เลขในชื่อ. O ที่ตามหลังเลขคือ 0.
fn digits(name: &str) -> String {
    let mut found = String::new();
    let mut after_digit = false;
    for c in name.chars() {
        after_digit = c.is_ascii_digit() || (after_digit && c.eq_ignore_ascii_case(&'o'));
        if after_digit {
            found.push(if c.is_ascii_digit() { c } else { '0' });
        }
    }
    found
}

/// จำนวนที่เขียนเป็นตัวอักษร: "Sx" เป็นได้ทั้ง 3 และ 5. ยกเว้น O หลังเลขอื่น ("3Ox") ซึ่งคือ 0 แน่.
fn has_guessed_digit(written: &str) -> bool {
    let count = written.trim_end().trim_end_matches(['x', 'X', '×']);
    let start = count.trim_start_matches(|c: char| c.is_ascii_digit());
    start.chars().any(char::is_alphabetic) && !(start.len() < count.len() && matches!(start, "O" | "o"))
}

struct Reader {
    network: Network,
    letters: Vec<char>,
}

impl Reader {
    fn read(&self, mut strips: Vec<Strip>) -> Result<Vec<(Strip, Reading)>> {
        // ความยาวใกล้กันอยู่ก้อนเดียวกัน จะได้ไม่ต้องเติมที่ว่างมาก
        strips.sort_by_key(Strip::width);
        let mut readings = Vec::with_capacity(strips.len());
        for batch in strips.chunks(BATCH) {
            readings.extend(decode(&self.network.run(&strip_batch(batch))?, &self.letters));
        }
        Ok(strips.into_iter().zip(readings).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_readings_should_settle_on_what_they_share() {
        let settled = |first, second| settle(first, second).unwrap_or_default();
        assert_eq!(settled("28x โลหะว่องไว", "2Bx โลหะว่องไว"), "28x โลหะว่องไว");
        assert_eq!(settled("3Ox โลหะว่องไว", "30x โลหะว่องไว"), "3Ox โลหะว่องไว");
        assert_eq!(settled("หินสกิลหยาบ (เลเวล 10)", "หินสกิลหยาบ (เลเวล 1O)"), "หินสกิลหยาบ (เลเวล 10)");
        // จำนวนไม่แน่ ยังบอกราคาต่อชิ้นได้
        assert_eq!(settled("1x โลหะว่องไว", "11x โลหะว่องไว"), "?x โลหะว่องไว");
        assert_eq!(settled("Sx โลหะว่องไว", "Sx โลหะว่องไว"), "?x โลหะว่องไว");
        assert_eq!(settled("5x อักขระกำยำ ", "5x อักขระกำยำ"), "5x อักขระกำยำ");
        // ชื่อไม่แน่ ไม่ตอบ
        assert_eq!(settled("หินสกิลหยาบ (เลเวล 1)", "หินสกิลหยาบ (เลเวล 11)"), "");
        assert_eq!(settled("Exalted Orb", "Exalted Orb ชั้นสูง"), "");
    }
}
