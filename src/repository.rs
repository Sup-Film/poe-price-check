//! ราคาในหน่วยความจำ + ดึงใหม่เป็นรอบ.
//!
//! ราคาทั้งชุดเป็นของลีกเดียวเสมอ: เปลี่ยนลีก = ล้างราคาทันที และผลดึงของลีกเก่าที่มาช้าถูกทิ้ง.
//! หมวดที่ดึงพลาดใช้ราคารอบก่อนของหมวดนั้นต่อ แล้ว thread เบื้องหลังตัวเดียวลองดึงเฉพาะหมวดนั้นใหม่
//! โดยเว้นช่วงห่างขึ้นเรื่อย ๆ.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use crate::log;
use crate::models::{PriceMap, PriceSnapshot};
use crate::ninja::{CATEGORIES, Category, VARIANT_SEP};

/// จังหวะของ thread เบื้องหลัง.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    pub refresh_every: Duration,
    /// เวลารอก่อนลองใหม่ครั้งที่ 1, 2, 3, … ค่าสุดท้ายใช้ซ้ำไปเรื่อย ๆ.
    pub retry_after: [Duration; 4],
}

pub const PACE: Pace = Pace {
    refresh_every: Duration::from_secs(30 * 60),
    retry_after: [
        Duration::from_secs(5),
        Duration::from_secs(15),
        Duration::from_secs(60),
        Duration::from_secs(5 * 60),
    ],
};

/// ดึงราคาหนึ่งหมวดของลีกหนึ่ง.
pub type FetchCategory = dyn Fn(&str, Category) -> Result<PriceMap, String> + Send + Sync;

