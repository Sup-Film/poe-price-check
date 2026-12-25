//! ราคาชุดหนึ่งมาจากลีกเดียวเสมอ และหมวดที่ดึงพลาดไม่ทำให้ราคาที่มีอยู่หาย.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, PoisonError, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use poe_price_check::models::{Currency, PriceEntry, PriceMap, PriceSnapshot, Rates};
use poe_price_check::ninja::CATEGORIES;
use poe_price_check::price_cache::{MAX_AGE, load};
use poe_price_check::repository::{Pace, PriceRepository};

/// ราคาของแต่ละหมวดที่เว็บจำลองตอบ. หมวดที่ไม่ได้ใส่ = ตอบกลับมาว่างเปล่า.
type Site = Arc<Mutex<Vec<(&'static str, Result<PriceMap, String>)>>>;

fn price(divine: f64) -> PriceEntry {
    let rates = Rates { divine: Some(divine), exalted: None, chaos: None };
    PriceEntry { market: Some(rates), icon: None }
}

fn prices(items: &[(&str, f64)]) -> Result<PriceMap, String> {
    let mut prices = PriceMap::default();
    for (name, divine) in items {
        prices.insert(name, price(*divine));
    }
    Ok(prices)
}

fn set(site: &Site, category: &'static str, answer: Result<PriceMap, String>) {
    let mut site = site.lock().unwrap_or_else(PoisonError::into_inner);
    site.retain(|(name, _)| *name != category);
    site.push((category, answer));
}

fn repository(site: &Site) -> PriceRepository {
    let site = site.clone();
    PriceRepository::new(
        "Old",
        Box::new(move |_, category| {
            let site = site.lock().unwrap_or_else(PoisonError::into_inner);
            let answer = site.iter().find(|(name, _)| *name == category.name);
            answer.map_or_else(|| Ok(PriceMap::default()), |(_, answer)| answer.clone())
        }),
    )
}

fn divine(repository: &PriceRepository, name: &str) -> Option<f64> {
    repository.snapshot().prices.get(name)?.value(Currency::Divine)
}

#[test]
fn earlier_category_should_win_a_shared_name() {
    let site = Site::default();
    set(&site, "UniqueTablets", prices(&[("shared", 99.0), ("only unique", 2.0)]));
    set(&site, "Fragments", prices(&[("shared", 1.0)]));
    let repository = repository(&site);
    repository.fetch();
    assert_eq!((divine(&repository, "shared"), divine(&repository, "only unique")), (Some(1.0), Some(2.0)));
}

#[test]
fn failed_or_suddenly_empty_category_should_keep_its_last_prices() {
    for broken in [Err("HTTP 503".to_owned()), prices(&[])] {
        let site = Site::default();
        set(&site, "Currency", prices(&[("divine orb", 1.0)]));
        let repository = repository(&site);
        repository.fetch();
        set(&site, "Currency", broken);
        repository.fetch();
        assert_eq!(repository.snapshot().failed, ["Currency"]);
        assert_eq!(divine(&repository, "divine orb"), Some(1.0));
    }
}

#[test]
fn changing_league_should_drop_old_prices_at_once() {
    let site = Site::default();
    set(&site, "Currency", prices(&[("divine orb", 1.0)]));
    let repository = repository(&site);
    repository.fetch();
    repository.set_league("New");
    let snapshot = repository.snapshot();
    assert_eq!((snapshot.league.as_str(), snapshot.item_count(), snapshot.fetched_at), ("New", 0, None));
}

/// ไฟล์ราคาของเทสต์หนึ่งตัว ลบของรอบก่อนทิ้ง.
fn cache_file(test: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("ppc-cache-{}-{test}.json", std::process::id()));
    let _ = fs::remove_file(&path);
    path
}

fn contents(snapshot: &PriceSnapshot) -> [Vec<(String, PriceEntry)>; 2] {
    [&snapshot.prices, &snapshot.variants]
        .map(|map| map.iter().map(|(key, entry)| (key.to_string(), entry.clone())).collect())
}

