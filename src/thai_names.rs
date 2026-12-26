//! ชื่อไอเทมภาษาไทย -> price key (ชื่ออังกฤษ).
//!
//! ตารางมาจากรายการของเว็บเทรด GGG ทั้งสองภาษา (วิธีสร้างใหม่อยู่ใน `.omp/skills/thai-ocr`). ของที่เกมภาษาไทย
//! ยังใช้ชื่ออังกฤษ (Chaos Orb, ยูนีค, เจม) ไม่อยู่ในนี้.

use std::sync::LazyLock;

use crate::matcher::distance;

/// อ่านเพี้ยนได้ไม่เกินสัดส่วนนี้ของชื่อ.
const MAX_ERROR: f64 = 0.25;
/// ต้องใกล้กว่าชื่อที่รองลงมาอย่างน้อยเท่านี้ ไม่งั้นคือเดา.
const MIN_LEAD: f64 = 0.04;

struct Name {
    key: &'static str,
    shape: Vec<char>,
}

/// (price key, ชื่อไทย).
fn rows() -> impl Iterator<Item = (&'static str, &'static str)> {
    include_str!("thai_names.tsv").lines().filter_map(|line| line.split_once('\t'))
}

static NAMES: LazyLock<Vec<Name>> =
    LazyLock::new(|| rows().map(|(key, name)| Name { key, shape: shape(name) }).collect());

/// ฐานของยูนีคที่เกมภาษาไทยเขียนเป็นไทย (ฐานอื่นเป็นอังกฤษหมด) เทียบจากเว็บเทรด GGG ทั้งสองภาษา.
/// ตัวพิมพ์ใหญ่เล็กต้องตรงกับที่ Trade API รู้จัก.
const UNIQUE_BASES: [(&str, &str); 13] = [
    ("แผ่นหินกองสำรวจ", "Expedition Tablet"),
    ("แผ่นหินบรีช", "Breach Tablet"),
    ("แผ่นหินผู้คุม", "Overseer Tablet"),
    ("แผ่นหินพิธีกรรม", "Ritual Tablet"),
    ("แผ่นหินอะบิส", "Abyss Tablet"),
    ("แผ่นหินอาบรังสี", "Irradiated Tablet"),
    ("แผ่นหินเดลิเรียม", "Delirium Tablet"),
    ("กำปั่นตกทอด", "Coffer Relic"),
    ("ตราตกทอด", "Seal Relic"),
    ("ธูปตกทอด", "Incense Relic"),
    ("พรมตกทอด", "Tapestry Relic"),
    ("แจกันตกทอด", "Vase Relic"),
    ("โถตกทอด", "Amphora Relic"),
];

fn is_thai_letter(c: char) -> bool {
    ('ก'..='\u{0E4E}').contains(&c)
}

pub fn is_thai(text: &str) -> bool {
    text.contains(is_thai_letter)
}

/// ตัวที่ใช้เทียบ: ไม่เอาเว้นวรรค เครื่องหมาย และวรรณยุกต์ ซึ่งเล็กจนอ่านตกบ่อย
/// (ทุกชื่อยังต่างกันครบแม้ไม่มีวรรณยุกต์).
pub fn shape(text: &str) -> Vec<char> {
    let is_tone = |c: &char| ('\u{0E47}'..='\u{0E4E}').contains(c);
    let letters = text.chars().flat_map(char::to_lowercase);
    let mut shape: Vec<char> =
        letters.filter(|c| (c.is_alphanumeric() || is_thai_letter(*c)) && !is_tone(c)).collect();
    // พ ในฟอนต์ไม่มีหัวหน้าตาเหมือน w
    for at in 0..shape.len().saturating_sub(1) {
        let after_latin = at > 0 && shape[at - 1].is_ascii_alphabetic();
        if shape[at] == 'w' && is_thai_letter(shape[at + 1]) && !after_latin {
            shape[at] = 'พ';
        }
    }
    shape
}

/// คำที่แยกของคนละชิ้นออกจากกัน: ชั้นสูง ชั้นต่ำ ไร้ที่ติ โบราณ เข้มข้น เจือจาง. ชื่อที่จับได้ต้องมีคำพวกนี้ตรงกับที่อ่าน.
static DISTINCT_WORDS: LazyLock<Vec<Vec<char>>> =
    LazyLock::new(|| ["ชั้นสูง", "ชั้นต่ำ", "ไร้ที่ติ", "โบราณ", "เข้มข้น", "เจือจาง"].map(shape).to_vec());

/// คำไหนใน [`DISTINCT_WORDS`] อยู่ในชื่อบ้าง (อ่านเพี้ยนได้ 1 ตัว).
fn distinct_words(name: &[char]) -> impl Iterator<Item = bool> {
    DISTINCT_WORDS.iter().map(|word| {
        // ระยะไปยังช่วงที่ใกล้คำที่สุดในชื่อ: เริ่มและจบตรงไหนก็ได้
        let mut row = vec![0; name.len() + 1];
        for (i, letter) in word.iter().enumerate() {
            let mut diagonal = std::mem::replace(&mut row[0], i + 1);
            for (j, other) in name.iter().enumerate() {
                let cost = diagonal + usize::from(letter != other);
                diagonal = row[j + 1];
                row[j + 1] = cost.min(diagonal + 1).min(row[j] + 1);
            }
        }
        row.into_iter().min().is_some_and(|closest| closest <= 1)
    })
}

