//! เช็คราคาในเทอร์มินัล ไม่ต้องเปิด overlay.
//!
//! ใช้: `cargo run --release --example price -- <ลีก> [-s <ชื่อ>]... [--top <จำนวน>] [--screen]`

use std::error::Error;
use std::sync::Arc;

use poe_price_check::client::fetch_prices;
use poe_price_check::format::price;
use poe_price_check::leagues::DEFAULT_LEAGUE;
use poe_price_check::matcher::{Match, resolve};
use poe_price_check::models::{Currency, PriceEntry, PriceSnapshot};
use poe_price_check::repository::PriceRepository;
use poe_price_check::scan::price_lines;
use poe_price_check::win::desktop::{Desktop, UserDesktop, set_dpi_aware};
use poe_price_check::win::http::HttpClient;
use poe_price_check::win::ocr::read_lines;

const DEFAULT_TOP: usize = 10;

#[derive(Default)]
struct Options {
    league: Option<String>,
    names: Vec<String>,
    top: Option<usize>,
    screen: bool,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, Box<dyn Error>> {
        let mut options = Options::default();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "-s" => options.names.push(args.next().ok_or("-s ต้องตามด้วยชื่อไอเทม")?),
                "--top" => options.top = Some(args.next().ok_or("--top ต้องตามด้วยจำนวน")?.parse()?),
                "--screen" => options.screen = true,
                _ => options.league = Some(arg),
            }
        }
        Ok(options)
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let options = Options::parse(std::env::args().skip(1))?;
    let http = Arc::new(HttpClient::new()?);
    let repository = PriceRepository::new(
        options.league.as_deref().unwrap_or(DEFAULT_LEAGUE),
        Box::new(move |league, category| fetch_prices(&http, league, category)),
    );
    let snapshot = repository.fetch().ok_or("ไม่ได้ราคา")?;
    if snapshot.item_count() == 0 {
        return Err(format!("ไม่มีราคาของลีก {}", snapshot.league).into());
    }
    println!("{}: {} รายการ", snapshot.league, snapshot.item_count());

    for name in &options.names {
        match resolve(&snapshot, name) {
            Match::Found { key, entry, .. } => println!("{key}: {}", values(&entry)),
            _ => println!("{name}: ไม่เจอ"),
        }
    }
    if options.screen {
        print_screen(&snapshot)?;
    }
    let nothing_asked = options.names.is_empty() && !options.screen;
    if let Some(top) = options.top.or(nothing_asked.then_some(DEFAULT_TOP)) {
        print_top(&snapshot, top);
    }
    Ok(())
}

fn print_top(snapshot: &PriceSnapshot, count: usize) {
    let divine = |entry: &PriceEntry| entry.value(Currency::Divine).unwrap_or(0.0);
    let mut prices: Vec<_> = snapshot.prices.iter().collect();
    prices.sort_by(|(_, a), (_, b)| divine(b).total_cmp(&divine(a)));
    for (name, entry) in prices.into_iter().take(count) {
        println!("{name}: {}", values(entry));
    }
}

/// จับภาพจอครั้งเดียว แล้วพิมพ์ราคาของชื่อที่อ่านออก.
fn print_screen(snapshot: &PriceSnapshot) -> Result<(), Box<dyn Error>> {
    set_dpi_aware();
    let lines = read_lines(&UserDesktop.capture(UserDesktop.monitor())?)?;
    for row in price_lines(snapshot, lines) {
        if let Match::Found { key, entry, .. } = &row.result {
            println!("{} -> {key}: {}", row.line.text, values(entry));
        }
    }
    Ok(())
}

fn values(entry: &PriceEntry) -> String {
    let known =
        Currency::ALL.map(|unit| entry.value(unit).map(|value| format!("{} {}", price(value), unit.name())));
    let known: Vec<String> = known.into_iter().flatten().collect();
    if known.is_empty() {
        "ยังไม่มีการซื้อขาย".to_owned()
    } else {
        known.join(" · ")
    }
}
