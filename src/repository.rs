//! ราคาในหน่วยความจำ + ดึงใหม่เป็นรอบ.
//!
//! ราคาทั้งชุดเป็นของลีกเดียวเสมอ: เปลี่ยนลีก = ล้างราคาทันที และผลดึงของลีกเก่าที่มาช้าถูกทิ้ง.
//! หมวดที่ดึงพลาดใช้ราคารอบก่อนของหมวดนั้นต่อ.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use crate::log;
use crate::models::{PriceMap, PriceSnapshot};
use crate::ninja::{CATEGORIES, Category, VARIANT_SEP};

const REFRESH_EVERY: Duration = Duration::from_secs(30 * 60);

/// ดึงราคาหนึ่งหมวดของลีกหนึ่ง.
pub type FetchCategory = dyn Fn(&str, Category) -> Result<PriceMap, String> + Send + Sync;

pub struct PriceRepository {
    fetch_category: Box<FetchCategory>,
    state: Mutex<State>,
}

struct State {
    snapshot: Arc<PriceSnapshot>,
    /// ผลที่ดึงได้ล่าสุดของแต่ละหมวด ในลีกปัจจุบัน.
    last_good: HashMap<&'static str, PriceMap>,
    /// ลำดับของการดึงที่เริ่มล่าสุด / ที่เผยแพร่ล่าสุด.
    started: u64,
    published: u64,
}

impl PriceRepository {
    pub fn new(league: &str, fetch_category: Box<FetchCategory>) -> Self {
        let state = State {
            snapshot: Arc::new(PriceSnapshot::empty(league)),
            last_good: HashMap::new(),
            started: 0,
            published: 0,
        };
        PriceRepository { fetch_category, state: Mutex::new(state) }
    }

    pub fn snapshot(&self) -> Arc<PriceSnapshot> {
        self.lock().snapshot.clone()
    }

    pub fn league(&self) -> String {
        self.lock().snapshot.league.clone()
    }

    /// เปลี่ยนลีก = ล้างราคาของลีกเดิมทันที (ยังไม่ดึงใหม่ เรียก `fetch` ต่อเอง).
    pub fn set_league(&self, league: &str) {
        let mut state = self.lock();
        if state.snapshot.league != league {
            state.last_good.clear();
            state.snapshot = Arc::new(PriceSnapshot::empty(league));
        }
    }

    /// ดึงทุกหมวดพร้อมกันแล้วเผยแพร่เป็นชุดเดียว. `None` = ผลรอบนี้ถูกทิ้ง เพราะระหว่างดึง
    /// มีการเปลี่ยนลีก หรือการดึงที่เริ่มทีหลังเสร็จไปก่อนแล้ว.
    pub fn fetch(&self) -> Option<Arc<PriceSnapshot>> {
        let (league, ticket) = {
            let mut state = self.lock();
            state.started += 1;
            (state.snapshot.league.clone(), state.started)
        };
        let fetched = self.fetch_all(&league);

        let mut state = self.lock();
        if state.snapshot.league != league || ticket < state.published {
            return None;
        }
        state.published = ticket;
        state.publish(fetched);
        Some(state.snapshot.clone())
    }

    /// ดึงซ้ำทุก 30 นาทีเบื้องหลัง ไปจนโปรแกรมปิด.
    pub fn start_auto_refresh(self: &Arc<Self>) {
        let repository = self.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(REFRESH_EVERY);
                repository.fetch();
            }
        });
    }

    fn fetch_all(&self, league: &str) -> Vec<(&'static str, Option<PriceMap>)> {
        std::thread::scope(|scope| {
            let jobs = CATEGORIES.map(|category| {
                (category.name, scope.spawn(move || (self.fetch_category)(league, category)))
            });
            jobs.into_iter()
                .map(|(name, job)| {
                    let result = job.join().unwrap_or_else(|_| Err("ตัวดึงราคาหยุดกลางทาง".into()));
                    (name, result.inspect_err(|error| log!("[prices] {name}: {error}")).ok())
                })
                .collect()
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    fn publish(&mut self, fetched: Vec<(&'static str, Option<PriceMap>)>) {
        let total = fetched.len();
        let mut failed = Vec::new();
        for (name, prices) in fetched {
            // หมวดที่เคยมีราคาแล้วจู่ ๆ ตอบกลับมาว่างเปล่า = ฝั่ง poe.ninja สะดุด นับเป็นดึงไม่ได้
            let had_prices = self.last_good.get(name).is_some_and(|old| !old.is_empty());
            match prices {
                Some(prices) if !prices.is_empty() || !had_prices => {
                    self.last_good.insert(name, prices);
                }
                _ => failed.push(name),
            }
        }
        let fetched_at =
            if failed.len() < total { Some(SystemTime::now()) } else { self.snapshot.fetched_at };
        let (prices, variants) = self.merged();
        let snapshot = PriceSnapshot::new(&self.snapshot.league, prices, variants);
        self.snapshot = Arc::new(PriceSnapshot { fetched_at, failed, ..snapshot });
    }

    /// (ราคาตามชื่อ, ราคาตามฐาน) รวมทุกหมวด.
    fn merged(&self) -> (PriceMap, PriceMap) {
        let (mut prices, mut variants) = (PriceMap::default(), PriceMap::default());
        for category in CATEGORIES {
            for (key, entry) in self.last_good.get(category.name).into_iter().flat_map(PriceMap::iter) {
                let target = if key.contains(VARIANT_SEP) { &mut variants } else { &mut prices };
                target.insert_if_absent(key, entry);
            }
        }
        (prices, variants)
    }
}
