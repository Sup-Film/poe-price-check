//! ค่าตั้งค่า เก็บเป็น JSON ที่ `%LOCALAPPDATA%\PoePriceHelper\config.json` (ไฟล์เดียวกับเวอร์ชัน Python).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::keys::Key;
use crate::leagues::DEFAULT_LEAGUE;
use crate::log;
use crate::models::Currency;

const APP_NAME: &str = "PoePriceHelper";
/// วินาทีให้เลือกในช่อง "ราคาหายเอง"; 0 = ไม่หายเอง.
pub const AUTO_HIDE_CHOICES: [u32; 5] = [0, 10, 20, 30, 60];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyBindings {
    pub toggle: Key,
    pub currency: Key,
    pub icons: Key,
    pub settings: Key,
}

impl KeyBindings {
    pub fn has_duplicates(&self) -> bool {
        let keys = [self.toggle, self.currency, self.icons, self.settings];
        keys.iter().enumerate().any(|(i, key)| keys[..i].contains(key))
    }
}

/// ภาษาที่ผู้ใช้ตั้งไว้ในเกม: กำหนดว่า F9 ใช้ตัวอ่านหนังสือตัวไหน.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameLanguage {
    /// ยังไม่รู้: ดูจากชื่อของที่อ่านเจอ แล้วเปลี่ยนเป็นภาษานั้นให้เอง.
    Auto,
    English,
    Thai,
}

impl GameLanguage {
    pub const ALL: [GameLanguage; 3] = [GameLanguage::Auto, GameLanguage::English, GameLanguage::Thai];

    fn name(self) -> &'static str {
        match self {
            GameLanguage::Auto => "auto",
            GameLanguage::English => "english",
            GameLanguage::Thai => "thai",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|language| language.name() == name)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppConfig {
    pub league: String,
    pub currency: Currency,
    pub game_language: GameLanguage,
    /// เขียนบรรทัด OCR ที่ไม่ใช่ไอเทมลง last_scan.txt ด้วยไหม (อาจติดแชตบนจอ แก้ใน JSON เอง).
    pub show_unmatched: bool,
    /// ความทึบของ overlay (255 = ทึบ).
    pub window_alpha: u8,
    pub keys: KeyBindings,
    /// ราคาจาก F9/F7 หายเองกี่วินาที; 0 = ค้างจนกดปุ่มซ้ำ.
    pub auto_hide: u32,
    pub clipboard_mode: bool,
    /// ถามราคาเทรดจาก pathofexile.com: ต่อเน็ตเพิ่มอีกที่ จึงปิดไว้จนผู้ใช้เปิดเอง.
    pub trade_enabled: bool,
}

/// การแก้ค่าหนึ่งครั้ง.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigEdit {
    pub before: AppConfig,
    pub after: AppConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        AppConfig {
            league: DEFAULT_LEAGUE.to_owned(),
            currency: Currency::Divine,
            game_language: GameLanguage::Auto,
            show_unmatched: false,
            window_alpha: 190,
            keys: KeyBindings { toggle: Key::F9, currency: Key::F6, icons: Key::F7, settings: Key::F8 },
            auto_hide: 30,
            clipboard_mode: true,
            trade_enabled: false,
        }
    }
}

impl AppConfig {
    /// ใช้เฉพาะค่าที่ผู้ใช้แก้: ค่าอื่นอาจเปลี่ยนไปแล้วระหว่างที่หน้าตั้งค่าเปิดอยู่.
    pub fn apply(&mut self, ConfigEdit { before, after }: ConfigEdit) {
        fn change<T: PartialEq>(current: &mut T, before: T, after: T) {
            if before != after {
                *current = after;
            }
        }
        change(&mut self.league, before.league, after.league);
        change(&mut self.currency, before.currency, after.currency);
        change(&mut self.game_language, before.game_language, after.game_language);
        change(&mut self.window_alpha, before.window_alpha, after.window_alpha);
        change(&mut self.keys, before.keys, after.keys);
        change(&mut self.auto_hide, before.auto_hide, after.auto_hide);
        change(&mut self.clipboard_mode, before.clipboard_mode, after.clipboard_mode);
        change(&mut self.trade_enabled, before.trade_enabled, after.trade_enabled);
    }

