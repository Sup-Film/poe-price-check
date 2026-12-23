//! ดึงราคาและรายชื่อลีกจาก poe.ninja.

use std::time::Duration;

use crate::leagues::{LeagueIndex, parse_index_state};
use crate::models::PriceMap;
use crate::ninja::{Category, CategoryKind, parse_prices};
use crate::win::http::{Host, HttpClient, Request, percent_encode};

const PRICE_TIMEOUT: Duration = Duration::from_secs(30);
const LEAGUE_TIMEOUT: Duration = Duration::from_secs(10);

pub fn fetch_prices(http: &HttpClient, league: &str, category: Category) -> Result<PriceMap, String> {
    parse_prices(category.kind, &fetch(http, &price_request(league, category))?)
}

/// ลีกที่ยังเล่นอยู่และที่จบแล้ว.
pub fn fetch_leagues(http: &HttpClient) -> Result<LeagueIndex, String> {
    let path = "/poe2/api/data/index-state".to_owned();
    let request = Request {
        referer: Some("https://poe.ninja/poe2/economy".to_owned()),
        ..Request::get(Host::PoeNinja, path, LEAGUE_TIMEOUT)
    };
    parse_index_state(&fetch(http, &request)?)
}

fn price_request(league: &str, category: Category) -> Request {
    let endpoint = match category.kind {
        CategoryKind::Exchange => "exchange/current/overview",
        CategoryKind::Unique => "stash/current/item/overview",
    };
    let path =
        format!("/poe2/api/economy/{endpoint}?league={}&type={}", percent_encode(league), category.name);
    let page = percent_encode(&league.replace(' ', "").to_lowercase());
    let referer = format!("https://poe.ninja/poe2/economy/{page}/{}", category.name.to_lowercase());
    Request { referer: Some(referer), ..Request::get(Host::PoeNinja, path, PRICE_TIMEOUT) }
}

fn fetch(http: &HttpClient, request: &Request) -> Result<String, String> {
    let response = http.send(request).map_err(|error| error.to_string())?;
    if response.status != 200 {
        return Err(format!("HTTP {}", response.status));
    }
    String::from_utf8(response.body).map_err(|error| error.to_string())
}
