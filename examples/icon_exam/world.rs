//! ราคาและไอคอนที่ใช้สอบ. ราคาแช่ไว้ในเครื่อง ผลจะได้เทียบข้ามรอบได้.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use poe_price_check::client::fetch_prices;
use poe_price_check::icon_match::library::IconLibrary;
use poe_price_check::icon_scan::IconIndex;
use poe_price_check::icon_store::{IconStore, image_fetcher};
use poe_price_check::leagues::DEFAULT_LEAGUE;
use poe_price_check::models::{Currency, PriceEntry, PriceMap, PriceSnapshot, Rates};
use poe_price_check::repository::PriceRepository;
use poe_price_check::win::http::HttpClient;
use serde_json::{Value, json};

use crate::Outcome;

pub struct World {
    /// ที่เก็บของที่โหลดมา (ลบได้ ครั้งหน้าโหลดใหม่).
    pub folder: PathBuf,
    pub index: IconIndex,
    pub library: Arc<IconLibrary>,
    pub store: IconStore,
}

impl World {
    pub fn load() -> Outcome<Self> {
        let cache = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("ไม่มี LOCALAPPDATA")?)
            .join("poe-price-check-verify");
        let folder = cache.join("exam");
        fs::create_dir_all(&folder)?;
        let http = Arc::new(HttpClient::new()?);
        let index = IconIndex::new(&frozen_prices(&folder.join("prices.json"), &http)?);
        let mut store = IconStore::new(cache.join("icons"), image_fetcher(http));
        let icons = store.load(&index.icons, |done, total| eprintln!("โหลดไอคอน {done}/{total}"))?;
        if icons.missing > 0 {
            eprintln!("โหลดไอคอนไม่ได้ {} รูป ผลสอบจะต่ำกว่าจริง", icons.missing);
        }
        Ok(World { folder, index, library: icons.library, store })
    }

    /// ชื่อไอเทมชื่อแรกที่ใช้รูปนี้.
    pub fn name_of(&self, icon: &Arc<str>) -> String {
        let prices = self.index.prices_of(std::slice::from_ref(icon));
        prices.iter().map(|(name, _)| name.to_string()).min().unwrap_or_else(|| icon.to_string())
    }
}

/// ราคาที่แช่ไว้; ไม่มีไฟล์ = ดึงใหม่แล้วแช่.
fn frozen_prices(path: &Path, http: &Arc<HttpClient>) -> Outcome<PriceSnapshot> {
    if !path.exists() {
        let http = http.clone();
        let fetch = move |league: &str, category| fetch_prices(&http, league, category);
        let snapshot = PriceRepository::new(DEFAULT_LEAGUE, Box::new(fetch)).fetch().ok_or("ไม่ได้ราคา")?;
        if !snapshot.failed.is_empty() {
            return Err(format!("ดึงราคาไม่ครบ: {}", snapshot.failed.join(", ")).into());
        }
        let frozen = json!({"prices": to_json(&snapshot.prices), "variants": to_json(&snapshot.variants)});
        fs::write(path, frozen.to_string())?;
    }
    let frozen: Value = serde_json::from_str(&fs::read_to_string(path)?)?;
    Ok(PriceSnapshot::new(DEFAULT_LEAGUE, from_json(&frozen["prices"]), from_json(&frozen["variants"])))
}

fn to_json(prices: &PriceMap) -> Value {
    let row = |(key, entry): (&Arc<str>, &PriceEntry)| json!({"key": **key, "values": Currency::ALL.map(|unit| entry.value(unit)), "icon": entry.icon.as_deref()});
    prices.iter().map(row).collect()
}

fn from_json(rows: &Value) -> PriceMap {
    let mut prices = PriceMap::default();
    for row in rows.as_array().into_iter().flatten() {
        let value = |at: usize| row["values"][at].as_f64();
        let rates = Rates { divine: value(0), exalted: value(1), chaos: value(2) };
        let known = [rates.divine, rates.exalted, rates.chaos].iter().any(Option::is_some);
        let entry = PriceEntry { market: known.then_some(rates), icon: row["icon"].as_str().map(Arc::from) };
        prices.insert(row["key"].as_str().unwrap_or_default(), entry);
    }
    prices
}
