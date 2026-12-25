//! ใส่ไอคอน ชื่อ และเวอร์ชันลงใน .exe ให้ Windows แสดงบน Desktop, Task Manager และหน้า Properties.
//!
//! เขียนไฟล์ `.res` เอง: linker ของ MSVC รับได้ตรง ๆ จึงไม่ต้องเพิ่ม dependency หรือหา `rc.exe`.

use std::env;
use std::error::Error;
use std::fs;
use std::path::Path;

const ICON: &str = "img/app.ico";
const NAME: &str = "PoE Price Check";

/// ชนิดของ resource ตามเลขของ Windows.
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;

const NEUTRAL: u16 = 0;
const ENGLISH: u16 = 0x0409;
const UNICODE: u16 = 1200;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    let mut res = Vec::new();
    // ไฟล์ .res แบบ 32 บิตขึ้นต้นด้วยรายการว่างเสมอ
    push_resource(&mut res, 0, 0, NEUTRAL, &[]);
    push_icon(&mut res, &fs::read(ICON)?)?;
    push_resource(&mut res, RT_VERSION, 1, ENGLISH, &version_info(&env::var("CARGO_PKG_VERSION")?)?);

    let path = Path::new(&env::var("OUT_DIR")?).join("app.res");
    fs::write(&path, res)?;
    // examples ด้วย: ตัวลองแอปบนจอซ่อนจะได้เห็นไอคอนเดียวกับตัวแจก
    for target in ["bins", "examples"] {
        println!("cargo:rustc-link-arg-{target}={}", path.display());
    }
    Ok(())
}

fn push_resource(res: &mut Vec<u8>, kind: u16, id: u16, language: u16, data: &[u8]) {
    const HEADER_SIZE: u32 = 32;
    res.extend((data.len() as u32).to_le_bytes());
    res.extend(HEADER_SIZE.to_le_bytes());
    // 0xFFFF = ชนิดและชื่อเป็นตัวเลข ไม่ใช่ข้อความ
    for word in [0xFFFF, kind, 0xFFFF, id, 0, 0, 0, language, 0, 0, 0, 0] {
        res.extend(u16::to_le_bytes(word));
    }
    res.extend(data);
    align(res);
}

/// แยก .ico เป็นรูปละหนึ่ง resource กับสารบัญ (id 1) ที่ชี้ไปหาแต่ละรูป.
fn push_icon(res: &mut Vec<u8>, ico: &[u8]) -> Result<(), Box<dyn Error>> {
    const DIRECTORY: usize = 6;
    const ENTRY: usize = 16;
    let count = usize::from(u16::from_le_bytes([ico[4], ico[5]]));
    let mut group = ico[..DIRECTORY].to_vec();
    for (index, entry) in ico[DIRECTORY..].as_chunks::<ENTRY>().0.iter().take(count).enumerate() {
        let id = index as u16 + 1;
        let size = u32::from_le_bytes(entry[8..12].try_into()?) as usize;
        let start = u32::from_le_bytes(entry[12..16].try_into()?) as usize;
        push_resource(res, RT_ICON, id, NEUTRAL, &ico[start..start + size]);
        // สารบัญใน .exe เหมือนใน .ico แต่ชี้ด้วย id แทนตำแหน่งในไฟล์
        group.extend(&entry[..12]);
        group.extend(id.to_le_bytes());
    }
    push_resource(res, RT_GROUP_ICON, 1, NEUTRAL, &group);
    Ok(())
}

/// `VS_VERSIONINFO`: หัวข้อซ้อนกันเป็นชั้น.
fn version_info(version: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut parts = [0u16; 4];
    for (part, text) in parts.iter_mut().zip(version.split('.')) {
        *part = text.parse()?;
    }
    let [major, minor, patch, build] = parts.map(u32::from);
    let (high, low) = (major << 16 | minor, patch << 16 | build);
    // VS_FIXEDFILEINFO: ลายเซ็น, รุ่นของโครงสร้าง, เวอร์ชันไฟล์, เวอร์ชันโปรแกรม, mask, flags,
    // Windows NT 32 บิต, เป็นโปรแกรม, ชนิดย่อย, วันที่
    let fixed = [0xFEEF_04BD, 0x0001_0000, high, low, high, low, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0];
    let fixed: Vec<u8> = fixed.into_iter().flat_map(u32::to_le_bytes).collect();

    let texts = [
        ("FileDescription", NAME),
        ("FileVersion", version),
        ("ProductName", NAME),
        ("ProductVersion", version),
    ];
    let texts: Vec<Vec<u8>> = texts
        .iter()
        .map(|(key, value)| {
            let value = wide(value);
            block(key, true, (value.len() / 2) as u16, &value, &[])
        })
        .collect();
    let table = block(&format!("{ENGLISH:04X}{UNICODE:04X}"), true, 0, &[], &texts);
    let strings = block("StringFileInfo", true, 0, &[], &[table]);
    let language: Vec<u8> = [ENGLISH, UNICODE].into_iter().flat_map(u16::to_le_bytes).collect();
    let translation = block("Translation", false, language.len() as u16, &language, &[]);
    let languages = block("VarFileInfo", true, 0, &[], &[translation]);
    Ok(block("VS_VERSION_INFO", false, fixed.len() as u16, &fixed, &[strings, languages]))
}

/// หนึ่งหัวข้อ. `value_length` นับเป็นตัวอักษรถ้าเป็นข้อความ และเป็นไบต์ถ้าไม่ใช่.
fn block(key: &str, is_text: bool, value_length: u16, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0, 0];
    out.extend(value_length.to_le_bytes());
    out.extend(u16::from(is_text).to_le_bytes());
    out.extend(wide(key));
    align(&mut out);
    out.extend(value);
    for child in children {
        align(&mut out);
        out.extend(child);
    }
    let length = (out.len() as u16).to_le_bytes();
    out[..2].copy_from_slice(&length);
    out
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn align(bytes: &mut Vec<u8>) {
    bytes.resize(bytes.len().next_multiple_of(4), 0);
}