    /// ช่องที่ไม่มีหรือผิดชนิดใช้ค่าเริ่มต้นเฉพาะช่องนั้น.
    fn from_json(data: &Map<String, Value>) -> Self {
        let default = AppConfig::default();
        let text = |field: &str| data.get(field).and_then(Value::as_str).filter(|text| !text.is_empty());
        let flag = |field: &str, or: bool| data.get(field).and_then(Value::as_bool).unwrap_or(or);
        let number = |field: &str| data.get(field).and_then(Value::as_i64);
        let key = |field: &str, or: Key| text(field).and_then(Key::parse).unwrap_or(or);

        let mut keys = KeyBindings {
            toggle: key("toggle_key", default.keys.toggle),
            currency: key("currency_key", default.keys.currency),
            icons: key("icon_key", default.keys.icons),
            settings: key("settings_key", default.keys.settings),
        };
        // ผู้ใช้เดิมอาจตั้ง F7 เป็นปุ่มอื่นไว้ก่อนมีโหมดจำรูป จึงย้ายปุ่มจำรูปไปปุ่มที่ว่าง
        let used = [keys.toggle, keys.currency, keys.settings];
        if used.contains(&keys.icons) {
            let free = [Key::F7, Key::F10, Key::F11, Key::F12].into_iter().find(|key| !used.contains(key));
            keys.icons = free.unwrap_or(keys.icons);
        }
        AppConfig {
            league: text("league").map_or(default.league, str::to_owned),
            currency: text("currency").and_then(Currency::parse).unwrap_or(default.currency),
            game_language: text("game_language")
                .and_then(GameLanguage::parse)
                .unwrap_or(default.game_language),
            show_unmatched: flag("show_unmatched", default.show_unmatched),
            window_alpha: number("window_alpha").map_or(default.window_alpha, |n| n.clamp(20, 255) as u8),
            keys,
            auto_hide: number("auto_hide").map_or(default.auto_hide, |n| n.clamp(0, 86_400) as u32),
            clipboard_mode: flag("clipboard_mode", default.clipboard_mode),
            trade_enabled: flag("trade_enabled", default.trade_enabled),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "league": self.league,
            "currency": self.currency.name(),
            "game_language": self.game_language.name(),
            "show_unmatched": self.show_unmatched,
            "window_alpha": self.window_alpha,
            "toggle_key": self.keys.toggle.name,
            "currency_key": self.keys.currency.name,
            "icon_key": self.keys.icons.name,
            "settings_key": self.keys.settings.name,
            "auto_hide": self.auto_hide,
            "clipboard_mode": self.clipboard_mode,
            "trade_enabled": self.trade_enabled,
        })
    }

    /// ไฟล์เสียถูกย้ายไปเป็น `.bad` ให้ผู้ใช้กู้เอง แล้วใช้ค่าเริ่มต้น.
    pub fn load(path: &Path) -> Self {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    log!("[config] อ่านไม่ได้ ใช้ค่าเริ่มต้น: {error}");
                }
                return Self::default();
            }
        };
        match serde_json::from_slice::<Map<String, Value>>(&bytes) {
            Ok(data) => Self::from_json(&data),
            Err(error) => {
                let bad = with_suffix(path, ".bad");
                log!("[config] ไฟล์เสีย ย้ายไป {} แล้วใช้ค่าเริ่มต้น: {error}", bad.display());
                if let Err(error) = fs::rename(path, &bad) {
                    log!("[config] ย้ายไฟล์เสียไม่ได้: {error}");
                }
                Self::default()
            }
        }
    }

    /// เขียนไฟล์ชั่วคราวให้เสร็จก่อนค่อยสลับ ดิสก์เต็มหรือไฟดับกลางทาง ไฟล์เดิมยังอยู่ครบ.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let temp = with_suffix(path, ".tmp");
        fs::write(&temp, serde_json::to_string_pretty(&self.to_json())?)?;
        fs::rename(&temp, path)
    }
}

/// โฟลเดอร์ข้อมูลของโปรแกรม (สร้างให้ถ้ายังไม่มี).
pub fn data_dir() -> io::Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("USERPROFILE"));
    let path = PathBuf::from(base.unwrap_or_default()).join(APP_NAME);
    fs::create_dir_all(&path)?;
    Ok(path)
}

pub fn config_path() -> io::Result<PathBuf> {
    Ok(data_dir()?.join("config.json"))
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from_text(text: &str) -> AppConfig {
        AppConfig::from_json(&serde_json::from_str(text).unwrap())
    }

    #[test]
    fn config_should_survive_a_round_trip() {
        let config = AppConfig {
            league: "HC ลีก".into(),
            game_language: GameLanguage::Thai,
            auto_hide: 0,
            trade_enabled: true,
            ..Default::default()
        };
        assert_eq!(from_text(&config.to_json().to_string()), config);
    }

    #[test]
    fn config_should_keep_good_fields_when_others_are_broken() {
        let config =
            from_text(r#"{"league": 5, "currency": "chaos", "window_alpha": 9999, "toggle_key": "Q"}"#);
        let expected = AppConfig { currency: Currency::Chaos, window_alpha: 255, ..Default::default() };
        assert_eq!(config, expected);
    }

    #[test]
    fn icon_key_should_move_when_f7_is_already_used() {
        assert_eq!(from_text(r#"{"toggle_key": "F7"}"#).keys.icons, Key::F10);
    }

    #[test]
    fn edit_should_not_undo_changes_made_while_the_window_was_open() {
        let before = AppConfig::default();
        let after = AppConfig { auto_hide: 60, ..before.clone() };
        let mut current = AppConfig { currency: Currency::Chaos, ..before.clone() };
        current.apply(ConfigEdit { before, after });
        assert_eq!((current.currency, current.auto_hide), (Currency::Chaos, 60));
    }
}
