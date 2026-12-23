//! กฎของโปรเจกต์ที่บังคับด้วยเทสต์.
//!
//! ถ้าเทสต์ในไฟล์นี้พัง อ่านข้อความแล้วแก้ "โค้ด" ให้เข้ากฎ อย่าแก้กฎให้ผ่าน
//! เว้นแต่ผู้ใช้อนุมัติให้เปลี่ยนกฎนั้นเอง.

use std::error::Error;
use std::fs;
use std::path::Path;

use poe_price_check::config::AppConfig;
use poe_price_check::leagues::DEFAULT_LEAGUE;
use poe_price_check::ninja::CATEGORIES;
use poe_price_check::win::http::Host;

type Outcome = Result<(), Box<dyn Error>>;

/// ที่เดียวที่เรียก Windows ตรง ๆ ได้.
const WINDOWS_LAYER: &str = "win/";
/// ลิงก์ที่โปรแกรมไม่ได้ดึงข้อมูล: อยู่ใน User-Agent / Referer หรือเปิดเบราว์เซอร์เมื่อผู้ใช้คลิกเอง.
const LINK_HOSTS: [&str; 2] = ["github.com", "www.youtube.com"];
const FORBIDDEN: [(&str, &[&str]); 5] = [
    ("ส่งปุ่มหรือเมาส์เข้าเกม", &["SendInput", "keybd_event", "mouse_event", "SetCursorPos"]),
    (
        "แตะโปรเซสหรือหน่วยความจำของเกม",
        &["ReadProcessMemory", "WriteProcessMemory", "OpenProcess", "CreateRemoteThread", "SetWindowsHookEx"],
    ),
    ("เขียน clipboard", &["SetClipboardData", "EmptyClipboard"]),
    ("รันโปรแกรมหรือโค้ดอื่น", &["Command::new", "CreateProcess", "LoadLibrary", "WinExec"]),
    ("ส่งข้อมูลบัญชี", &["POESESSID", "Cookie:"]),
];

/// (path ใน src/, เนื้อไฟล์โดยไม่รวมคอมเมนต์).
fn sources() -> Result<Vec<(String, String)>, Box<dyn Error>> {
    fn collect(folder: &Path, root: &Path, found: &mut Vec<(String, String)>) -> Result<(), Box<dyn Error>> {
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            if path.is_dir() {
                collect(&path, root, found)?;
            } else {
                let code: Vec<String> = fs::read_to_string(&path)?
                    .lines()
                    .filter(|line| !line.trim_start().starts_with("//"))
                    .map(str::to_owned)
                    .collect();
                let name = path.strip_prefix(root)?.to_string_lossy().replace('\\', "/");
                found.push((name, code.join("\n")));
            }
        }
        Ok(())
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    collect(&root, &root, &mut found)?;
    Ok(found)
}

#[test]
fn unsafe_code_should_stay_in_the_windows_layer() -> Outcome {
    for (path, code) in sources()? {
        let is_windows = path.starts_with(WINDOWS_LAYER);
        assert!(is_windows || !code.contains("unsafe "), "{path}: ย้ายโค้ด unsafe ไป src/{WINDOWS_LAYER}");
    }
    Ok(())
}

#[test]
fn program_should_only_read_the_screen() -> Outcome {
    for (path, code) in sources()? {
        for (reason, names) in FORBIDDEN {
            for name in names {
                assert!(!code.contains(name), "{path}: '{name}' ขัดกับ SECURITY.md ({reason})");
            }
        }
    }
    Ok(())
}

