//! ข่าวลือใน Expedition Logbook: ชื่อข่าวลือ -> แมพ / มอดเด่น / เทียร์ความคุ้ม.
//!
//! ข้อมูลเก็บในโปรแกรม ไม่ต่อเน็ต. เครดิต: ตารางจัดเทียร์โดยคอมมูนิตี้ผู้เล่นไทย (Google Sheet),
//! ข่าวลือไหนไปแมพไหนและชื่อไทยมาจากข้อมูลเกมบน poe2db.tw (`/us` กับ `/th/Island_Rumours`).

use std::sync::LazyLock;

use crate::matcher::{distance, levenshtein};
use crate::normalizer::normalize;
use crate::scan::OcrLine;
use crate::thai_names::{is_thai, shape};

#[derive(Debug, PartialEq, Eq)]
pub struct Rumour {
    pub name: &'static str,
    pub map: &'static str,
    /// ชื่อในเกมภาษาไทย.
    pub thai_name: &'static str,
    pub thai_map: &'static str,
    pub mods: &'static str,
    /// S+ ถึง F, "?" = ยังไม่มีใครจัด.
    pub rating: &'static str,
    /// ชื่อที่เกมโชว์ (หรือที่ OCR อ่านผิดแบบคงที่) เมื่อไม่ตรงกับ `name`.
    alias: Option<&'static str>,
}

