//! ข้อสอบของโหมดจำรูป (F7) ด้วยไอคอนครบทุกตัวในคลัง. วิธีอ่านผลอยู่ใน `.omp/skills/icon-exam/SKILL.md`.
//!
//! ใช้: `cargo run --profile exam --example icon_exam [-- all|real|synth|speed]`

mod real;
mod synthetic;
mod world;

use std::collections::BTreeMap;
use std::error::Error;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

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

/// ทำ `work` กับทุกชิ้นพร้อมกันครึ่งหนึ่งของ CPU (ผู้ใช้ทำงานบนเครื่องเดียวกัน). ผลเรียงตาม `items`.
fn side_by_side<T: Sync, R: Send>(items: &[T], work: impl Fn(usize, &T) -> R + Sync) -> Vec<R> {
    let threads = thread::available_parallelism().map_or(1, |cpus| cpus.get().div_ceil(2));
    let next = AtomicUsize::new(0);
    let worker = || {
        let mut done = Vec::new();
        while let at = next.fetch_add(1, Ordering::Relaxed)
            && let Some(item) = items.get(at)
        {
            done.push((at, work(at, item)));
        }
        done
    };
    let mut done: Vec<(usize, R)> = thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.min(items.len())).map(|_| scope.spawn(worker)).collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
            .collect()
    });
    done.sort_unstable_by_key(|&(at, _)| at);
    done.into_iter().map(|(_, result)| result).collect()
}

fn main() -> Outcome<()> {
    let what = std::env::args().nth(1).unwrap_or_else(|| "all".to_owned());
    if !["all", "real", "synth", "speed"].contains(&what.as_str()) {
        return Err("ใช้: icon_exam [all|real|synth|speed]".into());
    }
    let world = World::load()?;
    if what == "speed" {
        return real::speed(&world);
    }
    if what != "synth" {
        real::run(&world)?;
    }
    if what != "real" {
        synthetic::run(&world, &CellKind::NORMAL)?.print("ภาพสังเคราะห์ ช่องปกติ");
        synthetic::run(&world, &CellKind::SMALL)?.print("ภาพสังเคราะห์ ช่องเล็ก");
    }
    Ok(())
}