#[test]
fn prices_from_disk_should_be_identical_to_the_saved_ones() {
    let path = cache_file("round-trip");
    let site = Site::default();
    // ลำดับไม่เรียงตามตัวอักษร, ไม่มีการซื้อขาย, อัตราขาดบางสกุล, ทศนิยมที่ปัดง่าย, key แยกตามฐาน
    let odd = Rates { divine: Some(0.1 + 0.2), exalted: None, chaos: Some(1.0 / 3.0 * 1e-7) };
    let mut currency = PriceMap::default();
    currency.insert("zeta \"orb\"", PriceEntry { market: Some(odd), icon: Some("https://x/a.png".into()) });
    currency.insert("alpha", PriceEntry { market: None, icon: None });
    currency.insert("belt|sash|corrupted", price(7.0));
    set(&site, "Currency", Ok(currency));
    set(&site, "Runes", prices(&[("rune", 2.0), ("alpha", 9.0)]));
    let saved = repository(&site).with_cache(path.clone()).fetch().unwrap();

    let restored = repository(&Site::default()).with_cache(path).restore().unwrap();
    assert_eq!(contents(&restored), contents(&saved));
    assert_eq!(restored.keys_by_length, saved.keys_by_length);
    assert!(restored.from_disk.is_some());
}

#[test]
fn unusable_cache_files_should_be_ignored() {
    let path = cache_file("unusable");
    let site = Site::default();
    set(&site, "Currency", prices(&[("divine orb", 1.0)]));
    repository(&site).with_cache(path.clone()).fetch();
    let good = fs::read(&path).unwrap();
    let now = SystemTime::now();

    assert!(load(&path, "Old", now).is_some());
    assert!(load(&path, "Other", now).is_none(), "ลีกอื่น");
    assert!(load(&path, "Old", now + MAX_AGE + Duration::from_secs(60)).is_none(), "เก่าเกิน");
    assert!(load(&path, "Old", now - Duration::from_secs(3600)).is_none(), "นาฬิกาถอยหลัง");
    let foreign: [&[u8]; 4] = [b"", b"<html>", b"[[[", br#"{"version":1,"league":"Old"}"#];
    for broken in foreign.into_iter().chain([&good[..good.len() / 2]]) {
        fs::write(&path, broken).unwrap();
        assert!(load(&path, "Old", now).is_none(), "{}", String::from_utf8_lossy(broken));
    }
}

#[test]
fn disk_prices_should_stay_old_and_be_retried_until_fetched_again() {
    let path = cache_file("age");
    let hour = Duration::from_secs(3600);
    let at = (SystemTime::now() - 23 * hour).duration_since(UNIX_EPOCH).unwrap().as_secs();
    let category = |name: &str| format!(r#"{{"at":{at},"items":[["{name}",null,1,null,null]]}}"#);
    let (currency, runes) = (category("divine orb"), category("rune"));
    let file =
        format!(r#"{{"version":1,"league":"Old","categories":{{"Currency":{currency},"Runes":{runes}}}}}"#);
    fs::write(&path, file).unwrap();
    let site = Site::default();
    let repository = repository(&site).with_cache(path.clone());
    repository.restore().unwrap();

    set(&site, "Currency", Err("offline".to_owned()));
    set(&site, "Runes", prices(&[("rune", 2.0)]));
    repository.fetch();
    assert_eq!(divine(&repository, "divine orb"), Some(1.0));
    assert!(repository.snapshot().from_disk.is_some());
    // บันทึกรอบใหม่ต้องไม่ทำให้หมวดที่ดึงพลาดดูใหม่ขึ้น
    let later = load(&path, "Old", SystemTime::now() + 2 * hour).unwrap();
    assert!(later.contains_key("Runes") && !later.contains_key("Currency"));

    // หมวดที่พลาดยังรอลองใหม่ และพอได้ราคาก็ถูกเขียนลงดิสก์
    assert!(repository.will_retry());
    set(&site, "Currency", prices(&[("divine orb", 3.0)]));
    repository.retry();
    assert_eq!(repository.snapshot().from_disk, None);
    let saved = load(&path, "Old", SystemTime::now() + 2 * hour).unwrap();
    assert!(saved.contains_key("Currency"));
}

#[test]
fn failed_first_fetch_should_leave_disk_prices_old_and_retried() {
    let path = cache_file("offline");
    let site = Site::default();
    set(&site, "Currency", prices(&[("divine orb", 1.0)]));
    repository(&site).with_cache(path.clone()).fetch();
    let offline: Site = Site::default();
    for category in CATEGORIES {
        set(&offline, category.name, Err("offline".to_owned()));
    }
    let repository = repository(&offline).with_cache(path);
    let restored = repository.restore().unwrap();
    repository.fetch();
    let snapshot = repository.snapshot();
    assert_eq!((snapshot.from_disk, snapshot.fetched_at), (restored.from_disk, restored.fetched_at));
    assert_eq!((snapshot.failed.len(), repository.will_retry()), (CATEGORIES.len(), true));
}

#[test]
fn disk_prices_should_not_replace_fetched_ones() {
    let path = cache_file("late-restore");
    let site = Site::default();
    set(&site, "Currency", prices(&[("divine orb", 1.0)]));
    repository(&site).with_cache(path.clone()).fetch();
    set(&site, "Currency", prices(&[("divine orb", 2.0)]));
    let repository = repository(&site).with_cache(path);
    repository.fetch();
    assert!(repository.restore().is_none());
    assert_eq!(divine(&repository, "divine orb"), Some(2.0));
}

#[test]
fn late_prices_of_the_old_league_should_be_thrown_away() {
    // การดึงของลีกเก่าทุกหมวดเริ่มแล้วรอ จนกว่าลีกใหม่จะดึงเสร็จ
    let gate = Arc::new(Barrier::new(2));
    let held = gate.clone();
    let repository = Arc::new(PriceRepository::new(
        "Old",
        Box::new(move |league, category| {
            if league == "Old" && category.name == "Currency" {
                held.wait();
                held.wait();
            }
            prices(&[("divine orb", if league == "Old" { 1.0 } else { 2.0 })])
        }),
    ));
    let late = std::thread::spawn({
        let repository = repository.clone();
        move || repository.fetch().is_none()
    });
    gate.wait();
    repository.set_league("New");
    repository.fetch();
    gate.wait();
    assert_eq!(late.join().ok(), Some(true), "ผลของลีกเก่าต้องถูกทิ้ง");
    assert_eq!(divine(&repository, "divine orb"), Some(2.0));
}

/// จังหวะสั้นสำหรับเทสต์: ไม่มีรอบ 30 นาทีมาแทรก และลองใหม่ทุก 5 ms.
const FAST: Pace =
    Pace { refresh_every: Duration::from_secs(3600), retry_after: [Duration::from_millis(5); 4] };
/// รอเผื่อเครื่องช้า: เทสต์ที่ผ่านไม่ได้รอนานเท่านี้.
const PATIENCE: Duration = Duration::from_secs(20);

#[test]
fn retry_should_ask_only_for_categories_worth_asking_again() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    let repository = Arc::new(PriceRepository::new(
        "Old",
        Box::new(move |_, category| {
            let mut asked = log.lock().unwrap_or_else(PoisonError::into_inner);
            let before = asked.iter().filter(|name| **name == category.name).count();
            asked.push(category.name);
            match category.name {
                "Currency" if before < 2 => Err("ต่อเน็ตไม่ได้".to_owned()),
                "Runes" => Err("HTTP 404".to_owned()),
                _ => prices(&[(category.name, 1.0)]),
            }
        }),
    ));
    repository.fetch();
    let (changed, changes) = mpsc::channel();
    repository.start_auto_refresh(
        FAST,
        || true,
        move || {
            let _ = changed.send(());
        },
    );
    changes.recv_timeout(PATIENCE).expect("หมวดที่พลาดต้องถูกดึงใหม่จนได้");
    assert!(!repository.will_retry());
    assert_eq!(repository.snapshot().failed, ["Runes"]);
    assert_eq!(divine(&repository, "Currency"), Some(1.0));
    let asked = asked.lock().unwrap_or_else(PoisonError::into_inner);
    let count = |wanted: &str| asked.iter().filter(|name| **name == wanted).count();
    assert_eq!((count("Currency"), count("Runes"), count("Idols")), (3, 1, 1));
}

#[test]
fn rate_limit_should_stop_every_retry() {
    let repository = PriceRepository::new(
        "Old",
        Box::new(|_, category| match category.name {
            "Currency" => Err("HTTP 429".to_owned()),
            "Runes" => Err("HTTP 503".to_owned()),
            _ => prices(&[]),
        }),
    );
    repository.fetch();
    assert!(!repository.will_retry());
}

#[test]
fn retry_of_the_old_league_should_be_thrown_away() {
    // การลองใหม่ของลีกเก่าเริ่มแล้วรอ จนกว่าจะเปลี่ยนลีกเสร็จ
    let gate = Arc::new(Barrier::new(2));
    let (held, calls) = (gate.clone(), AtomicUsize::new(0));
    let repository = Arc::new(PriceRepository::new(
        "Old",
        Box::new(move |_, category| {
            if category.name != "Currency" {
                return prices(&[]);
            }
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                return Err("ต่อเน็ตไม่ได้".to_owned());
            }
            held.wait();
            held.wait();
            prices(&[("divine orb", 1.0)])
        }),
    ));
    repository.fetch();
    let retrying = std::thread::spawn({
        let repository = repository.clone();
        move || repository.retry()
    });
    gate.wait();
    repository.set_league("New");
    gate.wait();
    assert!(retrying.join().is_ok());
    let snapshot = repository.snapshot();
    assert_eq!((snapshot.league.as_str(), snapshot.item_count()), ("New", 0));
}