const fn rumour(
    [name, map]: [&'static str; 2],
    [thai_name, thai_map]: [&'static str; 2],
    mods: &'static str,
    rating: &'static str,
) -> Rumour {
    Rumour { name, map, thai_name, thai_map, mods, rating, alias: None }
}

impl Rumour {
    const fn also(mut self, alias: &'static str) -> Self {
        self.alias = Some(alias);
        self
    }

    fn keys(&self) -> impl Iterator<Item = String> {
        std::iter::once(self.name).chain(self.alias).map(rumour_key)
    }
}

static RUMOURS: [Rumour; 20] = [
    rumour(["Almost Paradise", "Untainted Paradise"], ["เสมือนสวรรค์", "เกาะสวรรค์ไร้มลทิน"], "Exp", "C"),
    rumour(["A Good Fellow", "Moment of Zen"], ["เป็นคนดีนัก", "ช่วงเวลาสงบเงียบ"], "Seer", "C"),
    rumour(["All That Glitters", "Castaway"], ["สิ่งที่ส่องประกายล้วน", "ซากเรืออับปาง"], "Gold", "A"),
    rumour(["Bleak and Awful", "Bleached Shoals"], ["เปล่าเปลี่ยวและเลวร้าย", "ดอนทรายซีดใต้น้ำ"], "Strongbox", "F"),
    rumour(["Cold as Ice", "Frigid Bluffs"], ["หนาวเยี่ยงน้ำแข็ง", "ผาชันเยือกเย็น"], "Old Expedition", "A+"),
    // ไม่มีในตารางของคอมมูนิตี้ จึงไม่มีเทียร์
    rumour(["Crazed Chieftain", "The Jade Isles"], ["หัวหน้าเผ่าสิ้นสติ", "หมู่เกาะหยก"], "Manoki (Boss)", "?"),
    rumour(
        ["Endless Cliffs", "Craggy Peninsula"],
        ["หน้าผามากมาย", "แหลมชะง่อน"],
        "Rarity / Rogue Exiles",
        "A",
    ),
    rumour(["End of the Circle", "Sprawling Jungle"], ["จบวัฏจักร", "ป่าดงดิบกว้างไกล"], "Medved (Boss)", "B"),
    rumour(["Fallen Stars", "Moor of Fallen Skies"], ["ดวงดาราร่วงหล่น", "ทุ่งโล่งนภาร่วง"], "Runestones", "S+"),
    // ฟอนต์ลายมือทำให้ OCR อ่านบรรทัดนี้ผิดเป็นคำเดิมทุกครั้ง
    rumour(
        ["It's Dry at Least", "Sloughed Gully"],
        ["อย่างน้อยมันก็แห้ง", "ร่องธารโคลน"],
        "Monster Effectiveness",
        "D",
    )
    .also("It's at Lust"),
    rumour(["It's Warm", "Grazed Prairie"], ["อบอุ่นแต่สุ่มเสี่ยง", "ทุ่งหญ้าเตียนโล่ง"], "Exp / Beyond / Hoards", "B")
        .also("Warm but Risky"),
    rumour(["Last to Fall", "Mournful Cliffside"], ["ผู้สุดท้ายที่วินาศ", "เชิงผาอาลัย"], "Vorana (Boss)", "B")
        .also("The Last to Fall"),
    rumour(["Nothing to Drink", "Stagnant Basin"], ["ไม่มีอะไรให้ดื่ม", "ลุ่มน้ำขัง"], "Oil", "A"),
    rumour(["Origin of the Fall", "Obscure Island"], ["ต้นกำเนิดความวินาศ", "เกาะลับแล"], "Olroth (Boss)", "A"),
    rumour(["Reflective Waters", "The Fractured Lake"], ["สายน้ำที่สะท้อน", "ทะเลสาบแตกร้าว"], "Ring Bases", "A"),
    rumour(["Something Fishy", "Barren Atoll"], ["มีอะไรทะแม่งๆ", "เกาะวงแหวนแห้งแล้ง"], "Gold", "B+")
        .also("Somethin' Fishy"),
    rumour(["Sulphite!", "Scorched Cay"], ["ซัลไฟต์!", "เกาะปริ่มน้ำร้อนระอุ"], "Increased Rarity", "A"),
    rumour(["Stardrinker", "Secluded Temple"], ["ผู้ดื่มดารา", "วิหารสันโดษ"], "Uhtred (Boss)", "B"),
    // OCR อ่านผิดเป็นคำนี้ทุกครั้งเช่นกัน
    rumour(["Unknown Ruins", "Exhumed Ruins"], ["ซากปรักหักพังปริศนา", "ซากที่ถูกขุดค้น"], "Precursor Leylines", "B")
        .also("Uwkwoww Miws"),
    rumour(["Wild, Roaming Free", "Lush Isle"], ["พงไพรเป็นอิสระ", "เกาะเขียวขจี"], "Azmeri Spirits", "D"),
];

static INDEX: LazyLock<Vec<(String, &'static Rumour)>> =
    LazyLock::new(|| RUMOURS.iter().flat_map(|r| r.keys().map(move |key| (key, r))).collect());

/// คำเด่นของแต่ละข่าวลือ.
static TOKENS: LazyLock<Vec<(Vec<String>, &'static Rumour)>> = LazyLock::new(|| {
    RUMOURS.iter().map(|r| (r.keys().flat_map(|key| salient_words(&key)).collect(), r)).collect()
});

const FUZZY_THRESHOLD: f64 = 0.80;
/// ชื่อไทยทั้ง 20 ชื่อต่างกันเกินครึ่ง อ่านเพี้ยนเท่านี้จึงยังไม่สับกัน.
const MAX_THAI_ERROR: f64 = 0.25;
/// วลีสั้นกว่านี้ไม่จับแบบ "เป็นส่วนหนึ่งของกัน" กันเศษคำไปตรงมั่ว.
const MIN_PHRASE_LEN: usize = 6;
const STOPWORDS: [&str; 10] = ["its", "it", "the", "and", "but", "for", "you", "all", "that", "this"];
const MIN_WORD_LEN: usize = 4;
/// หลวมได้ เพราะเทียบเฉพาะบรรทัดที่รู้แน่ว่าเป็นช่วงข่าวลือ ("Worm" กับ "warm" = 0.75).
const WORD_THRESHOLD: f64 = 0.72;
/// จำนวนบรรทัดสูงสุดใต้หัวข้อ เผื่ออ่าน "Requires" ไม่เจอ.
const MAX_REGION_LINES: usize = 8;

/// ข่าวลือในบรรทัด OCR (เรียงบนลงล่าง) คู่กับลำดับบรรทัด ไม่ซ้ำชื่อ.
///
/// จับเฉพาะบรรทัดใต้หัวข้อ "Island Rumours" / "ข่าวลือจากเกาะ" ที่อยู่แนวเดียวกับหัวข้อ จนถึง "Requires"/"Consumes"
/// จอที่ไม่มีหัวข้อนี้จึงไม่มีทางได้ผลผิด ๆ.
pub fn find_rumours(lines: &[&OcrLine]) -> Vec<(usize, &'static Rumour)> {
    let Some(header) = lines.iter().position(|line| is_header(&line.text)) else {
        return Vec::new();
    };
    let region = lines
        .iter()
        .enumerate()
        .skip(header + 1)
        .filter(|(_, line)| line.bounds.overlaps_horizontally(&lines[header].bounds))
        .take_while(|(_, line)| {
            let text = normalize(&line.text);
            !text.contains("requires") && !text.contains("consumes")
        })
        .take(MAX_REGION_LINES);

    let mut found: Vec<(usize, &'static Rumour)> = Vec::new();
    for (i, line) in region {
        if let Some(rumour) = lookup(&line.text)
            && !found.iter().any(|(_, known)| known.name == rumour.name)
        {
            found.push((i, rumour));
        }
    }
    found
}

/// หัวข้อของหน้าต่างข่าวลือ.
pub fn is_header(text: &str) -> bool {
    normalize(text).contains("rumours") || thai_error(text, "ข่าวลือจากเกาะ") <= MAX_THAI_ERROR
}

/// จับชื่อข่าวลือจากข้อความหนึ่งบรรทัด: ตรงเป๊ะ, วลีย่อย, คล้ายทั้งบรรทัด แล้วจึงทีละคำเด่น.
pub fn lookup(raw_text: &str) -> Option<&'static Rumour> {
    if is_thai(raw_text) {
        return by_thai_name(raw_text);
    }
    let key = rumour_key(raw_text);
    if key.is_empty() {
        return None;
    }
    let exact = INDEX.iter().find(|(known, _)| *known == key).map(|(_, rumour)| *rumour);
    exact.or_else(|| by_phrase(&key)).or_else(|| by_similarity(&key)).or_else(|| by_words(&key))
}

fn by_thai_name(text: &str) -> Option<&'static Rumour> {
    let ranked = RUMOURS.iter().map(|rumour| (thai_error(text, rumour.thai_name), rumour));
    let (error, rumour) = ranked.min_by(|a, b| a.0.total_cmp(&b.0))?;
    (error <= MAX_THAI_ERROR).then_some(rumour)
}

/// 0 = เหมือนกันเป๊ะ.
fn thai_error(text: &str, name: &str) -> f64 {
    let (text, name) = (shape(text), shape(name));
    distance(&text, &name) as f64 / text.len().max(name.len()) as f64
}

/// ข้อความมีคำเกินหรืออ่านขาด: เลือกวลีที่ยาวสุด = เจาะจงสุด.
fn by_phrase(key: &str) -> Option<&'static Rumour> {
    let mut best: Option<(usize, &'static Rumour)> = None;
    for (known, rumour) in INDEX.iter().filter(|(known, _)| known.len() >= MIN_PHRASE_LEN) {
        let related =
            key.contains(known.as_str()) || (key.chars().count() >= MIN_PHRASE_LEN && known.contains(key));
        if related && best.is_none_or(|(len, _)| known.len() > len) {
            best = Some((known.len(), rumour));
        }
    }
    best.map(|(_, rumour)| rumour)
}

fn by_similarity(key: &str) -> Option<&'static Rumour> {
    INDEX
        .iter()
        .map(|(known, rumour)| (similarity(key, known), *rumour))
        .filter(|(score, _)| *score >= FUZZY_THRESHOLD)
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, rumour)| rumour)
}

