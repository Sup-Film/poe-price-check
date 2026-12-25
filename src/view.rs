//! สิ่งที่โชว์บน overlay: ผลการอ่านจอ -> ป้ายราคา + ข้อความสถานะ (คำนวณล้วน ไม่แตะหน้าต่าง).

use crate::clip_price::{ClipQuote, divine_to};
use crate::config::AppConfig;
use crate::expedition::{Rumour, find_rumours};
use crate::format::{compact_price, price};
use crate::geometry::Area;
use crate::icon_scan::{IconPrice, IconRow};
use crate::matcher::Match;
use crate::messages;
use crate::models::{Currency, PriceSnapshot};
use crate::scan::{OcrLine, ScanRow};
use crate::specials::{SpecialIcon, match_special};
use crate::thai_names::is_thai;
use crate::trade::TradePrice;

/// ราคาตั้งแต่เท่านี้ (divine) ป้ายเป็นสีขาวเด่น.
const DEAR_DIVINE: f64 = 1.0;
/// ช่องแคบกว่านี้ (พิกเซล) ใช้ป้ายเล็กพิเศษ.
const TINY_CELL: f64 = 40.0;
const POPUP_LINE: f64 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelIcon {
    Money(Currency),
    Special(SpecialIcon),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    /// ของแพง: พื้นขาวตัวดำ เห็นก่อนป้ายอื่นทั้งจอ.
    Dear,
    /// อาจแพงกว่านี้.
    Unsure,
    Muted,
    Special(SpecialIcon),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelSize {
    Normal,
    /// พอดีช่องในตาราง (โหมดจำรูป).
    Compact,
    /// ช่องของ stash แบบ 24x24.
    Tiny,
}

/// ป้ายหนึ่งอัน: `[ข้อความนำ] [ไอคอน] [ตัวเลข]`. (x, y) = กลางขอบซ้าย.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub x: f64,
    pub y: f64,
    pub lead: Option<String>,
    pub icon: Option<LabelIcon>,
    pub text: String,
    pub tone: Tone,
    pub size: LabelSize,
}

impl Label {
    fn new(x: f64, y: f64, text: impl Into<String>, tone: Tone) -> Self {
        Label { x, y, lead: None, icon: None, text: text.into(), tone, size: LabelSize::Normal }
    }

    fn money(self, unit: Currency) -> Self {
        Label { icon: Some(LabelIcon::Money(unit)), ..self }
    }
}

/// ตารางข่าวลือ Expedition. (x, y) = มุมซ้ายบนที่อยากวาง.
#[derive(Clone, Debug, PartialEq)]
pub struct RumourTable {
    pub x: f64,
    pub y: f64,
    pub rows: Vec<&'static Rumour>,
    /// เขียนชื่อข่าวลือกับแมพเป็นไทย ให้ตรงกับที่เกมโชว์.
    pub thai: bool,
}

/// ทุกอย่างที่จะวาดในหนึ่งครั้ง.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screen {
    pub labels: Vec<Label>,
    pub rumours: Option<RumourTable>,
    pub status: String,
}

/// ป้ายราคาของชิ้นที่ก๊อปล่าสุด (โหมด Ctrl+C).
#[derive(Clone, Debug)]
pub struct Popup {
    pub quote: ClipQuote,
    /// ตำแหน่งเมาส์บนจอที่ overlay คลุมอยู่.
    pub at: (i32, i32),
    pub trade: TradeLine,
}

/// บรรทัดราคาเทรดของ GGG ในป้าย Ctrl+C.
#[derive(Clone, Debug)]
pub enum TradeLine {
    /// ไม่ได้ถาม.
    None,
    /// กำลังถาม หรือถามไม่ได้.
    Note(String),
    Price(TradePrice),
}

/// โชว์ได้ทีละอย่างเดียว.
#[derive(Clone, Debug)]
pub enum View {
    Scan(Vec<ScanRow>),
    /// `missing` = จำนวนรูปไอคอนที่โหลดไม่ได้.
    Icons {
        rows: Vec<IconRow>,
        missing: usize,
    },
    Popup(Popup),
}

impl View {
    /// `area` = จอที่ overlay คลุมอยู่.
    pub fn screen(&self, config: &AppConfig, snapshot: &PriceSnapshot, area: Area) -> Screen {
        match self {
            View::Scan(rows) => scan_screen(rows, config),
            View::Icons { rows, missing } => icon_screen(rows, *missing, config, area),
            View::Popup(popup) => popup_screen(popup, config, snapshot, area),
        }
    }
}

fn is_dear(divine: Option<f64>) -> bool {
    divine.is_some_and(|value| value >= DEAR_DIVINE)
}

fn dear_or(divine: Option<f64>, otherwise: Tone) -> Tone {
    if is_dear(divine) { Tone::Dear } else { otherwise }
}