type Fetched = (&'static str, Result<PriceMap, String>);

/// 4xx = เซิร์ฟเวอร์ปฏิเสธคำขอ ถามซ้ำเร็ว ๆ ก็ได้คำตอบเดิม.
pub fn retryable(error: &str) -> bool {
    !error.starts_with("HTTP 4")
}

pub struct PriceRepository {
    fetch_category: Box<FetchCategory>,
    state: Mutex<State>,
    /// ปลุก thread เบื้องหลังเมื่อมีการดึงเต็มชุดถูกเผยแพร่.
    published: Condvar,
}

struct State {
    snapshot: Arc<PriceSnapshot>,
    /// ผลที่ดึงได้ล่าสุดของแต่ละหมวด ในลีกปัจจุบัน.
    last_good: HashMap<&'static str, PriceMap>,
    /// ลำดับของการดึงที่เริ่มล่าสุด / ที่เผยแพร่ล่าสุด.
    started: u64,
    published: u64,
    /// หมวดที่ดึงพลาดและควรลองใหม่ก่อนรอบ 30 นาที.
    retry: Vec<&'static str>,
    /// เช็คลีกครั้งล่าสุดพลาด ควรเช็คใหม่.
    league_unchecked: bool,
}

impl PriceRepository {
    pub fn new(league: &str, fetch_category: Box<FetchCategory>) -> Self {
        let state = State {
            snapshot: Arc::new(PriceSnapshot::empty(league)),
            last_good: HashMap::new(),
            started: 0,
            published: 0,
            retry: Vec::new(),
            league_unchecked: false,
        };
        PriceRepository { fetch_category, state: Mutex::new(state), published: Condvar::new() }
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
            state.retry.clear();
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
        let fetched = self.fetch_all(&league, &CATEGORIES);

        let mut state = self.lock();
        if state.snapshot.league != league || ticket < state.published {
            return None;
        }
        state.published = ticket;
        state.publish(fetched, Vec::new());
        self.published.notify_all();
        Some(state.snapshot.clone())
    }

    /// ดึงเฉพาะหมวดที่รอลองใหม่. ไม่ทำขณะมีการดึงเต็มชุดค้างอยู่ และทิ้งผลถ้ามีการดึงเต็มชุด
    /// เริ่มหรือเปลี่ยนลีกระหว่างนั้น.
    pub fn retry(&self) {
        let (league, started, categories) = {
            let state = self.lock();
            if state.retry.is_empty() || state.published != state.started {
                return;
            }
            let categories: Vec<Category> =
                CATEGORIES.into_iter().filter(|category| state.retry.contains(&category.name)).collect();
            (state.snapshot.league.clone(), state.started, categories)
        };
        let fetched = self.fetch_all(&league, &categories);

        let mut state = self.lock();
        if state.snapshot.league != league || state.started != started {
            return;
        }
        let retried = |name: &&str| categories.iter().any(|category| category.name == *name);
        let not_retried = state.snapshot.failed.iter().copied().filter(|name| !retried(name)).collect();
        state.publish(fetched, not_retried);
    }

    /// มีหมวดที่ดึงพลาดและจะลองใหม่เอง.
    pub fn will_retry(&self) -> bool {
        !self.lock().retry.is_empty()
    }

    pub fn set_league_unchecked(&self, unchecked: bool) {
        self.lock().league_unchecked = unchecked;
    }

    pub fn league_unchecked(&self) -> bool {
        self.lock().league_unchecked
    }

    /// thread เบื้องหลังตัวเดียว ไปจนโปรแกรมปิด: ดึงเต็มชุดทุกรอบ และลองใหม่เมื่อมีอะไรพลาด.
    /// `before_retry` คืน `false` = รอบนี้ยังไม่ต้องดึง. `changed` ถูกเรียกเมื่อการดึงของ thread นี้
    /// ทำให้รายชื่อหมวดที่พลาด หรือการจะลองใหม่ เปลี่ยนไป.
    pub fn start_auto_refresh(
        self: &Arc<Self>,
        pace: Pace,
        before_retry: impl Fn() -> bool + Send + 'static,
        changed: impl Fn() + Send + 'static,
    ) {
        let repository = self.clone();
        std::thread::spawn(move || {
            let mut next_refresh = Instant::now() + pace.refresh_every;
            // จำนวนครั้งที่ลองใหม่แล้วตั้งแต่การดึงครั้งล่าสุดของ thread อื่น
            let mut attempt = 0;
            let mut seen = repository.lock().published;
            loop {
                let pending = {
                    let state = repository.lock();
                    !state.retry.is_empty() || state.league_unchecked
                };
                if !pending {
                    attempt = 0;
                }
                let now = Instant::now();
                let delay = pace.retry_after[attempt.min(pace.retry_after.len() - 1)];
                let deadline = if pending { next_refresh.min(now + delay) } else { next_refresh };
                let (state, _) = repository
                    .published
                    .wait_timeout_while(repository.lock(), deadline.saturating_duration_since(now), |state| {
                        state.published == seen
                    })
                    .unwrap_or_else(PoisonError::into_inner);
                let published = state.published;
                drop(state);
                if published != seen {
                    seen = published;
                    attempt = 0;
                    continue;
                }

                let before = repository.health();
                if Instant::now() >= next_refresh {
                    next_refresh = Instant::now() + pace.refresh_every;
                    repository.fetch();
                    seen = repository.lock().published;
                } else {
                    attempt += 1;
                    if before_retry() {
                        repository.retry();
                    }
                }
                if repository.health() != before {
                    changed();
                }
            }
        });
    }

    fn health(&self) -> (Vec<&'static str>, bool) {
        let state = self.lock();
        (state.snapshot.failed.clone(), !state.retry.is_empty())
    }

    fn fetch_all(&self, league: &str, categories: &[Category]) -> Vec<Fetched> {
        std::thread::scope(|scope| {
            let jobs: Vec<_> = categories
                .iter()
                .map(|&category| {
                    (category.name, scope.spawn(move || (self.fetch_category)(league, category)))
                })
                .collect();
            jobs.into_iter()
                .map(|(name, job)| {
                    let result = job.join().unwrap_or_else(|_| Err("ตัวดึงราคาหยุดกลางทาง".into()));
                    (name, result.inspect_err(|error| log!("[prices] {name}: {error}")))
                })
                .collect()
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    /// `failed` = หมวดที่พลาดอยู่ก่อนแล้วและรอบนี้ไม่ได้ดึง.
    fn publish(&mut self, fetched: Vec<Fetched>, mut failed: Vec<&'static str>) {
        let mut succeeded = false;
        let mut rate_limited = false;
        self.retry.clear();
        for (name, result) in fetched {
            // หมวดที่เคยมีราคาแล้วจู่ ๆ ตอบกลับมาว่างเปล่า = ฝั่ง poe.ninja สะดุด นับเป็นดึงไม่ได้
            let had_prices = self.last_good.get(name).is_some_and(|old| !old.is_empty());
            match result {
                Ok(prices) if !prices.is_empty() || !had_prices => {
                    self.last_good.insert(name, prices);
                    succeeded = true;
                }
                result => {
                    failed.push(name);
                    let error = result.err().unwrap_or_default();
                    rate_limited |= error == "HTTP 429";
                    if retryable(&error) {
                        self.retry.push(name);
                    }
                }
            }
        }
        // โดนจำกัดความถี่ = หยุดลองใหม่ทั้งหมด รอรอบ 30 นาที
        if rate_limited {
            self.retry.clear();
        }
        // เรียงตามลำดับหมวดเสมอ: การลองใหม่ที่พลาดเหมือนเดิมต้องไม่นับว่าสถานะเปลี่ยน
        failed.sort_unstable_by_key(|name| CATEGORIES.iter().position(|category| category.name == *name));
        let fetched_at = if succeeded { Some(SystemTime::now()) } else { self.snapshot.fetched_at };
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
