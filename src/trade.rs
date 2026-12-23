//! ราคาเทรดจริงของยูนีคจาก Trade API ของ GGG. ปิดไว้จนผู้ใช้เปิดเอง และถามเฉพาะตอนผู้เล่นกด Ctrl+C.
//!
//! ไม่ส่ง cookie หรือข้อมูลบัญชี ไม่เก็บชื่อผู้ขาย ไม่ส่งคำสั่งซื้อขาย และหยุดถามตาม rate limit ของ GGG.
//! ค้นแบบ "securable" (ซื้อได้ทันที) เรียงถูกสุด เอา 10 ชิ้นแรก แล้วใช้ค่ากลางของชิ้นที่แปลงเป็น divine ได้
//! (ราคาป่วนที่ตั้งเป็นของแปลก ๆ จึงไม่มีผล).

use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::models::{Currency, PriceSnapshot};
use crate::normalizer::normalize;
use crate::win::http::{Host, HttpError, Request, Response, percent_encode};

const SAMPLE_SIZE: usize = 10;
const CACHE_FOR: Duration = Duration::from_secs(10 * 60);
const TIMEOUT: Duration = Duration::from_secs(15);
/// ติด limit นานกว่านี้ = แจ้งผู้ใช้แทนการค้างรอ.
const MAX_WAIT: Duration = Duration::from_secs(5);
/// พักเท่านี้เมื่อโดน 429 โดยไม่บอกเวลา.
const DEFAULT_PENALTY: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq)]
pub struct TradePrice {
    /// ค่ากลางของชิ้นถูกสุด.
    pub divine: f64,
    /// จำนวนชิ้นที่ใช้คิด.
    pub sampled: usize,
    /// จำนวนที่ขายอยู่ทั้งหมด.
    pub total: u64,
}

#[derive(Debug, PartialEq)]
pub enum TradeError {
    /// ผู้เล่นไปดูชิ้นอื่นแล้ว จึงเลิกถามเพื่อไม่เปลืองโควตาของ GGG.
    Cancelled,
    TooSoon(Duration),
    Unreachable(String),
    Forbidden,
    Status(u16),
    Malformed,
    /// มีคนขาย แต่แปลงราคาเป็น divine ไม่ได้สักชิ้น.
    Unconvertible,
}

impl fmt::Display for TradeError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            TradeError::Cancelled => write!(f, "ยกเลิกการถามราคาเทรด"),
            TradeError::TooSoon(wait) => {
                write!(f, "ถามราคาเทรดถี่ไป — รออีก {:.0} วินาที", wait.as_secs_f64())
            }
            TradeError::Unreachable(reason) => write!(f, "ต่อเว็บเทรดไม่ได้: {reason}"),
            TradeError::Forbidden => write!(f, "GGG ไม่ให้ถาม (HTTP 403) — ลองดูในเว็บเทรดเอง"),
            TradeError::Status(status) => write!(f, "เว็บเทรดตอบ HTTP {status}"),
            TradeError::Malformed => write!(f, "เว็บเทรดตอบกลับผิดรูปแบบ"),
            TradeError::Unconvertible => {
                write!(f, "มีคนขาย แต่แปลงราคาเป็น divine ไม่ได้ — ดูในเว็บเทรด")
            }
        }
    }
}

impl std::error::Error for TradeError {}

/// ยูนีคที่ถามราคา.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TradeItem {
    pub league: String,
    pub name: String,
    pub base: String,
    pub corrupted: bool,
}

pub type Send = dyn Fn(&Request) -> Result<Response, HttpError> + std::marker::Send + Sync;

/// ถามทีละคำขอ และจำผลไว้ 10 นาที.
pub struct TradeClient {
    send: Box<Send>,
    cache: Mutex<HashMap<TradeItem, (Instant, Option<TradePrice>)>>,
    line: Mutex<Line>,
}

/// สิ่งที่คำขอแต่ละอันต้องต่อคิวใช้.
#[derive(Default)]
struct Line {
    limits: HashMap<Endpoint, RateLimit>,
    /// id สกุลเงินของเว็บเทรด -> ชื่อเต็ม.
    currencies: Option<HashMap<String, String>>,
}

/// GGG นับโควตาแยกตามชนิดคำขอ.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Endpoint {
    Search,
    Fetch,
    Static,
}

