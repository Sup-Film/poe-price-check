//! ราคาชุดหนึ่งมาจากลีกเดียวเสมอ และหมวดที่ดึงพลาดไม่ทำให้ราคาที่มีอยู่หาย.

use std::sync::{Arc, Barrier, Mutex, PoisonError};

use poe_price_check::models::{Currency, PriceEntry, PriceMap, Rates};
use poe_price_check::repository::PriceRepository;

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
