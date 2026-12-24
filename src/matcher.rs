//! จับคู่ชื่อไอเทม (ที่อาจอ่านเพี้ยนจาก OCR) เข้ากับ price key ตามลำดับ:
//!   1. uncut gem  ปักหมุดด้วยชนิด + เลเวลแบบเป๊ะ (ต่างเลเวลราคาต่างกันหลายเท่า จึงไม่ใช้ fuzzy)
//!   2. exact
//!   3. prefix     ชื่อยาว 10 ตัวขึ้นไป และขึ้นต้น key อยู่ key เดียว
//!   4. fuzzy      ชื่อยาว 7 ตัวขึ้นไป คำระดับ/ฝั่งต้องตรง และผลที่สูสีกันจะไม่จับ
//!
//! ชื่อที่มีอักษรไทยเทียบกับตารางชื่อไทยอย่างเดียว ([`thai_names`]).

use std::collections::HashMap;
use std::sync::Arc;

use crate::models::{PriceEntry, PriceSnapshot};
use crate::normalizer::normalize;
use crate::thai_names;

/// ความคล้ายต้อง "มากกว่า" ค่านี้: ผิดได้ 1 ตัวเมื่อยาว 7 ตัวขึ้นไป, 2 ตัวเมื่อยาว 13 ตัวขึ้นไป.
pub const FUZZY_THRESHOLD: f64 = 0.84;
const MIN_PREFIX_LEN: usize = 10;
const MIN_FUZZY_LEN: usize = 7;
/// คำที่แยกเป็นไอเทมคนละตัว fuzzy ห้ามสลับหรือเติม/ตัดทิ้ง.
const DISTINCT_WORDS: [&str; 5] = ["lesser", "greater", "perfect", "sinistral", "dextral"];
/// เจมตีราคาด้วยชนิด + เลเวลเท่านั้น key กลุ่มนี้จึงห้ามเข้า fuzzy.
const GEM_KEY_PREFIX: &str = "uncut ";
const GEM_TYPES: [&str; 3] = ["skill", "spirit", "support"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Method {
    Gem,
    Exact,
    Prefix,
    Fuzzy(f64),
    /// จับจากชื่อภาษาไทย (ความคล้าย 0-1).
    Thai(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Match {
    Found {
        key: Arc<str>,
        entry: PriceEntry,
        method: Method,
    },
    /// เป็น uncut gem แต่อ่านชนิด/เลเวลไม่ครบ หรือไม่มีราคา.
    GemUnknown,
    /// ข้อความขึ้นต้นหลายไอเทม ไม่รู้ว่าชิ้นไหน.
    Ambiguous,
    Miss,
}

impl Match {
    pub fn entry(&self) -> Option<&PriceEntry> {
        match self {
            Match::Found { entry, .. } => Some(entry),
            _ => None,
        }
    }

    /// ชื่อวิธีที่จับได้ (ใช้ใน log).
    pub fn method_name(&self) -> &'static str {
        match self {
            Match::Found { method: Method::Gem, .. } => "gem",
            Match::Found { method: Method::Exact, .. } => "exact",
            Match::Found { method: Method::Prefix, .. } => "prefix",
            Match::Found { method: Method::Fuzzy(_), .. } => "fuzzy",
            Match::Found { method: Method::Thai(_), .. } => "thai",
            Match::GemUnknown => "gem-unknown",
            Match::Ambiguous => "ambiguous",
            Match::Miss => "miss",
        }
    }
}

/// edit distance แบบสองแถว.
pub fn levenshtein(a: &str, b: &str) -> usize {
    if a.is_ascii() && b.is_ascii() {
        return distance(a.as_bytes(), b.as_bytes());
    }
    distance(&a.chars().collect::<Vec<_>>(), &b.chars().collect::<Vec<_>>())
}

pub fn distance<T: PartialEq>(a: &[T], b: &[T]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let cost = diagonal + usize::from(x != y);
            diagonal = row[j + 1];
            row[j + 1] = cost.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

fn chars(text: &str) -> usize {
    text.chars().count()
}

/// คำในชื่อ OCR ที่น่าจะเป็นคำระดับ/ฝั่ง: (คำที่อ่านได้, คำจริง) ยอมให้อ่านเพี้ยน 2 ตัว.
fn distinct_marks(name: &str) -> Vec<(String, &'static str)> {
    let tokens: Vec<&str> = name.split_whitespace().collect();
    let mut marks = Vec::new();
    for token in &tokens {
        let near = |word: &&&str| {
            token.contains(**word)
                || (chars(token).abs_diff(word.len()) <= 2 && levenshtein(token, word) <= 2)
        };
        if let Some(word) = DISTINCT_WORDS.iter().find(near) {
            marks.push((token.to_string(), *word));
        }
    }
    // OCR ตัดคำกลางคัน ("le ser"): ต่อคำติดกันแล้วเทียบแบบเข้มกว่า
    for pair in tokens.windows(2) {
        let joined = pair.concat();
        let near = |word: &&&str| chars(&joined).abs_diff(word.len()) <= 1 && levenshtein(&joined, word) <= 1;
        if let Some(word) = DISTINCT_WORDS.iter().find(near) {
            marks.push((joined, *word));
        }
    }
    marks
}

/// คำระดับ/ฝั่งของชื่อ OCR กับของ key ต้องตรงกันทั้งสองทาง.
fn words_agree(marks: &[(String, &str)], key: &str) -> bool {
    let words: Vec<&str> = key.split_whitespace().collect();
    if DISTINCT_WORDS.iter().any(|word| words.contains(word) && marks.iter().all(|(_, w)| w != word)) {
        return false;
    }
    // คำธรรมดาที่คล้ายคำระดับ ("vessel") ผ่านได้ ถ้า key มีคำที่ใกล้มันไม่น้อยกว่าคำระดับ
    marks.iter().all(|(token, word)| {
        words.contains(word)
            || words.iter().any(|k| {
                k.starts_with(token.as_str()) || levenshtein(token, k) <= levenshtein(token, word).min(2)
            })
    })
}

/// key ที่คล้าย `name` ที่สุดกับคะแนน. `None` = ไม่มีตัวที่ใกล้พอ หรือมีคู่แข่งที่ใกล้เท่า ๆ กัน (ไม่เดา).
pub fn best_fuzzy<'a>(
    keys_by_length: &'a HashMap<usize, Vec<Arc<str>>>,
    name: &str,
) -> Option<(&'a Arc<str>, f64)> {
    let size = chars(name);
    let mut counts: Vec<(char, usize)> = Vec::new();
    for c in name.chars() {
        match counts.iter_mut().find(|(known, _)| *known == c) {
            Some((_, n)) => *n += 1,
            None => counts.push((c, 1)),
        }
    }
    let marks = distinct_marks(name);
    // ระยะจริงไม่มีทางน้อยกว่าจำนวนตัวอักษรที่จับคู่กันไม่ได้ ถูกกว่า levenshtein มาก
    let lower_bound = |key: &str, length: usize| {
        let common: usize = counts.iter().map(|&(c, n)| n.min(key.chars().filter(|&k| k == c).count())).sum();
        size.max(length) - common
    };
    let near = || {
        (size.saturating_sub(3)..size + 4)
            .filter_map(|length| keys_by_length.get(&length).map(|keys| (length, keys)))
            .flat_map(|(length, keys)| keys.iter().map(move |key| (length, key)))
    };
    let fits = |key: &str| !key.starts_with(GEM_KEY_PREFIX) && words_agree(&marks, key);

    let mut best: Option<(&Arc<str>, usize)> = None;
    let mut best_score = FUZZY_THRESHOLD;
    for (length, key) in near() {
        let longest = size.max(length) as f64;
        if 1.0 - lower_bound(key, length) as f64 / longest <= best_score {
            continue;
        }
        let dist = levenshtein(name, key);
        let score = 1.0 - dist as f64 / longest;
        if score > best_score && fits(key) {
            best = Some((key, dist));
            best_score = score;
        }
    }
    let (best, best_dist) = best?;

    // คู่แข่งที่ระยะเท่ากัน หรือห่างกว่าแค่ 1 ทั้งที่สอง key ต่างกันเกิน 1 ตัว
    // = ตัวอักษรที่ใช้แยกสองชื่อนี้อ่านเสียไป จึงตัดสินไม่ได้
    let limit = best_dist + 1;
    for (length, key) in near() {
        if key == best || lower_bound(key, length) > limit {
            continue;
        }
        let dist = levenshtein(name, key);
        if dist > limit || (dist == limit && levenshtein(best, key) <= 1) {
            continue;
        }
        if fits(key) {
            return None;
        }
    }
    Some((best, best_score))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Gem {
    No,
    /// เป็นเจม แต่อ่านชนิดหรือเลเวลไม่ได้.
    Unknown,
    Key(String),
}

/// เป็น uncut gem ไหม. ต้องมีคำแบบ "uncut" (ทนเพี้ยน 1 ตัว) บวกคำชนิดหรือ "gem"
/// มอดบนเกียร์ ("... Skill Gems") จึงไม่ถูกนับ. เลขเลเวลต้องอ่านได้ตรง ๆ เท่านั้น.
pub fn resolve_gem(name: &str) -> Gem {
    let words: Vec<&str> = name.split_whitespace().collect();
    if !words.iter().any(|w| w.contains("uncut") || levenshtein(w, "uncut") <= 1) {
        return Gem::No;
    }
    let mut types =
        GEM_TYPES.map(|t| (words.iter().map(|w| levenshtein(w, t)).min().unwrap_or(usize::MAX), t));
    types.sort();
    let (dist, kind) = types[0];
    let type_ok = dist <= 2 && types[1].0 > dist;
    if !type_ok && !name.contains("gem") {
        return Gem::No;
    }
    let level =
        words.windows(2).find(|w| w[0] == "level" && w[1].chars().all(char::is_numeric)).map(|w| w[1]);
    match level {
        Some(level) if type_ok => Gem::Key(format!("uncut {kind} gem level {level}")),
        _ => Gem::Unknown,
    }
}

pub fn resolve(snapshot: &PriceSnapshot, raw_name: &str) -> Match {
    let found = |key: &str, method: Method| {
        snapshot.prices.get(key).map(|entry| Match::Found {
            key: Arc::from(key),
            entry: entry.clone(),
            method,
        })
    };
    if thai_names::is_thai(raw_name) {
        let hit = thai_names::find(raw_name);
        return hit.and_then(|(key, score)| found(key, Method::Thai(score))).unwrap_or(Match::Miss);
    }

    let name = normalize(raw_name);
    match resolve_gem(&name) {
        Gem::Key(key) => return found(&key, Method::Gem).unwrap_or(Match::GemUnknown),
        Gem::Unknown => return Match::GemUnknown,
        Gem::No => {}
    }
    if let Some(hit) = found(&name, Method::Exact) {
        return hit;
    }
    let size = chars(&name);
    let mut ambiguous = false;
    if size >= MIN_PREFIX_LEN {
        let mut candidates = snapshot.prices.iter().map(|(k, _)| k).filter(|k| k.starts_with(&name));
        if let Some(first) = candidates.next() {
            if candidates.next().is_none() {
                return found(first, Method::Prefix).unwrap_or(Match::Miss);
            }
            ambiguous = true;
        }
    }
    if size >= MIN_FUZZY_LEN
        && let Some((key, score)) = best_fuzzy(&snapshot.keys_by_length, &name)
    {
        return found(key, Method::Fuzzy(score)).unwrap_or(Match::Miss);
    }
    if ambiguous { Match::Ambiguous } else { Match::Miss }
}