// ---- F9 ----

fn scan_screen(rows: &[ScanRow], config: &AppConfig) -> Screen {
    let mut lines: Vec<&OcrLine> = rows.iter().map(|row| &row.line).collect();
    lines.sort_by(|a, b| a.bounds.center_y().total_cmp(&b.bounds.center_y()));
    let found = find_rumours(&lines);
    let bounds = found.iter().map(|&(line, _)| lines[line].bounds);
    let rumours = bounds.reduce(|all, line| all.union(&line)).map(|all| RumourTable {
        x: all.right() + 40.0,
        y: all.y,
        rows: found.iter().map(|&(_, rumour)| rumour).collect(),
        thai: found.iter().any(|&(line, _)| is_thai(&lines[line].text)),
    });
    let priced = rows.iter().filter(|row| row.total(config.currency).is_some()).count();
    Screen {
        labels: rows.iter().filter_map(|row| scan_label(row, config.currency)).collect(),
        rumours,
        status: messages::scanned(rows.len(), priced, found.len(), config),
    }
}

/// ป้ายวางชิดขวาของชื่อ ใช้ได้ทั้งแบบรายการและแบบตาราง.
fn scan_label(row: &ScanRow, unit: Currency) -> Option<Label> {
    let bounds = row.line.bounds;
    let label = |text: String, tone| Label::new(bounds.right() + 8.0, bounds.center_y(), text, tone);
    // เช็คก่อนราคาปกติ: ชื่อกว้าง ๆ พวกนี้ไม่มีใน poe.ninja อยู่แล้ว
    if let Some(special) = match_special(&row.line.text) {
        let icon = Some(LabelIcon::Special(special.icon));
        return Some(Label { icon, ..label(special.text, Tone::Special(special.icon)) });
    }
    match (&row.result, row.total(unit)) {
        (Match::Found { .. }, Some(total)) => {
            let text = row.quantity.prefix() + &price(total);
            Some(label(text, dear_or(row.total(Currency::Divine), Tone::Plain)).money(unit))
        }
        (Match::Miss, _) => None,
        // รู้จักแต่ไม่มีราคา, เจมที่อ่านเลเวลไม่ครบ, หรือตรงกับหลายชื่อ
        _ => Some(label("?".to_owned(), Tone::Muted)),
    }
}

// ---- F7 ----

fn icon_screen(rows: &[IconRow], missing: usize, config: &AppConfig, area: Area) -> Screen {
    let unit = config.currency;
    let mut labels: Vec<Label> = rows.iter().map(|row| icon_label(row, unit)).collect();
    // บอกหน่วยติดกับตารางเลย ข้อความมุมซ้ายบนอยู่ไกลสายตาจนไม่มีใครเห็น
    let grid = rows.iter().map(|row| row.grid_origin).min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((left, top)) = grid {
        let (x, y) = ((left + 12.0).min(f64::from(area.width - 340)), (top - 18.0).max(16.0));
        let text = format!("{} ต่อ 1 ชิ้น · {} เปลี่ยนหน่วย", unit.name(), config.keys.currency.name);
        labels.push(Label::new(x, y, text, Tone::Plain).money(unit));
    }
    let unsure = rows.iter().filter_map(|row| row.price(unit)).any(|price| !price.certain);
    Screen { labels, rumours: None, status: messages::recognized(rows.len(), unsure, missing, config) }
}

/// ราคาต่อชิ้นที่มุมล่างซ้ายของช่อง. ลงท้าย + = รูปนี้เป็นได้หลายอย่าง ราคาอย่างน้อยเท่านี้.
fn icon_label(row: &IconRow, unit: Currency) -> Label {
    let tiny = row.bounds.w < TINY_CELL;
    let (indent, rise, size) =
        if tiny { (2.0, 5.0, LabelSize::Tiny) } else { (4.0, 10.0, LabelSize::Compact) };
    let label = |text: String, tone| {
        let (x, y) = (row.bounds.x + indent, row.bounds.bottom() - rise);
        Label { size, ..Label::new(x, y, text, tone) }
    };
    let Some(IconPrice { value, certain }) = row.price(unit) else {
        return label("?".to_owned(), Tone::Muted);
    };
    let text = compact_price(value) + if certain { "" } else { "+" };
    let otherwise = if certain { Tone::Plain } else { Tone::Unsure };
    let tone = dear_or(row.price(Currency::Divine).map(|price| price.value), otherwise);
    if tiny {
        // แคบเกินกว่าจะใส่ไอคอน หน่วยบอกไว้เหนือตารางแล้ว
        label(text.trim_start_matches('0').to_owned(), tone)
    } else {
        label(text, tone).money(unit)
    }
}

// ---- Ctrl+C ----

