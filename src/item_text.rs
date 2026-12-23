//! แยกข้อความไอเทมที่ "เกม" คัดลอกให้ตอนผู้เล่นกด Ctrl+C บนไอเทม.
//!
//! แต่ละส่วนคั่นด้วย `--------`. ส่วนแรกมี `Item Class:`, `Rarity:` แล้วตามด้วยชื่อ
//! (unique/rare ที่ identify แล้วมีบรรทัดฐานต่อท้าย อย่างอื่นมีบรรทัดเดียว).

pub const SEPARATOR: &str = "--------";
/// บรรทัดที่เกมแทรกหน้าชื่อเมื่อตัวละครใส่ไม่ได้ ชื่อกับฐานจึงถูกดันไปอยู่ส่วนถัดไป.
const CANNOT_USE: &str = "You cannot use this item";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rarity {
    Unique,
    Rare,
    Magic,
    Gem,
    /// currency, normal ฯลฯ ที่ตีราคาจากชื่อได้ตรง ๆ.
    Other,
}

impl Rarity {
    fn parse(text: &str) -> Self {
        match text {
            "Unique" => Rarity::Unique,
            "Rare" => Rarity::Rare,
            "Magic" => Rarity::Magic,
            "Gem" => Rarity::Gem,
            _ => Rarity::Other,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedItem {
    pub rarity: Rarity,
    pub name: String,
    /// เท่ากับ `name` ถ้ามีบรรทัดชื่อบรรทัดเดียว.
    pub base_type: String,
    pub stack: u32,
    pub gem_level: Option<u32>,
    pub corrupted: bool,
    pub unidentified: bool,
}

/// เช็คถูก ๆ ว่าน่าจะเป็นไอเทมจากเกม.
pub fn looks_like_item(text: &str) -> bool {
    text.trim_start().starts_with("Item Class:")
}

/// `None` = ไม่ใช่ไอเทม หรือรูปแบบไม่รู้จัก.
pub fn parse_item_text(text: &str) -> Option<ParsedItem> {
    if !looks_like_item(text) {
        return None;
    }
    let sections = sections(text);
    let (header, mut body) = sections.split_first()?;
    let class = header.iter().find_map(|line| line.strip_prefix("Item Class:")).unwrap_or_default();
    let rarity_at = header.iter().position(|line| line.starts_with("Rarity:"))?;
    let rarity = header[rarity_at].strip_prefix("Rarity:").map(str::trim).filter(|r| !r.is_empty())?;
    let mut names = &header[rarity_at + 1..];
    if names.first().is_some_and(|line| line.starts_with(CANNOT_USE)) {
        let (moved, rest) = body.split_first()?;
        (names, body) = (moved, rest);
    }
    let name = names.first()?;

    let rarity = Rarity::parse(rarity);
    let is_gem = rarity == Rarity::Gem || class.to_lowercase().contains("gem");
    let mut item = ParsedItem {
        rarity,
        name: (*name).to_owned(),
        base_type: names.get(1).unwrap_or(name).to_string(),
        stack: 1,
        gem_level: None,
        corrupted: false,
        unidentified: false,
    };
    // ส่วน "Requires" มี "Level: N" ที่เป็นเลเวลตัวละคร ไม่ใช่เลเวลเจม
    let details = body.iter().filter(|section| !section[0].starts_with("Require"));
    for line in details.flatten() {
        match *line {
            // เทียบทั้งบรรทัด: มอดหรือคำบรรยายก็ลงท้ายด้วย "Corrupted" ได้
            "Corrupted" | "Twice Corrupted" => item.corrupted = true,
            "Unidentified" => item.unidentified = true,
            _ => {
                if let Some(stack) = stack_size(line) {
                    item.stack = stack;
                } else if is_gem && item.gem_level.is_none() {
                    item.gem_level = gem_level(line);
                }
            }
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

/// "Stack Size: 1,234/5,000" -> 1234.
fn stack_size(line: &str) -> Option<u32> {
    let (count, _) = line.strip_prefix("Stack Size:")?.split_once('/')?;
    if !count.chars().all(|c| c.is_ascii_digit() || c.is_whitespace() || matches!(c, ',' | '.')) {
        return None;
    }
    let digits: String = count.chars().filter(char::is_ascii_digit).collect();
    Some(digits.parse().unwrap_or(1).max(1))
}

fn gem_level(line: &str) -> Option<u32> {
    let rest = line.strip_prefix("Level:")?.trim_start();
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    rest[..end].parse().ok()
}
