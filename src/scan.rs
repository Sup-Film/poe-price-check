//! บรรทัดที่ OCR อ่านได้ -> จำนวน + ราคา (ไม่แตะหน้าจอ).

use crate::geometry::Rect;
use crate::matcher::{Match, resolve};
use crate::models::{Currency, PriceSnapshot};

#[derive(Clone, Debug, PartialEq)]
pub struct OcrLine {
    pub text: String,
    /// กรอบครอบทุกคำในบรรทัด เป็นพิกเซลของภาพที่จับ.
    pub bounds: Rect,
}

/// จำนวนที่เขียนนำหน้าชื่อ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quantity {
    /// ไม่ได้เขียนจำนวน = หนึ่งชิ้น.
    Unstated,
    Count(u32),
    /// มีจำนวน แต่อ่านเลขไม่ออก.
    Unreadable,
}

impl Quantity {
    /// ตัวคูณราคา; อ่านไม่ออก = คิดราคาต่อชิ้น.
    fn factor(self) -> f64 {
        match self {
            Quantity::Count(n) => f64::from(n),
            Quantity::Unstated | Quantity::Unreadable => 1.0,
        }
    }

    /// ข้อความนำหน้าราคา.
    pub fn prefix(self) -> String {
        match self {
            Quantity::Count(n) if n > 1 => format!("{n}x "),
            Quantity::Unreadable => "?x ".to_owned(),
            Quantity::Count(_) | Quantity::Unstated => String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScanRow {
    pub line: OcrLine,
    pub quantity: Quantity,
    pub result: Match,
}

impl ScanRow {
    /// มูลค่ารวม. `None` = จับคู่ไม่ได้ หรือไม่มีราคาในหน่วยนี้.
    pub fn total(&self, unit: Currency) -> Option<f64> {
        Some(self.result.entry()?.value(unit)? * self.quantity.factor())
    }
}

pub fn price_lines(snapshot: &PriceSnapshot, lines: Vec<OcrLine>) -> Vec<ScanRow> {
    lines
        .into_iter()
        .map(|line| {
            let (quantity, name) = split_quantity(&line.text);
            ScanRow { quantity, result: resolve(snapshot, name), line }
        })
        .collect()
}

/// แยกจำนวนนำหน้าออกจากชื่อ ทน OCR อ่านเลขเพี้ยน: "lx Prismatic Alloy" -> (1, "Prismatic Alloy").
pub fn split_quantity(text: &str) -> (Quantity, &str) {
    let text = text.trim();
    if let Some((count, name)) = readable_quantity(text) {
        return (Quantity::Count(count), name);
    }
    match unreadable_quantity(text) {
        Some(name) => (Quantity::Unreadable, name),
        None => (Quantity::Unstated, text),
    }
}

/// เลขที่ตัวอักษรนี้น่าจะเป็น: ฟอนต์ของเกมทำให้ OCR อ่าน 1 เป็น l/I, 0 เป็น O, 5 เป็น S, 8 เป็น B.
fn digit_like(c: char) -> Option<u32> {
    match c {
        '0'..='9' => c.to_digit(10),
        'l' | 'L' | 'i' | 'I' | '|' => Some(1),
        'o' | 'O' => Some(0),
        's' | 'S' => Some(5),
        'b' | 'B' => Some(8),
        _ => None,
    }
}

/// ไม่เกินสามหลัก เว้นวรรคกลางได้ ("1 Ox") และไม่เว้นหลัง x ก็ได้ ("5xChaos").
fn readable_quantity(text: &str) -> Option<(u32, &str)> {
    let mut rest = text;
    let (mut count, mut digits, mut has_real_digit, mut previous) = (0, 0, false, ' ');
    while digits < 3 {
        let candidate = if digits == 0 { rest } else { strip_one_space(rest) };
        let Some((c, value)) = candidate.chars().next().and_then(|c| Some((c, digit_like(c)?))) else {
            break;
        };
        if previous == '0' && c.eq_ignore_ascii_case(&'o') {
            // "40Ox": O อาจเป็นเงาของ 0 ตัวก่อน แยก 40 กับ 400 ไม่ออก
            return None;
        }
        previous = c;
        count = count * 10 + value;
        digits += 1;
        has_real_digit |= c.is_ascii_digit();
        rest = &candidate[c.len_utf8()..];
    }
    if digits == 0 {
        return None;
    }
    let after = strip_times(rest.trim_start())?;
    let name = spaced_name(after).or_else(|| {
        // ไม่เว้นวรรคหลัง x ต้องมีตัวเลขจริง ไม่งั้นจะกินต้นชื่ออย่าง "Ixchel"
        (has_real_digit && after.starts_with(char::is_alphabetic)).then_some(after)
    })?;
    // "Ox": เลขตัวหน้าหาย เหลือแต่ศูนย์
    (count > 0).then_some((count, name))
}

/// หน้าตาเป็นจำนวนแต่ถอดเลขไม่ได้ ("nx", "Zx", "1nx"): คืนชื่อที่เหลือ โดยไม่เดาจำนวน.
fn unreadable_quantity(text: &str) -> Option<&str> {
    let chars: Vec<char> = text.chars().take(4).collect();
    let solid = chars.iter().take_while(|c| !c.is_whitespace()).count();
    let digit_near_start = chars.iter().take(solid.min(3)).any(char::is_ascii_digit);
    let digit_then_space = solid == 1 && chars[0].is_ascii_digit();
    let after_space = chars.iter().skip(2).take_while(|c| !c.is_whitespace()).count();

    let short = (solid >= 1).then_some(1);
    let mixed = [3, 2].into_iter().filter(|&len| digit_near_start && solid >= len);
    let split = [2, 1].into_iter().filter(|&len| digit_then_space && after_space >= len).map(|len| len + 2);
    short.into_iter().chain(mixed).chain(split).find_map(|len| {
        let end = text.char_indices().nth(len).map_or(text.len(), |(at, _)| at);
        spaced_name(strip_times(strip_one_space(&text[end..]))?)
    })
}

fn strip_one_space(text: &str) -> &str {
    text.strip_prefix(char::is_whitespace).unwrap_or(text)
}

fn strip_times(text: &str) -> Option<&str> {
    text.strip_prefix(['x', 'X', '×'])
}

/// ชื่อที่เว้นวรรคจากเครื่องหมายคูณ และไม่ได้ขึ้นต้นด้วยตัวเลข.
fn spaced_name(text: &str) -> Option<&str> {
    let name = text.trim_start();
    let spaced = name.len() < text.len();
    (spaced && name.starts_with(|c: char| !c.is_numeric())).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubled_zero_should_not_multiply_the_price_by_ten() {
        assert_eq!(split_quantity("40Ox โลหะว่องไว"), (Quantity::Unreadable, "โลหะว่องไว"));
        assert_eq!(split_quantity("3Ox Chaos Orb"), (Quantity::Count(30), "Chaos Orb"));
        assert_eq!(split_quantity("Ox Chaos Orb"), (Quantity::Unreadable, "Chaos Orb"));
        assert_eq!(split_quantity("40x Chaos Orb"), (Quantity::Count(40), "Chaos Orb"));
    }
}
