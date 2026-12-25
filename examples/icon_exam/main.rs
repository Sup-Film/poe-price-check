//! ข้อสอบของโหมดจำรูป (F7) ด้วยไอคอนครบทุกตัวในคลัง. วิธีอ่านผลอยู่ใน `.omp/skills/icon-exam/SKILL.md`.
//!
//! ใช้: `cargo run --profile exam --example icon_exam [-- all|real|synth]`

mod real;
mod synthetic;
mod world;

use std::collections::BTreeMap;
use std::error::Error;

use poe_price_check::icon_match::CellKind;

use world::World;

type Outcome<T> = Result<T, Box<dyn Error>>;

/// คะแนนของข้อสอบหนึ่งชุด.
#[derive(Default)]
struct Report {
    tally: BTreeMap<&'static str, usize>,
    /// รายละเอียดของข้อที่ต้องกลับไปดู.
    notes: Vec<String>,
}

impl Report {
    fn count(&mut self, result: &'static str) {
        *self.tally.entry(result).or_default() += 1;
    }

    fn note(&mut self, result: &'static str, details: String) {
        self.count(result);
        self.notes.push(format!("{result}: {details}"));
    }

    fn print(&self, title: &str) {
        let tally: Vec<String> =
            self.tally.iter().map(|(result, count)| format!("{result} {count}")).collect();
        println!("{title}: {}", tally.join(", "));
        self.notes.iter().for_each(|note| println!("  {note}"));
    }
}

fn main() -> Outcome<()> {
    let what = std::env::args().nth(1).unwrap_or_else(|| "all".to_owned());
    if !["all", "real", "synth"].contains(&what.as_str()) {
        return Err("ใช้: icon_exam [all|real|synth]".into());
    }
    let world = World::load()?;
    if what != "synth" {
        real::run(&world)?;
    }
    if what != "real" {
        synthetic::run(&world, &CellKind::NORMAL)?.print("ภาพสังเคราะห์ ช่องปกติ");
        synthetic::run(&world, &CellKind::SMALL)?.print("ภาพสังเคราะห์ ช่องเล็ก");
    }
    Ok(())
}