/// ด่านสุดท้าย: อ่านมั่วทั้งบรรทัด แต่ยังมีบางคำพอถูก ("$ometWiw fishv" -> Something Fishy).
fn by_words(key: &str) -> Option<&'static Rumour> {
    let words = salient_words(key);
    let mut best: Option<(f64, &'static Rumour)> = None;
    for (tokens, rumour) in TOKENS.iter() {
        let closest = |word: &String| tokens.iter().map(|token| similarity(word, token)).fold(0.0, f64::max);
        let score: f64 = words.iter().map(closest).filter(|score| *score >= WORD_THRESHOLD).sum();
        if score > best.map_or(0.0, |(top, _)| top) {
            best = Some((score, rumour));
        }
    }
    best.map(|(_, rumour)| rumour)
}

/// 1 = เหมือนกันเป๊ะ.
fn similarity(a: &str, b: &str) -> f64 {
    let longest = a.chars().count().max(b.chars().count());
    if a.is_empty() || b.is_empty() { 0.0 } else { 1.0 - levenshtein(a, b) as f64 / longest as f64 }
}

fn salient_words(key: &str) -> Vec<String> {
    key.split_whitespace()
        .filter(|word| word.chars().count() >= MIN_WORD_LEN && !STOPWORDS.contains(word))
        .map(str::to_owned)
        .collect()
}

