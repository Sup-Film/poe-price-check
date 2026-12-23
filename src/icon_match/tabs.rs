//! แท็บพิเศษของ stash ที่เกมกำหนดไว้แล้วว่าช่องไหนเก็บอะไร.
//!
//! ตำแหน่งวัดจากภาพจอหลายภาพที่ตรงกันทุกภาพ หน่วยเป็นพิกเซลของภาพที่ย่อให้หนึ่งช่อง = [`CELL`](super::CELL)
//! ระยะห่างจากขอบจอไม่ตายตัว (ขึ้นกับจำนวนแถวของชื่อแท็บ) จึงวางตารางตามช่องที่เจอบนจอ.

use std::collections::{HashMap, HashSet};

use super::CellKind;

/// วางตารางต้องมีช่องที่ตรงอย่างน้อยเท่านี้ และตรงเกินสัดส่วนนี้ของช่องที่เจอ.
const LEAST_FITTING: usize = 4;
const FITTING_SHARE: f64 = 0.6;
/// ช่องที่เจอเหลื่อมจากตารางได้ข้างละเท่านี้.
const SLACK: i32 = 2;

/// ช่องหนึ่งช่อง: มุมซ้ายบน และชื่อ (key ราคา) ของสิ่งเดียวที่วางได้.
/// `None` = วางอะไรก็ได้ หรือยังไม่รู้ว่าเป็นของอะไร.
type Slot = (f64, f64, Option<String>);

/// ช่องบนจอหลังวางตารางของแท็บแล้ว.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placed {
    pub corners: Vec<(i32, i32)>,
    /// มุมของช่อง -> ชื่อของสิ่งเดียวที่วางได้.
    pub names: HashMap<(i32, i32), String>,
}

/// วางแท็บที่เข้ากับช่องที่เจอที่สุด. `kind` = ช่องที่ใช้หา.
/// `None` = ไม่ใช่แท็บที่รู้จัก.
pub fn place(found: &[(i32, i32)], kind: &CellKind) -> Option<Placed> {
    let tabs = if kind.size == CellKind::ESSENCE.size { vec![essence()] } else { vec![currency(), runes()] };
    let fits = tabs.into_iter().filter_map(|tab| Some((offset(&tab, found)?, tab)));
    // ของน้อยชิ้นอาจตรงกับหลายแท็บ: เลือกแท็บที่เลื่อนน้อยสุด
    let shift = |(_, dx, dy): (usize, f64, f64)| (dx.abs() + dy.abs()).round() as i32;
    let ((_, dx, dy), tab) = fits.max_by_key(|(fit, _)| (fit.0, -shift(*fit)))?;

    let mut placed = Placed { corners: found.to_vec(), ..Placed::default() };
    for (x, y, name) in tab {
        let expected = ((x + dx).round() as i32, (y + dy).round() as i32);
        // ช่องที่เจอเองวัดจากขอบจริง จึงแม่นกว่าตาราง
        let seen = found.iter().copied().find(|&corner| is_near(corner, expected, 2 * SLACK));
        let corner = seen.unwrap_or_else(|| {
            placed.corners.push(expected);
            expected
        });
        if let Some(name) = name {
            placed.names.insert(corner, name);
        }
    }
    Some(placed)
}

fn is_near((ax, ay): (i32, i32), (bx, by): (i32, i32), slack: i32) -> bool {
    (ax - bx).abs() <= slack && (ay - by).abs() <= slack
}

/// (จำนวนช่องที่ตรง, ระยะเลื่อน x, y) ที่ทำให้ช่องตรงกับที่เจอมากที่สุด.
fn offset(tab: &[Slot], found: &[(i32, i32)]) -> Option<(usize, f64, f64)> {
    let shifts: Vec<(usize, f64, f64)> = found
        .iter()
        .enumerate()
        .flat_map(|(at, &(a, b))| tab.iter().map(move |(x, y, _)| (at, f64::from(a) - x, f64::from(b) - y)))
        .collect();
    let mut bins: HashMap<(i32, i32), usize> = HashMap::new();
    for &(_, dx, dy) in &shifts {
        *bins.entry((dx.round() as i32, dy.round() as i32)).or_default() += 1;
    }
    let around = |(x, y): (i32, i32)| {
        let near = (-SLACK..=SLACK).flat_map(|a| (-SLACK..=SLACK).map(move |b| (x + a, y + b)));
        near.filter_map(|bin| bins.get(&bin)).sum::<usize>()
    };
    // ตารางเป็นช่วงเท่า ๆ กัน เลื่อนไปหนึ่งช่องอาจตรงเท่ากัน: เลือกที่เลื่อนน้อยสุด
    let &best = bins.keys().max_by_key(|&&(x, y)| (around((x, y)), -(x.abs() + y.abs()), x, y))?;
    let agreeing: Vec<_> = shifts
        .iter()
        .filter(|(_, x, y)| is_near((x.round() as i32, y.round() as i32), best, SLACK))
        .collect();
    let fitting = agreeing.iter().map(|(at, ..)| at).collect::<HashSet<_>>().len();
    let mean = |axis: fn(&(usize, f64, f64)) -> f64| {
        agreeing.iter().map(|shift| axis(shift)).sum::<f64>() / agreeing.len() as f64
    };
    (fitting >= LEAST_FITTING && fitting as f64 >= found.len() as f64 * FITTING_SHARE)
        .then(|| (fitting, mean(|shift| shift.1), mean(|shift| shift.2)))
}

