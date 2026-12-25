//! ข้อความที่โชว์ในบรรทัดสถานะ. ส่วนหลัง " — " เป็นคำใบ้ปุ่มลัด ซึ่ง overlay วาดสีจางกว่า.

use crate::config::AppConfig;
use crate::models::PriceSnapshot;
use crate::ninja::CATEGORIES;

pub const BUSY: &str = "งานก่อนหน้ายังไม่เสร็จ (กำลังอ่าน/โหลดรูป) — รอสักครู่แล้วกดใหม่";
pub const READING: &str = "กำลังอ่าน…";
pub const RECOGNIZING: &str = "กำลังจำรูป…";
pub const PRICES_NOT_READY: &str = "ยังดึงราคาไม่เสร็จ";
pub const ASKING_TRADE: &str = "กำลังถามราคาเทรด…";
pub const NOBODY_SELLING: &str = "ไม่มีคนขายแบบซื้อได้ทันที";

pub fn first_fetch(league: &str) -> String {
    format!("กำลังดึงราคาครั้งแรก ({league})… รอสักครู่")
}

pub fn refetch(league: &str) -> String {
    format!("กำลังดึงราคาลีก {league} ใหม่…")
}

/// ผลการดึงราคา. `switched_from` = ลีกที่จบแล้ว ซึ่งเพิ่งย้ายออกมาให้.
/// `retrying` = โปรแกรมจะลองดึงหมวดที่พลาดใหม่เอง.
pub fn fetched(
    snapshot: &PriceSnapshot,
    config: &AppConfig,
    switched_from: Option<&str>,
    retrying: bool,
) -> String {
    let (count, league, keys) = (snapshot.item_count(), &snapshot.league, &config.keys);
    let retry = if retrying { " · กำลังลองใหม่เอง" } else { "" };
    let text = if count == 0 {
        format!("ดึงราคาลีก {league} ไม่ได้ (เช็คเน็ต/ชื่อลีก){retry} — กด {} → 'ดึงราคาใหม่ตอนนี้'", keys.settings.name)
    } else if snapshot.failed.len() == CATEGORIES.len() {
        format!("ดึงราคาไม่ได้ (เช็คเน็ต){retry} — ใช้ราคารอบก่อน {count} รายการ (ลีก {league})")
    } else {
        format!(
            "พร้อม! ได้ราคา {count} รายการ (ลีก {league}) — เปิดกระเป๋า / stash แล้วกด {} · \
             {} อ่านชื่อของบนจอ · {} ตั้งค่า{}{retry}",
            keys.icons.name,
            keys.toggle.name,
            keys.settings.name,
            failed_categories(&snapshot.failed),
        )
    };
    match switched_from {
        Some(old) => format!("ลีก {old} จบแล้ว → เปลี่ยนเป็น {league} ให้อัตโนมัติ · {text}"),
        None => text,
    }
}

fn failed_categories(failed: &[&str]) -> String {
    if failed.is_empty() {
        return String::new();
    }
    let shown = failed[..failed.len().min(3)].join(", ");
    let more = if failed.len() > 3 { "…" } else { "" };
    format!(" · ดึงไม่ได้ {} หมวด ({shown}{more}) ใช้ราคารอบก่อนถ้ามี", failed.len())
}

pub fn keys_taken(names: &[&str]) -> String {
    if names.is_empty() {
        return String::new();
    }
    let names = names.join(", ");
    format!("ปุ่มลัดถูกโปรแกรมอื่นใช้อยู่: {names} — เปิดไฟล์ Settings ในโฟลเดอร์โปรแกรม แล้วเปลี่ยนปุ่ม")
}

pub fn hidden(config: &AppConfig) -> String {
    format!("ซ่อนแล้ว ({}) — {} แสดงราคา", config.currency.name(), config.keys.toggle.name)
}

pub fn icons_hidden(config: &AppConfig) -> String {
    format!("ซ่อนแล้ว ({}) — {} จำรูปใหม่", config.currency.name(), config.keys.icons.name)
}

