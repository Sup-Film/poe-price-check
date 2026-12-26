//! แยกข้อความไอเทมที่ "เกม" คัดลอกให้ตอนผู้เล่นกด Ctrl+C บนไอเทม.
//!
//! แต่ละส่วนคั่นด้วย `--------`. ส่วนแรกมี `Item Class:`, `Rarity:` แล้วตามด้วยชื่อ
//! (unique/rare ที่ identify แล้วมีบรรทัดฐานต่อท้าย อย่างอื่นมีบรรทัดเดียว).
//! เกมภาษาไทยเรียงเหมือนกัน ต่างแค่คำ ([`Wording`]).

use crate::thai_names::english_base;

pub const SEPARATOR: &str = "--------";

/// คำที่เกมแต่ละภาษาใช้ในข้อความไอเทม.
struct Wording {
    class: &'static str,
    rarity: &'static str,
    unique: &'static str,
    rare: &'static str,
    magic: &'static str,
    gem: &'static str,
    /// ชนิดไอเทมนี้เป็นเจมไหม (รวมเจมที่ยังไม่ตัด ซึ่งความหายากเป็นเงินตรา).
    is_gem_class: fn(&str) -> bool,
    /// บรรทัดที่เกมแทรกหน้าชื่อเมื่อตัวละครใส่ไม่ได้ ชื่อกับฐานจึงถูกดันไปอยู่ส่วนถัดไป.
    cannot_use: &'static str,
    /// ต้นส่วนที่บอกเงื่อนไขของตัวละคร.
    requires: [&'static str; 2],
    corrupted: [&'static str; 2],
    unidentified: &'static str,
    stack: &'static str,
    level: &'static str,
}

/// คำไทยมาจากไฟล์ข้อมูลของเกม (ผ่าน Sidekick) ยกเว้น `stack` ที่มาจากเว็บเทรดของ GGG.
static WORDINGS: [Wording; 2] = [
    Wording {
        class: "Item Class:",
        rarity: "Rarity:",
        unique: "Unique",
        rare: "Rare",
        magic: "Magic",
        gem: "Gem",
        is_gem_class: |class| class.to_lowercase().contains("gem"),
        cannot_use: "You cannot use this item",
        requires: ["Requires", "Requirements"],
        corrupted: ["Corrupted", "Twice Corrupted"],
        unidentified: "Unidentified",
        stack: "Stack Size:",
        level: "Level:",
    },
    Wording {
        class: "ชนิดไอเทม:",
        rarity: "ความหายาก:",
        unique: "ยูนิค",
        rare: "แรร์",
        magic: "เมจิก",
        gem: "หิน",
        // ขึ้นต้นเท่านั้น: "แผ่นหิน" คือ tablet
        is_gem_class: |class| class.starts_with("หิน"),
        cannot_use: "คุณไม่สามารถใช้ไอเทมชิ้นนี้ได้",
        requires: ["ต้องการ", "เงื่อนไข"],
        corrupted: ["มีมลทิน", "มีมลทินคู่"],
        unidentified: "ยังไม่ได้ตรวจสอบ",
        stack: "ขนาดกอง:",
        level: "เลเวล:",
    },
];

impl Wording {
    fn of(text: &str) -> Option<&'static Self> {
        let text = text.trim_start();
        WORDINGS.iter().find(|words| text.starts_with(words.class))
    }

    fn rarity(&self, text: &str) -> Rarity {
        let known = [
            (self.unique, Rarity::Unique),
            (self.rare, Rarity::Rare),
            (self.magic, Rarity::Magic),
            (self.gem, Rarity::Gem),
        ];
        known.into_iter().find(|(name, _)| *name == text).map_or(Rarity::Other, |(_, rarity)| rarity)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rarity {
    Unique,
    Rare,
    Magic,
    Gem,
    /// currency, normal ฯลฯ ที่ตีราคาจากชื่อได้ตรง ๆ.
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedItem {
    pub rarity: Rarity,
    /// ชื่อตามที่เกมเขียน: เกมภาษาไทยใช้ชื่ออังกฤษกับยูนีค และชื่อไทยกับของอื่นหลายอย่าง.
    pub name: String,
    /// เท่ากับ `name` ถ้ามีบรรทัดชื่อบรรทัดเดียว. ฐานของยูนีคเป็นอังกฤษเสมอ.
    pub base_type: String,
    pub stack: u32,
    pub gem_level: Option<u32>,
    pub corrupted: bool,
    pub unidentified: bool,
}

/// เช็คถูก ๆ ว่าน่าจะเป็นไอเทมจากเกม.
pub fn looks_like_item(text: &str) -> bool {
    Wording::of(text).is_some()
}

/// `None` = ไม่ใช่ไอเทม หรือรูปแบบไม่รู้จัก.
pub fn parse_item_text(text: &str) -> Option<ParsedItem> {
    let words = Wording::of(text)?;
    let sections = sections(text);
    let (header, mut body) = sections.split_first()?;
    let class = header.iter().find_map(|line| line.strip_prefix(words.class)).unwrap_or_default();
    let rarity_at = header.iter().position(|line| line.starts_with(words.rarity))?;
    let rarity = header[rarity_at].strip_prefix(words.rarity).map(str::trim).filter(|r| !r.is_empty())?;
    let mut names = &header[rarity_at + 1..];
    if names.first().is_some_and(|line| line.starts_with(words.cannot_use)) {
        let (moved, rest) = body.split_first()?;
        (names, body) = (moved, rest);
    }
    let name = names.first()?;

    let base = names.get(1).unwrap_or(name);

    let rarity = words.rarity(rarity);
    let is_gem = rarity == Rarity::Gem || (words.is_gem_class)(class.trim());
    let mut item = ParsedItem {
        rarity,
        name: (*name).to_owned(),
        base_type: english_base(base).unwrap_or(base).to_owned(),
        stack: 1,
        gem_level: None,
        corrupted: false,
        unidentified: false,
    };
    // ส่วน "Requires" มี "Level: N" ที่เป็นเลเวลตัวละคร ไม่ใช่เลเวลเจม
    let details =
        body.iter().filter(|section| !words.requires.iter().any(|start| section[0].starts_with(start)));
    for line in details.flatten() {
        // เทียบทั้งบรรทัด: มอดหรือคำบรรยายก็ลงท้ายด้วย "Corrupted" ได้
        if words.corrupted.contains(line) {
            item.corrupted = true;
        } else if *line == words.unidentified {
            item.unidentified = true;
        } else if let Some(count) = line.strip_prefix(words.stack) {
            item.stack = stack_size(count).unwrap_or(item.stack);
        } else if is_gem && item.gem_level.is_none() {
            item.gem_level = line.strip_prefix(words.level).and_then(gem_level);
        }
    }
    Some(item)
}

fn sections(text: &str) -> Vec<Vec<&str>> {
    text.split(['\r', '\n'])
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .split(|line| *line == SEPARATOR)
        .filter(|section| !section.is_empty())
        .map(<[&str]>::to_vec)
        .collect()
}

/// " 1,234/5,000" -> 1234.
fn stack_size(text: &str) -> Option<u32> {
    let (count, _) = text.split_once('/')?;
    if !count.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || matches!(c, ',' | '.')) {
        return None;
    }
    let digits: String = count.chars().filter(char::is_ascii_digit).collect();
    Some(digits.parse().unwrap_or(1).max(1))
}

/// " 19 (Max)" -> 19.
fn gem_level(text: &str) -> Option<u32> {
    let rest = text.trim_start();
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    rest[..end].parse().ok()
}