/// แถวละชื่อ คอลัมน์ละขั้น เช่น `lesser desert rune`, `desert rune`, `greater desert rune`.
fn tiers(columns: &[(f64, &str)], top: f64, pitch: f64, names: &[&str]) -> Vec<Slot> {
    let row = |(row, name): (usize, &&str)| {
        columns
            .iter()
            .map(|(x, tier)| (*x, top + pitch * row as f64, Some(format!("{tier}{name}"))))
            .collect::<Vec<_>>()
    };
    names.iter().enumerate().flat_map(row).collect()
}

/// ช่องที่วางอะไรก็ได้ หรือยังไม่รู้ว่าเป็นของอะไร.
fn open(columns: &[f64], rows: &[f64]) -> Vec<Slot> {
    rows.iter().flat_map(|y| columns.iter().map(|x| (*x, *y, None))).collect()
}

fn currency() -> Vec<Slot> {
    let orbs = ["orb of transmutation", "orb of augmentation", "regal orb", "exalted orb", "chaos orb"];
    let others = [
        (139.7, 110.0, "orb of alchemy"),
        (182.9, 110.0, "vaal orb"),
        (223.0, 110.0, "orb of annulment"),
        (272.8, 110.0, "lesser jeweller s orb"),
        (309.9, 109.5, "greater jeweller s orb"),
        (345.7, 109.5, "perfect jeweller s orb"),
        (139.7, 150.1, "orb of chance"),
        (182.9, 150.1, "fracturing orb"),
        (224.2, 150.1, "divine orb"),
        (346.9, 150.1, "artificer s orb"),
        (264.9, 203.5, "arcanist s etcher"),
        (303.8, 204.1, "armourer s scrap"),
        (345.1, 204.1, "blacksmith s whetstone"),
        (303.8, 244.8, "glassblower s bauble"),
        (345.1, 244.8, "gemcutter s prism"),
        (346.9, 297.7, "scroll of wisdom"),
        (119.1, 351.8, "transmutation shard"),
        (159.8, 351.8, "regal shard"),
        (202.0, 351.8, "chance shard"),
        (241.8, 351.8, "artificer s shard"),
    ];
    let mut slots = tiers(&[(17.0, ""), (54.1, "greater "), (91.4, "perfect ")], 110.0, 40.8, &orbs);
    slots.extend(others.map(|(x, y, name)| (x, y, Some(name.to_owned()))));
    slots.extend(open(&[160.0, 201.0], &[191.5]));
    slots.extend(open(&[69.9, 107.0, 144.5, 182.0, 219.9, 257.0, 293.5], &[396.5, 433.5]));
    slots
}

fn runes() -> Vec<Slot> {
    let block = |x: f64, names: &[&str]| {
        let names: Vec<String> = names.iter().map(|name| format!("{name} rune")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        tiers(&[(x, "lesser "), (x + 37.0, ""), (x + 74.2, "greater ")], 144.0, 41.0, &names)
    };
    let mut slots = block(21.9, &["desert", "iron", "rebirth", "robust", "vision"]);
    slots.extend(block(149.0, &["glacial", "body", "inspiration", "adept", "ward"]));
    slots.extend(block(276.2, &["storm", "mind", "stone", "resolve", "charging"]));
    slots.extend(open(
        &std::array::from_fn::<f64, 9, _>(|col| 21.5 + 41.0 * col as f64),
        &[356.7, 397.7, 438.7],
    ));
    slots
}

fn essence() -> Vec<Slot> {
    let block = |x: f64, names: &[&str]| {
        let names: Vec<String> = names.iter().map(|name| format!("essence of {name}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let columns = [(x, "lesser "), (x + 36.8, ""), (x + 72.5, "greater "), (x + 112.3, "perfect ")];
        tiers(&columns, 126.6, 42.0, &names)
    };
    let left = [
        "the body",
        "the mind",
        "enhancement",
        "flames",
        "insulation",
        "ice",
        "thawing",
        "electricity",
        "grounding",
        "ruin",
    ];
    let right = [
        "command",
        "abrasion",
        "sorcery",
        "haste",
        "alacrity",
        "seeking",
        "battle",
        "the infinite",
        "opulence",
    ];
    let mut slots = block(34.2, &left);
    slots.extend(block(283.8, &right));
    let row = |row: f64| 126.6 + 42.0 * row;
    slots.extend(open(&[195.7, 233.5], &[row(4.0), row(5.0), row(7.0), row(8.0), row(9.0)]));
    slots
}