impl Endpoint {
    const ALL: [Endpoint; 3] = [Endpoint::Search, Endpoint::Fetch, Endpoint::Static];
}

impl TradeClient {
    pub fn new(send: Box<Send>) -> Self {
        TradeClient { send, cache: Mutex::default(), line: Mutex::default() }
    }

    /// `Ok(None)` = ไม่มีคนขายแบบซื้อได้ทันที. `wanted()` เป็นเท็จก่อนส่งคำขอใด ๆ = เลิกถาม.
    pub fn price(
        &self,
        item: &TradeItem,
        snapshot: &PriceSnapshot,
        wanted: &dyn Fn() -> bool,
    ) -> Result<Option<TradePrice>, TradeError> {
        // อ่านผลเดิมก่อนต่อคิว: คำขอของชิ้นอื่นที่ค้างอยู่ต้องไม่ถ่วงผลที่มีแล้ว
        if let Some(price) = self.cached(item) {
            return Ok(price);
        }
        let mut line = lock(&self.line);
        // คิวก่อนหน้าอาจเพิ่งถามชิ้นเดียวกันเสร็จ
        if let Some(price) = self.cached(item) {
            return Ok(price);
        }
        let price = self.ask(&mut line, item, snapshot, wanted)?;
        // ราคาที่แปลงด้วยอัตราของลีกอื่น (เพิ่งเปลี่ยนลีก) ห้ามค้างไว้
        if snapshot.league == item.league {
            lock(&self.cache).insert(item.clone(), (Instant::now(), price.clone()));
        }
        Ok(price)
    }

    fn cached(&self, item: &TradeItem) -> Option<Option<TradePrice>> {
        let cache = lock(&self.cache);
        cache.get(item).filter(|(at, _)| at.elapsed() < CACHE_FOR).map(|(_, price)| price.clone())
    }

    fn ask(
        &self,
        line: &mut Line,
        item: &TradeItem,
        snapshot: &PriceSnapshot,
        wanted: &dyn Fn() -> bool,
    ) -> Result<Option<TradePrice>, TradeError> {
        let get = |path: String| Request::get(Host::GggTrade, path, TIMEOUT);
        let currencies = match line.currencies.take() {
            Some(currencies) => currencies,
            None => {
                let request = get("/api/trade2/data/static".to_owned());
                currency_names(&self.call(line, Endpoint::Static, &request, wanted)?)
            }
        };
        let currencies = line.currencies.insert(currencies).clone();

        let path = format!("/api/trade2/search/poe2/{}", percent_encode(&item.league));
        let search = Request { json: Some(search_query(item).to_string()), ..get(path) };
        let found = self.call(line, Endpoint::Search, &search, wanted)?;
        let ids: Vec<&str> = list(&found, "result").filter_map(Value::as_str).take(SAMPLE_SIZE).collect();
        if ids.is_empty() {
            return Ok(None);
        }
        let query = percent_encode(found.get("id").and_then(Value::as_str).unwrap_or_default());
        let path = format!("/api/trade2/fetch/{}?query={query}", ids.join(","));
        let listings = self.call(line, Endpoint::Fetch, &get(path), wanted)?;
        let total = found.get("total").and_then(Value::as_u64).filter(|&n| n > 0).unwrap_or(ids.len() as u64);
        summarize(&listings, &currencies, snapshot, total).map(Some).ok_or(TradeError::Unconvertible)
    }

