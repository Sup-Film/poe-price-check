//! ข่าวลือใน Expedition Logbook: ชื่อข่าวลือ -> แมพ / มอดเด่น / เทียร์ความคุ้ม.
//!
//! ข้อมูลเก็บในโปรแกรม ไม่ต่อเน็ต. เครดิต: ตารางจัดเทียร์โดยคอมมูนิตี้ผู้เล่นไทย (Google Sheet).

use std::sync::LazyLock;

use crate::matcher::levenshtein;
use crate::normalizer::normalize;
use crate::scan::OcrLine;

#[derive(Debug, PartialEq, Eq)]
pub struct Rumour {
    pub name: &'static str,
    pub map: &'static str,
    pub mods: &'static str,
    /// S+ ถึง F.
    pub rating: &'static str,
    /// ชื่อที่เกมโชว์ (หรือที่ OCR อ่านผิดแบบคงที่) เมื่อไม่ตรงกับ `name`.
    alias: Option<&'static str>,
}

const fn rumour(name: &'static str, map: &'static str, mods: &'static str, rating: &'static str) -> Rumour {
    Rumour { name, map, mods, rating, alias: None }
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

static RUMOURS: [Rumour; 19] = [
    rumour("Almost Paradise", "Untainted Paradise", "Exp", "C"),
    rumour("A Good Fellow", "Moment of Zen", "Seer", "C"),
    rumour("All That Glitters", "Castaway", "Gold", "A"),
    rumour("Bleak and Awful", "Barren Atoll", "Strongbox", "F"),
    rumour("Cold as Ice", "Frigid Bluffs", "Old Expedition", "A+"),
    rumour("Endless Cliffs", "Craggy Peninsula", "Rarity / Rogue Exiles", "A"),
    rumour("End of the Circle", "Sprawling Jungle", "Medved (Boss)", "B"),
    rumour("Fallen Stars", "Moor", "Runestones", "S+"),
    // ฟอนต์ลายมือทำให้ OCR อ่านบรรทัดนี้ผิดเป็นคำเดิมทุกครั้ง
    rumour("It's Dry at Least", "Sloughed Gully", "Monster Effectiveness", "D").also("It's at Lust"),
    rumour("It's Warm", "Lush Island", "Exp / Beyond / Hoards", "B").also("Warm but Risky"),
    rumour("Last to Fall", "Mournful Cliffside", "Vorana (Boss)", "B").also("The Last to Fall"),
    rumour("Nothing to Drink", "Stagnant Basin", "Oil", "A"),
    rumour("Origin of the Fall", "Obscure Island", "Olroth (Boss)", "A"),
    rumour("Reflective Waters", "Lake of Kalandra", "Ring Bases", "A"),
    rumour("Something Fishy", "Bleached Shoals", "Gold", "B+").also("Somethin' Fishy"),
    rumour("Sulphite!", "Scorched Cay", "Increased Rarity", "A"),
    rumour("Stardrinker", "Secluded Temple", "Uhtred (Boss)", "B"),
    // OCR อ่านผิดเป็นคำนี้ทุกครั้งเช่นกัน
    rumour("Unknown Ruins", "Exhumed Ruins", "Precursor Leylines", "B").also("Uwkwoww Miws"),
    rumour("Wild, Roaming Free", "Grazed Prairie", "Azmeri Spirits", "D"),
];

static INDEX: LazyLock<Vec<(String, &'static Rumour)>> =
    LazyLock::new(|| RUMOURS.iter().flat_map(|r| r.keys().map(move |key| (key, r))).collect());

/// คำเด่นของแต่ละข่าวลือ.
static TOKENS: LazyLock<Vec<(Vec<String>, &'static Rumour)>> = LazyLock::new(|| {
    RUMOURS.iter().map(|r| (r.keys().flat_map(|key| salient_words(&key)).collect(), r)).collect()
});

const FUZZY_THRESHOLD: f64 = 0.80;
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
/// จับเฉพาะบรรทัดใต้หัวข้อ "Island Rumours" จนถึง "Requires"/"Consumes" ที่อยู่แนวเดียวกับหัวข้อ
/// จอที่ไม่มีหัวข้อนี้จึงไม่มีทางได้ผลผิด ๆ.
pub fn find_rumours(lines: &[&OcrLine]) -> Vec<(usize, &'static Rumour)> {
    let Some(header) = lines.iter().position(|line| normalize(&line.text).contains("rumours")) else {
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

/// จับชื่อข่าวลือจากข้อความหนึ่งบรรทัด: ตรงเป๊ะ, วลีย่อย, คล้ายทั้งบรรทัด แล้วจึงทีละคำเด่น.
pub fn lookup(raw_text: &str) -> Option<&'static Rumour> {
    let key = rumour_key(raw_text);
    if key.is_empty() {
        return None;
    }
    let exact = INDEX.iter().find(|(known, _)| *known == key).map(|(_, rumour)| *rumour);
    exact.or_else(|| by_phrase(&key)).or_else(|| by_similarity(&key)).or_else(|| by_words(&key))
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
