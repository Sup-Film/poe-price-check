//! log ของโปรแกรม. ไฟล์ .exe ไม่มี console จึงเขียนลงไฟล์; เขียนไม่ได้ (ดิสก์เต็ม) ก็ไม่ล้มงานที่ทำอยู่.

use std::fmt::Arguments;
use std::fs::File;
use std::io::Write;
use std::sync::OnceLock;

static FILE: OnceLock<File> = OnceLock::new();

/// ตั้งแต่นี้ไปเขียน log ลงไฟล์นี้แทน console.
pub fn write_to(file: File) {
    // ตั้งซ้ำ = ใช้ไฟล์แรกต่อ
    let _ = FILE.set(file);
}

pub fn write(line: Arguments) {
    let _ = match FILE.get() {
        Some(mut file) => writeln!(file, "{line}"),
        None => writeln!(std::io::stderr(), "{line}"),
    };
}

/// เขียน log หนึ่งบรรทัด รูปแบบเดียวกับ `println!`.
#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => { $crate::log::write(format_args!($($arg)*)) };
}