pub fn currency(config: &AppConfig) -> String {
    format!("หน่วยเงิน: {} — {} สลับ", config.currency.name(), config.keys.currency.name)
}

pub fn saved(config: &AppConfig) -> String {
    format!("บันทึกการตั้งค่าแล้ว ({})", config.currency.name())
}

pub fn loading_icons(done: usize, total: usize) -> String {
    format!("กำลังโหลดรูปไอคอน {done}/{total} (โหลดครั้งแรกครั้งเดียว)…")
}

pub fn copied(title: &str, config: &AppConfig) -> String {
    format!("Ctrl+C: {title} — {} ซ่อน", config.keys.toggle.name)
}

/// ก๊อปไอเทมจากเกมภาษาอื่น.
pub fn english_only(config: &AppConfig) -> String {
    format!("Ctrl+C ใช้ได้เฉพาะเกมภาษาอังกฤษ — เปิดกระเป๋า / stash แล้วกด {} แทน", config.keys.icons.name)
}

/// `read` = จำนวนบรรทัดที่อ่านได้ทั้งหมด แยก "อ่านไม่ออก" ออกจาก "อ่านออกแต่ของไม่มีราคา".
pub fn scanned(read: usize, priced: usize, rumours: usize, config: &AppConfig) -> String {
    let keys = &config.keys;
    if priced == 0 && rumours == 0 {
        let found = if read == 0 {
            "อ่านตัวหนังสือบนจอไม่ได้".to_owned()
        } else {
            format!("อ่านได้ {read} บรรทัด แต่ไม่เจอของที่มีราคา")
        };
        return format!(
            "{found} — กระเป๋า / stash กด {} แทน · {} เช็คว่าตั้งภาษาในเกมถูก",
            keys.icons.name, keys.settings.name
        );
    }
    let extra = if rumours > 0 { format!(" · ข่าวลือ {rumours}") } else { String::new() };
    format!(
        "เจอ {priced} ราคา ({}){extra} — {} ซ่อน{} · {} หน่วยเงิน",
        config.currency.name(),
        keys.toggle.name,
        hides_in(config),
        keys.currency.name
    )
}

/// เพิ่งรู้จากชื่อบนจอว่าเกมเป็นภาษาไทย.
pub fn thai_game(config: &AppConfig) -> String {
    format!("เจอชื่อของภาษาไทย ครั้งต่อไปจะอ่านแบบไทยเลย — {} เปลี่ยนภาษาในเกม", config.keys.settings.name)
}

pub fn recognized(items: usize, unsure: bool, missing: usize, config: &AppConfig) -> String {
    let hint = if unsure {
        " · + = อาจแพงกว่านี้ กด Ctrl+C ดูตัวจริง"
    } else {
        ""
    };
    format!(
        "จำได้ {items} ชิ้น (ราคาต่อชิ้น, {}){hint} — {} ซ่อน{} · {} หน่วยเงิน{}",
        config.currency.name(),
        config.keys.icons.name,
        hides_in(config),
        config.keys.currency.name,
        missing_icons(missing)
    )
}

/// จำรูปแล้วไม่ได้อะไรเลย. `layouts` = จำนวนตารางที่เจอ.
pub fn nothing_recognized(layouts: usize, missing: usize) -> String {
    let text = if layouts == 0 {
        "ไม่เจอตารางช่องของ — เปิดหน้าต่าง Ritual / กระเป๋า / stash แล้วกดใหม่"
    } else {
        "จำของในช่องไม่ได้เลย — เลื่อนเมาส์ออกจากไอเทมแล้วกดใหม่ หรือใช้ Ctrl+C"
    };
    text.to_owned() + &missing_icons(missing)
}

fn missing_icons(missing: usize) -> String {
    if missing == 0 {
        String::new()
    } else {
        format!(" · รูปไอคอนโหลดไม่ได้ {missing} รูป ราคาอาจไม่ครบ")
    }
}

fn hides_in(config: &AppConfig) -> String {
    if config.auto_hide == 0 {
        String::new()
    } else {
        format!(" (หายเองใน {} วิ)", config.auto_hide)
    }
}