/// normalize + ตัดวงเล็บ เช่น "Sulphite!(Grand Expedition)".
fn rumour_key(text: &str) -> String {
    let mut rest = text;
    let mut kept = String::new();
    while let Some(open) = rest.find('(')
        && let Some(close) = rest[open..].find(')')
    {
        kept.push_str(&rest[..open]);
        kept.push(' ');
        rest = &rest[open + close + 1..];
    }
    normalize(&(kept + rest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;

    #[test]
    fn thai_panel_should_give_its_rumours_only() {
        let texts = [
            "ใช้สมุดปูมเดินทางเพื่อร่างแผนที่สำหรับพื้นที่ส่วนิ",
            "ข่าวลือจากเกาะ",
            "เปล่าเปลี่ยวและเลวร้าย...",
            "อย่างนอยมันกแห้ง..",
            "อบอุ่นแต่สุ่มเสี่ยง..",
            "สมุดปูมเดินทางของวอราน่า",
        ];
        let lines: Vec<OcrLine> = texts
            .iter()
            .zip(0_u32..)
            .map(|(text, row)| OcrLine {
                text: (*text).to_owned(),
                bounds: Rect { x: 100.0, y: f64::from(row) * 40.0, w: 200.0, h: 20.0 },
            })
            .collect();
        let lines: Vec<&OcrLine> = lines.iter().collect();
        let found: Vec<_> = find_rumours(&lines).iter().map(|&(at, r)| (at, r.name, r.map)).collect();
        let expected = [
            (2, "Bleak and Awful", "Bleached Shoals"),
            (3, "It's Dry at Least", "Sloughed Gully"),
            (4, "It's Warm", "Grazed Prairie"),
        ];
        assert_eq!(found, expected);
        // ไม่มีหัวข้อ = ไม่ใช่หน้าต่างข่าวลือ
        assert!(find_rumours(&lines[2..]).is_empty());
    }

    #[test]
    fn thai_rumours_should_never_be_close_to_each_other() {
        for (at, one) in RUMOURS.iter().enumerate() {
            assert_eq!(lookup(one.thai_name), Some(one));
            for other in &RUMOURS[at + 1..] {
                assert!(thai_error(one.thai_name, other.thai_name) > 2.0 * MAX_THAI_ERROR);
            }
        }
    }
}
