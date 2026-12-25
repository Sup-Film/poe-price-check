//! ราคาชุดล่าสุดบนดิสก์ (`prices.json`): เปิดโปรแกรมแล้วมีราคาใช้ทันที แม้เน็ตช้าหรือหลุด.
//!
//! ไฟล์ผูกกับลีกเดียว และจำเวลาที่ดึงของแต่ละหมวดแยกกัน หมวดที่ดึงพลาดซ้ำ ๆ จึงไม่ดูใหม่ตามหมวดอื่น.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::log;
use crate::models::{PriceEntry, PriceMap, Rates};
use crate::ninja::CATEGORIES;

/// ราคาเก่ากว่านี้ไม่ใช้: ราคาในเกมขยับทุกวัน เกินหนึ่งวันบอกราคาผิดได้แย่กว่าไม่บอก
/// แต่ยังครอบคนที่เล่นวันละรอบ.
pub const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// นาฬิกาเครื่องถูกปรับถอยได้เล็กน้อย; เวลาในอนาคตเกินนี้ = บอกอายุไม่ได้ ไม่ใช้.
const CLOCK_SLACK: Duration = Duration::from_secs(5 * 60);
const VERSION: u64 = 1;

/// ราคาที่ใช้อยู่ของหนึ่งหมวด.
#[derive(Clone)]
pub struct Kept {
    pub prices: Arc<PriceMap>,
    pub fetched_at: SystemTime,
    /// มาจากดิสก์ และยังไม่มีราคาใหม่จากเน็ตมาแทน.
    pub from_disk: bool,
}

/// เขียนไฟล์ชั่วคราวให้เสร็จก่อนค่อยสลับ ดิสก์เต็มหรือปิดโปรแกรมกลางทาง ไฟล์เดิมยังอยู่ครบ.
pub fn save(path: &Path, league: &str, categories: &HashMap<&'static str, Kept>) -> io::Result<()> {
    let mut out = Vec::with_capacity(512 * 1024);
    write!(out, "{{\"version\":{VERSION},\"league\":")?;
    serde_json::to_writer(&mut out, league)?;
    out.extend_from_slice(b",\"categories\":{");
    let kept = CATEGORIES.iter().filter_map(|category| categories.get_key_value(category.name));
    for (i, (name, kept)) in kept.enumerate() {
        let at = kept.fetched_at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let comma = if i == 0 { "" } else { "," };
        write!(out, "{comma}\"{name}\":{{\"at\":{at},\"items\":[")?;
        for (i, (key, entry)) in kept.prices.iter().enumerate() {
            if i > 0 {
                out.push(b',');
            }
            // แถวสองช่อง = ยังไม่มีการซื้อขาย; ห้าช่อง = มีราคา
            let (key, icon) = (&**key, entry.icon.as_deref());
            match entry.market {
                None => serde_json::to_writer(&mut out, &(key, icon))?,
                Some(Rates { divine, exalted, chaos }) => {
                    serde_json::to_writer(&mut out, &(key, icon, divine, exalted, chaos))?
                }
            }
        }
        out.extend_from_slice(b"]}");
    }
    out.extend_from_slice(b"}}");
    let temp = path.with_extension("tmp");
    fs::write(&temp, out)?;
    fs::rename(&temp, path)
}

/// หมวดที่ยังใช้ได้ ณ เวลา `now`. `None` = ไม่มีไฟล์, เสีย, เป็นของลีกอื่น หรือเก่าเกินทั้งหมด.
pub fn load(path: &Path, league: &str, now: SystemTime) -> Option<HashMap<&'static str, Kept>> {
    let bytes = fs::read(path)
        .inspect_err(|error| {
            if error.kind() != io::ErrorKind::NotFound {
                log!("[cache] อ่านไม่ได้: {error}");
            }
        })
        .ok()?;
    let file: Value =
        serde_json::from_slice(&bytes).inspect_err(|error| log!("[cache] ไฟล์เสีย ไม่ใช้: {error}")).ok()?;
    if file["version"].as_u64() != Some(VERSION) || file["league"].as_str() != Some(league) {
        return None;
    }
    let mut kept = HashMap::new();
    for category in CATEGORIES {
        let saved = &file["categories"][category.name];
        let at = saved["at"].as_u64().and_then(|at| UNIX_EPOCH.checked_add(Duration::from_secs(at)));
        let Some(fetched_at) = at.filter(|&at| usable(at, now)) else { continue };
        let Some(prices) = read_prices(&saved["items"]) else {
            log!("[cache] ไฟล์เสียที่หมวด {} ไม่ใช้", category.name);
            return None;
        };
        kept.insert(category.name, Kept { prices: Arc::new(prices), fetched_at, from_disk: true });
    }
    (!kept.is_empty()).then_some(kept)
}

fn usable(fetched_at: SystemTime, now: SystemTime) -> bool {
    match now.duration_since(fetched_at) {
        Ok(age) => age <= MAX_AGE,
        Err(ahead) => ahead.duration() <= CLOCK_SLACK,
    }
}

/// `None` = มีแถวผิดรูป.
fn read_prices(items: &Value) -> Option<PriceMap> {
    let rate = |value: &Value| if value.is_null() { Some(None) } else { value.as_f64().map(Some) };
    let mut prices = PriceMap::default();
    for row in items.as_array()? {
        let (key, icon, market) = match row.as_array()?.as_slice() {
            [key, icon] => (key, icon, None),
            [key, icon, divine, exalted, chaos] => {
                let rates = Rates { divine: rate(divine)?, exalted: rate(exalted)?, chaos: rate(chaos)? };
                (key, icon, Some(rates))
            }
            _ => return None,
        };
        let icon = if icon.is_null() { None } else { Some(Arc::from(icon.as_str()?)) };
        prices.insert(key.as_str()?, PriceEntry { market, icon });
    }
    Some(prices)
}
