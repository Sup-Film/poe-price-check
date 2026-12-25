//! จุดเริ่มของโปรแกรม: กันเปิดซ้อน, เปิด log, แล้วรัน [`App`].

#![windows_subsystem = "windows"]

use std::error::Error;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use poe_price_check::app::{App, Setup};
use poe_price_check::config::{AppConfig, config_path, data_dir};
use poe_price_check::win::desktop::{Desktop, UserDesktop, set_dpi_aware};
use poe_price_check::win::instance::{Instance, ask_running_app_for_settings};
use poe_price_check::win::shell;
use poe_price_check::win::{ocr, thai_ocr};
use poe_price_check::{log, log::write_to};

const ALREADY_RUNNING: &str = "PoE Price Check กำลังเปิดอยู่แล้ว\n\n\
    ปิดตัวเดิมก่อน แล้วค่อยเปิดใหม่ — กด Ctrl+Alt+Q หรือกด F8 เพื่อเข้าตั้งค่าแล้วปิดโปรแกรม";

/// ตัวเลือกตอนเปิดจาก command line.
#[derive(Debug, Default)]
struct Options {
    /// ลีกเฉพาะรอบนี้ ไม่บันทึกลง config.
    league: Option<String>,
    /// จับภาพ + OCR ครั้งเดียวแล้วออก เขียนผลลง selftest.txt.
    selftest: bool,
    settings: bool,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Self {
        let mut options = Options::default();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--league" => options.league = args.next(),
                "--selftest" => options.selftest = true,
                "--settings" => options.settings = true,
                other => {
                    options.league = other.strip_prefix("--league=").map(str::to_owned).or(options.league)
                }
            }
        }
        options
    }
}

fn main() -> ExitCode {
    let mut args = std::env::args();
    let program = args.next().unwrap_or_default();
    let options = Options::parse(args);
    set_dpi_aware();
    if options.selftest {
        return selftest();
    }

    // ต้องเช็คก่อนเปิด log ไม่งั้นตัวที่สองล้าง log ของตัวที่กำลังรันอยู่
    let Some(instance) = Instance::acquire() else {
        if !ask_running_app_for_settings() {
            shell::inform(ALREADY_RUNNING);
        }
        return ExitCode::SUCCESS;
    };
    let log_path = open_log("log.txt", Some("log.old.txt"));
    if let Err(error) = run(options, &program, &instance) {
        log!("เปิดไม่สำเร็จ: {error}");
        // ไม่มีหน้าต่าง console ถ้าไม่บอก ผู้ใช้จะเห็นแค่ "กดเปิดแล้วไม่มีอะไรขึ้น"
        shell::alert(&startup_failed(&*error, log_path.ok().as_deref()));
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run(options: Options, program: &str, instance: &Instance) -> Result<(), Box<dyn Error>> {
    let config = AppConfig::load(&config_path()?);
    log!("v{} league={}", env!("CARGO_PKG_VERSION"), options.league.as_ref().unwrap_or(&config.league));
    let setup = Setup {
        config,
        league: options.league,
        folder: data_dir()?,
        desktop: Arc::new(UserDesktop),
        open_settings: options.settings || is_settings_exe(program),
    };
    App::new(setup)?.run(instance.settings_requested());
    Ok(())
}

/// ชุดแจกมี .exe สองไฟล์ที่เป็นโปรแกรมเดียวกัน: ชื่อที่ขึ้นต้นด้วย "Settings" เปิดหน้าตั้งค่าให้ด้วย.
fn is_settings_exe(program: &str) -> bool {
    let name = Path::new(program).file_name().unwrap_or_default();
    name.to_string_lossy().to_lowercase().starts_with("settings")
}

/// เขียน log ลงไฟล์ใหม่. `keep_old_as` = เก็บของรอบก่อนไว้เป็นชื่อนี้ เผื่อเปิดใหม่หลังพัง.
fn open_log(name: &str, keep_old_as: Option<&str>) -> io::Result<PathBuf> {
    let folder = data_dir()?;
    let path = folder.join(name);
    if let Some(old) = keep_old_as {
        // ครั้งแรกยังไม่มีไฟล์ให้เก็บ
        let _ = fs::rename(&path, folder.join(old));
    }
    write_to(File::create(&path)?);
    std::panic::set_hook(Box::new(|panic| log!("{panic}")));
    Ok(path)
}

fn startup_failed(error: &dyn Error, log_path: Option<&Path>) -> String {
    let details = log_path.map_or(String::new(), |path| {
        format!("\n\nรายละเอียดอยู่ในไฟล์:\n{}\n\nส่งไฟล์นี้ให้ผู้พัฒนาได้เลย", path.display())
    });
    format!("PoE Price Check เปิดไม่สำเร็จ: {error}{details}")
}

fn selftest() -> ExitCode {
    // เขียนไฟล์ไม่ได้ยังดูผลจากรหัสที่ออกได้
    let _ = open_log("selftest.txt", None);
    let screen = UserDesktop.capture(UserDesktop.monitor()).map_err(|error| error.to_string());
    // ตัวอ่านไทยต้องใช้ Windows รุ่นใหม่พอ ใช้ไม่ได้ก็ยังใช้กับเกมภาษาอังกฤษได้
    match screen.as_ref().map_err(String::clone).and_then(thai_ocr::read_lines) {
        Ok(lines) => log!("ตัวอ่านไทย: อ่านได้ {} บรรทัด", lines.len()),
        Err(error) => log!("ตัวอ่านไทย: ใช้ไม่ได้ ({error})"),
    }
    match screen.and_then(|screen| ocr::read_lines(&screen)) {
        Ok(lines) => {
            log!("SELFTEST OK: OCR อ่านได้ {} บรรทัด", lines.len());
            ExitCode::SUCCESS
        }
        Err(error) => {
            log!("SELFTEST FAIL: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_exe_should_be_known_by_its_name() {
        assert!(is_settings_exe(r"C:\Games\Settings - PoE Price Check.exe"));
        assert!(!is_settings_exe(r"C:\Settings\PoE Price Check.exe"));
    }

    #[test]
    fn options_should_accept_both_league_forms() {
        let league = |args: &[&str]| Options::parse(args.iter().map(|arg| arg.to_string())).league;
        assert_eq!(league(&["--league", "Standard"]).as_deref(), Some("Standard"));
        assert_eq!(league(&["--league=HC Standard", "--settings"]).as_deref(), Some("HC Standard"));
    }
}
