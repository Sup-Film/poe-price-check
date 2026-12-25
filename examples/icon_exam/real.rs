//! ภาพจอจริงจาก repo สาธารณะ เทียบกับคำตอบใน `images.json`.
//! ภาพเป็นของคนอื่น จึงโหลดมาเก็บในเครื่องเท่านั้น ห้ามเอาเข้า repo นี้.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use poe_price_check::geometry::Area;
use poe_price_check::icon_scan::{IconRow, scan_icons};
use poe_price_check::image::Image;
use poe_price_check::win::http::percent_encode;
use poe_price_check::win::imaging::Picture;
use serde_json::Value;

use crate::world::World;
use crate::{Outcome, Report, side_by_side};

const IMAGES: &str = include_str!("../../.omp/skills/icon-exam/images.json");
/// ตำแหน่งต่างกันไม่ถึงเท่านี้ (พิกเซล) = ชิ้นเดียวกัน.
const SAME_PLACE: f64 = 14.0;

struct Shot {
    repo: String,
    commit: String,
    path: String,
    /// ความสูงของหน้าต่างเกม (ภาพอาจถูกครอป).
    height: i32,
    items: Vec<Item>,
}

struct Item {
    x: f64,
    y: f64,
    names: BTreeSet<String>,
}

/// ให้คะแนนทุกภาพ พร้อมกันหลายภาพ.
pub fn run(world: &World) -> Outcome<()> {
    let shots = shots()?;
    // Err ชั้นนอก = ข้อสอบเสีย ต้องหยุด, ชั้นใน = โหลดภาพไม่ได้ ข้ามได้
    let scans = side_by_side(&shots, |number, shot| -> Result<Result<_, String>, String> {
        let file = match shot.download(&world.folder, number) {
            Ok(file) => file,
            Err(error) => return Ok(Err(error.to_string())),
        };
        let rows = open(&file).and_then(|screen| shot.scan(world, &screen));
        rows.map(Ok).map_err(|error| format!("{}/{}: {error}", shot.repo, shot.path))
    });
    let mut report = Report::default();
    let mut graded = 0;
    for (shot, scan) in shots.iter().zip(scans) {
        match scan? {
            Ok(rows) => {
                graded += 1;
                shot.grade(rows, &mut report);
            }
            Err(error) => println!("โหลดไม่ได้: {}/{} ({error})", shot.repo, shot.path),
        }
    }
    report.print(&format!("ภาพจริง {graded}/{} ภาพ", shots.len()));
    Ok(())
}

/// เวลาต่อภาพแบบที่ผู้ใช้เจอ จึงทำทีละภาพ.
pub fn speed(world: &World) -> Outcome<()> {
    let shots = shots()?;
    let mut spent = Duration::ZERO;
    for (number, shot) in shots.iter().enumerate() {
        let screen = open(&shot.download(&world.folder, number)?)?;
        let started = Instant::now();
        shot.scan(world, &screen)?;
        spent += started.elapsed();
    }
    println!("เฉลี่ย {:.2} วินาทีต่อภาพ ({} ภาพ)", spent.as_secs_f64() / shots.len() as f64, shots.len());
    Ok(())
}

fn shots() -> Outcome<Vec<Shot>> {
    let shots: Vec<Value> = serde_json::from_str(IMAGES)?;
    let parsed = shots.iter().enumerate();
    parsed
        .map(|(number, shot)| Shot::parse(shot).ok_or_else(|| format!("images.json ข้อ {number} ผิดรูป").into()))
        .collect()
}

impl Shot {
    fn parse(shot: &Value) -> Option<Self> {
        let text = |field: &str| Some(shot[field].as_str()?.to_owned());
        let item = |item: &Value| {
            let names = item[2].as_array()?.iter().filter_map(Value::as_str).map(str::to_owned).collect();
            Some(Item { x: item[0].as_f64()?, y: item[1].as_f64()?, names })
        };
        Some(Shot {
            repo: text("repo")?,
            commit: text("commit")?,
            path: text("path")?,
            height: i32::try_from(shot["height"].as_i64()?).ok()?,
            items: shot["items"].as_array()?.iter().map(item).collect::<Option<_>>()?,
        })
    }

    /// ภาพในเครื่อง; ยังไม่มี = โหลดด้วย curl ที่มากับ Windows (ตัวโปรแกรมเองต่อเว็บนี้ไม่ได้).
    fn download(&self, folder: &Path, number: usize) -> Outcome<PathBuf> {
        let extension = Path::new(&self.path).extension().unwrap_or_default().to_string_lossy();
        let file = folder.join(format!("{number:02}.{extension}"));
        if !file.exists() {
            let path = self.path.split('/').map(percent_encode).collect::<Vec<_>>().join("/");
            let url = format!("https://raw.githubusercontent.com/{}/{}/{path}", self.repo, self.commit);
            let status = Command::new("curl.exe")
                .args([
                    "--fail",
                    "--silent",
                    "--show-error",
                    "--max-time",
                    "30",
                    "--remove-on-error",
                    "--output",
                ])
                .arg(&file)
                .arg(url)
                .status()?;
            if !status.success() {
                return Err(status.to_string().into());
            }
        }
        Ok(file)
    }

    fn scan(&self, world: &World, screen: &Image) -> Outcome<Vec<IconRow>> {
        let window = Area { left: 0, top: 0, width: screen.width() as i32, height: self.height };
        Ok(scan_icons(screen, &world.library, &world.index, Some(window))?.rows)
    }

    fn grade(&self, mut rows: Vec<IconRow>, report: &mut Report) {
        let picture = Path::new(&self.path).file_name().unwrap_or_default().to_string_lossy();
        let describe = |x: f64, y: f64| format!("{} {picture} ({x:.0},{y:.0})", self.repo);
        for item in &self.items {
            let near = |row: &IconRow| {
                (row.bounds.x - item.x).abs() < SAME_PLACE && (row.bounds.y - item.y).abs() < SAME_PLACE
            };
            let Some(at) = rows.iter().position(near) else {
                report.note("หาย", format!("{} {:?}", describe(item.x, item.y), item.names));
                continue;
            };
            let row = rows.remove(at);
            let names = names(&row);
            let details =
                || format!("{} {:?} -> {names:?} {:.3}", describe(item.x, item.y), item.names, row.score);
            if names.is_disjoint(&item.names) {
                report.note("ผิด", details());
            } else if names.len() > item.names.len() {
                report.note("แยกไม่ออกเพิ่มขึ้น", details());
            } else {
                report.count("เหมือนเดิม");
            }
        }
        for row in rows {
            let place = describe(row.bounds.x, row.bounds.y);
            report.note("เกินมา", format!("{place} {:?} {:.3}", names(&row), row.score));
        }
    }
}

fn names(row: &IconRow) -> BTreeSet<String> {
    row.candidates.iter().map(|(name, _)| name.to_string()).collect()
}

fn open(file: &Path) -> Outcome<Image> {
    let picture = Picture::open(&fs::read(file)?)?;
    let (width, height) = picture.size()?;
    Ok(picture.scaled(width, height)?)
}