    fn call(
        &self,
        line: &mut Line,
        endpoint: Endpoint,
        request: &Request,
        wanted: &dyn Fn() -> bool,
    ) -> Result<Value, TradeError> {
        let check_wanted = || if wanted() { Ok(()) } else { Err(TradeError::Cancelled) };
        check_wanted()?;
        let wait = line.limits.entry(endpoint).or_default().remaining(Instant::now());
        if wait > MAX_WAIT {
            return Err(TradeError::TooSoon(wait));
        }
        if !wait.is_zero() {
            std::thread::sleep(wait);
            check_wanted()?;
        }
        let response = (self.send)(request).map_err(|error| TradeError::Unreachable(error.to_string()))?;
        line.limits.entry(endpoint).or_default().learn(&response.headers, Instant::now());
        match response.status {
            200 => serde_json::from_slice::<Value>(&response.body)
                .ok()
                .filter(Value::is_object)
                .ok_or(TradeError::Malformed),
            429 => {
                let stated = response.headers.get("retry-after").and_then(|seconds| seconds.parse().ok());
                let penalty = stated.map_or(DEFAULT_PENALTY, Duration::from_secs);
                for endpoint in Endpoint::ALL {
                    line.limits.entry(endpoint).or_default().block(Instant::now() + penalty);
                }
                Err(TradeError::TooSoon(penalty))
            }
            403 => Err(TradeError::Forbidden),
            status => Err(TradeError::Status(status)),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn list<'a>(value: &'a Value, field: &str) -> impl Iterator<Item = &'a Value> {
    value.get(field).and_then(Value::as_array).into_iter().flatten()
}

fn search_query(item: &TradeItem) -> Value {
    json!({
        "query": {
            "status": {"option": "securable"},
            "name": item.name,
            "type": item.base,
            "filters": {"misc_filters": {"filters": {
                "corrupted": {"option": if item.corrupted { "true" } else { "false" }},
            }}},
        },
        "sort": {"price": "asc"},
    })
}

fn currency_names(data: &Value) -> HashMap<String, String> {
    let text = |entry: &Value, field: &str| {
        entry.get(field).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_owned)
    };
    list(data, "result")
        .flat_map(|group| list(group, "entries"))
        .filter_map(|entry| Some((text(entry, "id")?, text(entry, "text")?)))
        .collect()
}

/// ค่ากลางของรายการขาย; `None` = แปลงเป็น divine ไม่ได้สักชิ้น.
fn summarize(
    listings: &Value,
    currencies: &HashMap<String, String>,
    snapshot: &PriceSnapshot,
    total: u64,
) -> Option<TradePrice> {
    let in_divine = |listing: &Value| {
        let price = listing.get("listing")?.get("price")?;
        let amount = price.get("amount")?.as_f64().filter(|&amount| amount > 0.0)?;
        let currency = currencies.get(price.get("currency")?.as_str()?)?;
        let rate = snapshot.prices.get(&normalize(currency))?.value(Currency::Divine)?;
        (rate > 0.0).then_some(amount * rate)
    };
    let mut values: Vec<f64> = list(listings, "result").filter_map(in_divine).collect();
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    let divine = match values.len() {
        0 => return None,
        n if n % 2 == 1 => values[middle],
        _ => (values[middle - 1] + values[middle]) / 2.0,
    };
    Some(TradePrice { divine, sampled: values.len(), total })
}

/// จำว่าต้องหยุดถามถึงเมื่อไหร่.
#[derive(Default)]
struct RateLimit {
    blocked_until: Option<Instant>,
}

impl RateLimit {
    fn remaining(&self, now: Instant) -> Duration {
        self.blocked_until.map_or(Duration::ZERO, |until| until.saturating_duration_since(now))
    }

    fn block(&mut self, until: Instant) {
        self.blocked_until = self.blocked_until.max(Some(until));
    }

    /// อ่าน header ของ GGG: `X-Rate-Limit-<กฎ>: max:ช่วงวินาที:โทษ` คู่กับ
    /// `...-State: ใช้ไป:ช่วงวินาที:โดนพักอยู่กี่วินาที`. ใช้ครบโควตาช่วงไหน รอจนหมดช่วงนั้นก่อนโดนโทษ.
    fn learn(&mut self, headers: &HashMap<String, String>, now: Instant) {
        let rules = headers.get("x-rate-limit-rules").map(|rules| rules.to_lowercase()).unwrap_or_default();
        for rule in rules.split(',').map(str::trim).filter(|rule| !rule.is_empty()) {
            let triples = |suffix: &str| {
                let value = headers.get(&format!("x-rate-limit-{rule}{suffix}"));
                value.map(|value| value.split(',').filter_map(triple).collect::<Vec<_>>()).unwrap_or_default()
            };
            for ([limit, period, _], [hits, _, restricted]) in triples("").into_iter().zip(triples("-state"))
            {
                if restricted > 0 {
                    self.block(now + Duration::from_secs(restricted));
                } else if hits >= limit {
                    self.block(now + Duration::from_secs(period));
                }
            }
        }
    }
}