#[test]
fn only_approved_hosts_should_be_reachable() -> Outcome {
    let known = [Host::PoeNinja, Host::PoeNinjaImages, Host::GggImages, Host::GggTrade].map(Host::name);
    assert_eq!(known, ["poe.ninja", "assets.poe.ninja", "web.poecdn.com", "www.pathofexile.com"]);
    for (path, code) in sources()? {
        // เทสต์ในไฟล์ใช้ลิงก์ปลอมเพื่อดูว่าถูกปฏิเสธ
        let code = code.split("#[cfg(test)]").next().unwrap_or_default();
        assert!(!code.contains("http://"), "{path}: ใช้ HTTPS เท่านั้น");
        for link in code.split("https://").skip(1) {
            let host: String =
                link.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')).collect();
            let approved = host.is_empty() || known.contains(&&*host) || LINK_HOSTS.contains(&&*host);
            assert!(approved, "{path}: host ใหม่ '{host}' ต้องให้ผู้ใช้อนุมัติก่อน และอัปเดต SECURITY.md");
        }
    }
    Ok(())
}

#[test]
fn network_code_should_live_in_one_file() -> Outcome {
    for (path, code) in sources()? {
        let networked = ["WinHttp", "std::net", "WinSock", "WinInet"].iter().any(|name| code.contains(name));
        assert!(!networked || path == "win/http.rs", "{path}: ต่อเน็ตได้เฉพาะผ่าน win/http.rs");
    }
    Ok(())
}

#[test]
fn redirects_and_cookies_should_stay_off() -> Outcome {
    let http = sources()?.into_iter().find(|(path, _)| path == "win/http.rs").map(|(_, code)| code);
    let http = http.ok_or("ไม่เจอ win/http.rs")?;
    for option in ["WINHTTP_OPTION_REDIRECT_POLICY_NEVER)?", "WINHTTP_DISABLE_COOKIES |"] {
        assert!(http.contains(option), "win/http.rs: ขาด {option} (ดู SECURITY.md)");
    }
    Ok(())
}

#[test]
fn overlay_should_never_block_the_game() -> Outcome {
    let overlay = sources()?.into_iter().find(|(path, _)| path == "win/overlay.rs").map(|(_, code)| code);
    let overlay = overlay.ok_or("ไม่เจอ win/overlay.rs")?;
    let style = overlay.split("ex_style:").nth(1).and_then(|rest| rest.split("area").next()).unwrap_or("");
    assert!(style.contains("WS_EX_TRANSPARENT"), "overlay จะบังคลิกเข้าเกม (SECURITY.md)");
    assert!(style.contains("WS_EX_NOACTIVATE"), "overlay จะแย่งโฟกัสจากเกม (SECURITY.md)");
    Ok(())
}

#[test]
fn trade_lookup_should_be_opt_in() {
    assert!(!AppConfig::default().trade_enabled, "ถามราคาเทรด GGG ต้องปิดเป็นค่าเริ่มต้น");
}

#[test]
fn categories_with_generic_names_should_stay_out() {
    assert!(
        CATEGORIES.iter().all(|category| category.name != "PrecursorTablets"),
        "PrecursorTablets ชื่อเป็นแค่ฐาน ('Expedition Tablet') ทำให้ป้ายเมนู 'Expedition' ได้ราคาผิด"
    );
}

#[test]
fn default_league_should_be_written_once() -> Outcome {
    let mut places = sources()?;
    places.retain(|(_, code)| code.contains(DEFAULT_LEAGUE));
    let places: Vec<String> = places.into_iter().map(|(path, _)| path).collect();
    assert_eq!(places, ["leagues.rs"], "ใช้ leagues::DEFAULT_LEAGUE แทนการพิมพ์ชื่อลีกซ้ำ");
    Ok(())
}

#[test]
fn dependencies_should_stay_minimal() -> Outcome {
    let manifest = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))?;
    let section = manifest.split("[dependencies]").nth(1).and_then(|rest| rest.split("[lints").next());
    let mut names: Vec<&str> = section
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            line.strip_prefix("[dependencies.")
                .map(|name| name.trim_end_matches(']'))
                .or_else(|| line.split_once(" = {").map(|(name, _)| name))
        })
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["serde_json", "windows"], "เพิ่ม dependency ต้องให้ผู้ใช้อนุมัติก่อน");
    Ok(())
}