/// price key ของชื่อไทยที่อ่านได้ กับความคล้าย 0-1. `None` = ไม่ใกล้ชื่อไหนพอ หรือเป็นได้หลายชื่อ.
pub fn find(text: &str) -> Option<(&'static str, f64)> {
    let read = shape(text);
    let mut ranked: Vec<(f64, usize, &Name)> = NAMES
        .iter()
        .filter_map(|name| {
            let longest = read.len().max(name.shape.len()) as f64;
            // ความยาวต่างกันเท่าไร ระยะไม่มีทางน้อยกว่านั้น
            let at_least = read.len().abs_diff(name.shape.len()) as f64 / longest;
            (at_least <= MAX_ERROR + MIN_LEAD).then(|| {
                let distance = distance(&read, &name.shape);
                (distance as f64 / longest, distance, name)
            })
        })
        .collect();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let &(error, wrong, name) = ranked.first()?;
    if wrong == 0 {
        return Some((name.key, 1.0));
    }

    let clear = ranked.get(1).is_none_or(|second| second.0 - error >= MIN_LEAD);
    // อ่านขาดท้าย ("เทวรูปหมา" จากหมาป่า) ใกล้ชื่อสั้นกว่าเสมอ จึงต้องไม่ใช่ช่วงต้นของชื่ออื่นที่ยาวกว่า
    let cut_short = NAMES.iter().any(|other| {
        other.key != name.key
            && other.shape.len() > read.len()
            && distance(&read, &other.shape[..read.len()]) <= wrong
    });
    // เลขผิดตัวเดียวคือของคนละชิ้น (เลเวล 1 กับ 11) จึงต้องตรงทุกหลัก
    let digits = |shape: &[char]| shape.iter().copied().filter(char::is_ascii_digit).collect::<String>();
    // ตัวละตินหน้าชื่อไทยคือซากของจำนวนที่อ่านไม่ออก
    let broken_count = read[0].is_ascii_alphanumeric() && is_thai_letter(name.shape[0]);
    // มีของเกินหน้าชื่อที่อ่านถูก: ซากของจำนวนเหมือนกัน แต่ถูกอ่านเป็นอักษรไทย
    let extra = read.len().saturating_sub(name.shape.len());
    let leftover = extra >= 2 && distance(&read[extra..], &name.shape) + extra <= wrong;
    let sure = error <= MAX_ERROR
        && clear
        && !cut_short
        && !broken_count
        && !leftover
        && digits(&read) == digits(&name.shape)
        && distinct_words(&read).eq(distinct_words(&name.shape));
    sure.then_some((name.key, 1.0 - error))
}

/// price key ของชื่อที่เกมเขียนให้ตรง ๆ (ไม่ใช่ที่อ่านจากภาพ) จึงต้องตรงทุกตัวอักษร.
pub fn exact(name: &str) -> Option<&'static str> {
    rows().find(|(_, thai)| *thai == name).map(|(key, _)| key)
}

/// ชื่ออังกฤษของฐานยูนีคที่เกมเขียนเป็นไทย.
pub fn english_base(thai: &str) -> Option<&'static str> {
    UNIQUE_BASES.iter().find(|(name, _)| *name == thai).map(|(_, english)| *english)
}

/// ของชิ้นนี้เกมภาษาไทยเรียกเป็นภาษาไทยไหม.
pub fn has_thai_name(key: &str) -> bool {
    NAMES.iter().any(|name| name.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_should_find_itself() {
        for line in include_str!("thai_names.tsv").lines() {
            let (key, name) = line.split_once('\t').unwrap();
            assert_eq!(find(name), Some((key, 1.0)), "{name}");
        }
    }

    #[test]
    fn small_misreadings_should_still_match() {
        let key = |text| find(text).map(|(key, _)| key);
        assert_eq!(key("Exalted Orb ชันสูง"), Some("greater exalted orb"));
        assert_eq!(key("อักขระแหงกำลงวังชา"), Some("rune of vitality"));
        assert_eq!(key("หินwลังวิญญาณหยาบ (เลเวล 7)"), Some("uncut spirit gem level 7"));
    }

    #[test]
    fn doubtful_readings_should_stay_blank() {
        // อ่านขาดท้าย: เป็นได้ทั้งชั้นสูง ชั้นต่ำ และไร้ที่ติ
        assert_eq!(find("Exalted Orb ช"), None);
        assert_eq!(find("Jeweller's Orb ชั้น"), None);
        assert_eq!(find("Jeweller's Orb ช"), None);
        assert_eq!(find("เทวรูปหมา"), None);
        assert_eq!(find("เทวรูปหมู"), None);
        // คำว่าสูง/ต่ำกลางชื่อหาย
        assert_eq!(find("อักขระชั้นแห่งความคล่องแคล่ว"), None);
        assert_eq!(find("หินสกิลหยาบ (เลเวล)"), None);
        assert_eq!(find("คลังเก็บของ"), None);
        // จำนวนที่อ่านไม่ออกติดมากับชื่อ
        assert_eq!(find("lO โลหะว่องไว"), None);
        assert_eq!(find("ระกุญแจคลังวัตถุโบราณทังมาชู"), None);
        assert_eq!(find(""), None);
    }
}