fn popup_screen(popup: &Popup, config: &AppConfig, snapshot: &PriceSnapshot, area: Area) -> Screen {
    let quote = &popup.quote;
    let unit = config.currency;
    let line = |lead: Option<String>, text: String, tone| Label { lead, ..Label::new(0.0, 0.0, text, tone) };
    let mut labels = Vec::new();
    match quote.total(unit) {
        Some(total) => {
            let tone = dear_or(quote.total(Currency::Divine), Tone::Plain);
            labels.push(line(Some(format!("{} · ninja", quote.title)), price(total), tone).money(unit));
            labels.extend(quote.note.map(|note| line(None, note.to_owned(), Tone::Muted)));
        }
        None => {
            let reason = quote.note.unwrap_or("?").to_owned();
            labels.push(line(Some(quote.title.clone()), reason, Tone::Muted));
        }
    }
    match &popup.trade {
        TradeLine::None => {}
        TradeLine::Note(note) => labels.push(line(Some("เทรด ·".to_owned()), note.clone(), Tone::Muted)),
        TradeLine::Price(trade) => {
            // ไม่มีอัตราแลก = โชว์เป็น divine ตามที่ได้มา
            let (value, unit) = divine_to(unit, trade.divine, snapshot)
                .map_or((trade.divine, Currency::Divine), |value| (value, unit));
            let lead = format!("เทรด · กลาง {} ชิ้นถูกสุด (ขาย {})", trade.sampled, trade.total);
            labels.push(line(Some(lead), price(value), dear_or(Some(trade.divine), Tone::Plain)).money(unit));
        }
    }
    let (cursor_x, cursor_y) = (f64::from(popup.at.0), f64::from(popup.at.1));
    let x = (cursor_x + 24.0).min(f64::from(area.width - 520)).max(8.0);
    let top = cursor_y.min(f64::from(area.height) - POPUP_LINE * labels.len() as f64).max(20.0);
    for (label, row) in labels.iter_mut().zip(0_u32..) {
        (label.x, label.y) = (x, top + POPUP_LINE * f64::from(row));
    }
    Screen { labels, rumours: None, status: messages::copied(&quote.title, config) }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::geometry::Rect;
    use crate::models::{PriceEntry, Rates};

    const AREA: Area = Area { left: 0, top: 0, width: 1920, height: 1080 };

    fn row(divines: &[Option<f64>], width: f64) -> IconRow {
        let entry = |divine| {
            let rates = Rates { divine: Some(divine), exalted: Some(divine * 100.0), chaos: None };
            PriceEntry { market: Some(rates), icon: None }
        };
        let unknown = PriceEntry { market: None, icon: None };
        let candidates =
            divines.iter().map(|divine| (Arc::from("x"), divine.map_or(unknown.clone(), entry))).collect();
        let bounds = Rect { x: 100.0, y: 200.0, w: width, h: width };
        IconRow { bounds, candidates, score: 0.9, grid_origin: (90.0, 180.0) }
    }

    fn first_label(row: IconRow) -> Label {
        let view = View::Icons { rows: vec![row], missing: 0 };
        view.screen(&AppConfig::default(), &PriceSnapshot::default(), AREA).labels.swap_remove(0)
    }

    #[test]
    fn icon_label_should_mark_prices_that_could_be_higher() {
        let label = first_label(row(&[Some(0.5), Some(0.9)], 52.0));
        assert_eq!((label.text.as_str(), label.tone), ("0.5+", Tone::Unsure));
        let label = first_label(row(&[Some(0.5), None], 52.0));
        assert_eq!((label.text.as_str(), label.tone), ("0.5+", Tone::Unsure));
    }

    #[test]
    fn icon_label_should_stand_out_from_one_divine() {
        assert_eq!(first_label(row(&[Some(1.0)], 52.0)).tone, Tone::Dear);
        assert_eq!(first_label(row(&[Some(0.99)], 52.0)).tone, Tone::Plain);
    }

    #[test]
    fn icon_label_should_drop_icon_and_leading_zero_in_small_cells() {
        let label = first_label(row(&[Some(0.5)], 26.0));
        assert_eq!((label.text.as_str(), label.icon, label.size), (".5", None, LabelSize::Tiny));
    }

    #[test]
    fn popup_should_stay_on_screen_when_cursor_is_in_the_corner() {
        let quote = ClipQuote::without_price("Mageblood", "ไม่มีราคา");
        let popup =
            Popup { quote, at: (1915, 1079), trade: TradeLine::Note("กำลังถาม".into()) };
        let screen = View::Popup(popup).screen(&AppConfig::default(), &PriceSnapshot::default(), AREA);
        let places: Vec<_> = screen.labels.iter().map(|label| (label.x, label.y)).collect();
        assert_eq!(places, [(1400.0, 1016.0), (1400.0, 1048.0)]);
    }
}