fn triple(text: &str) -> Option<[u64; 3]> {
    let parts: Vec<u64> = text.trim().split(':').map(|part| part.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::models::{PriceEntry, PriceMap, Rates};

    const LEAGUE: &str = "Test League";

    fn snapshot() -> PriceSnapshot {
        let mut prices = PriceMap::default();
        for (name, divine) in [("divine orb", 1.0), ("exalted orb", 0.01)] {
            let rates = Rates { divine: Some(divine), exalted: None, chaos: None };
            prices.insert(name, PriceEntry { market: Some(rates), icon: None });
        }
        PriceSnapshot::new(LEAGUE, prices, PriceMap::default())
    }

    fn item() -> TradeItem {
        TradeItem {
            league: LEAGUE.into(),
            name: "Mageblood".into(),
            base: "Utility Belt".into(),
            corrupted: false,
        }
    }

    fn response(status: u16, headers: &[(&str, &str)], body: Value) -> Response {
        let headers = headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        Response { status, headers, body: body.to_string().into_bytes() }
    }

    /// เว็บเทรดจำลอง ที่จดทุกคำขอไว้.
    fn site(search: Response) -> (TradeClient, Arc<Mutex<Vec<Request>>>) {
        let sent: Arc<Mutex<Vec<Request>>> = Arc::default();
        let log = sent.clone();
        let client = TradeClient::new(Box::new(move |request| {
            lock(&log).push(request.clone());
            Ok(if request.path.contains("static") {
                let entries =
                    json!([{"id": "divine", "text": "Divine Orb"}, {"id": "exalted", "text": "Exalted Orb"}]);
                response(200, &[], json!({"result": [{"entries": entries}]}))
            } else if request.path.contains("search") {
                search.clone()
            } else {
                let sale = |amount: f64, currency: &str| json!({"listing": {"price": {"amount": amount, "currency": currency}}});
                let sales =
                    [sale(3.0, "divine"), sale(100.0, "exalted"), sale(1.0, "wisdom"), sale(2.0, "divine")];
                response(200, &[], json!({"result": sales}))
            })
        }));
        (client, sent)
    }

    fn found() -> Response {
        response(200, &[], json!({"id": "q1", "result": ["a", "b"], "total": 7}))
    }

    #[test]
    fn price_should_be_median_of_convertible_listings() {
        let (client, _) = site(found());
        let price = client.price(&item(), &snapshot(), &|| true);
        assert_eq!(price, Ok(Some(TradePrice { divine: 2.0, sampled: 3, total: 7 })));
    }

    #[test]
    fn price_should_ask_each_item_only_once() {
        let (client, sent) = site(found());
        for _ in 0..3 {
            client.price(&item(), &snapshot(), &|| true).unwrap();
        }
        assert_eq!(lock(&sent).len(), 3);
    }

    #[test]
    fn price_should_not_be_remembered_when_rates_came_from_another_league() {
        let (client, sent) = site(found());
        let other = PriceSnapshot { league: "Old League".into(), ..snapshot() };
        for _ in 0..2 {
            client.price(&item(), &other, &|| true).unwrap();
        }
        assert_eq!(lock(&sent).iter().filter(|request| request.path.contains("search")).count(), 2);
    }

    #[test]
    fn price_should_send_nothing_when_no_longer_wanted() {
        let (client, sent) = site(found());
        assert_eq!(client.price(&item(), &snapshot(), &|| false), Err(TradeError::Cancelled));
        assert!(lock(&sent).is_empty());
    }

    #[test]
    fn price_should_stop_every_request_after_429() {
        let (client, sent) = site(response(429, &[("retry-after", "120")], json!({})));
        assert_eq!(
            client.price(&item(), &snapshot(), &|| true),
            Err(TradeError::TooSoon(Duration::from_secs(120)))
        );
        let before = lock(&sent).len();
        assert!(matches!(client.price(&item(), &snapshot(), &|| true), Err(TradeError::TooSoon(_))));
        assert_eq!(lock(&sent).len(), before);
    }

    #[test]
    fn rate_limit_should_wait_out_the_period_when_quota_is_used_up() {
        let headers = HashMap::from([
            ("x-rate-limit-rules".to_owned(), "Ip".to_owned()),
            ("x-rate-limit-ip".to_owned(), "5:10:60,15:60:300".to_owned()),
            ("x-rate-limit-ip-state".to_owned(), "5:10:0,6:60:0".to_owned()),
        ]);
        let (mut limit, now) = (RateLimit::default(), Instant::now());
        limit.learn(&headers, now);
        assert_eq!(limit.remaining(now), Duration::from_secs(10));
    }
}
