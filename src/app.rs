//! ตัวโปรแกรม: รับปุ่มลัด สั่งงานเบื้องหลัง แล้วโชว์ผลบน overlay.
//!
//! หน้าต่างและสถานะทั้งหมดอยู่บน thread หลัก. งานช้า (เน็ต, OCR, จำรูป) ทำบน thread อื่น
//! แล้วส่งผลกลับมาเป็น [`Event`]. ทุกงานส่งผลเสมอ แม้หยุดกลางทาง ไม่งั้นจอจะค้างที่ "กำลัง…".

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HANDLE;

use crate::client::{fetch_leagues, fetch_prices};
use crate::clip_price::{ClipQuote, quote_item};
use crate::config::{AppConfig, ConfigEdit, GameLanguage};
use crate::expedition::is_header;
use crate::geometry::Area;
use crate::icon_scan::{IconIndex, IconScan, scan_icons};
use crate::icon_store::{IconStore, LoadedIcons, image_fetcher};
use crate::image::Image;
use crate::item_text::{SEPARATOR, looks_like_item, parse_item_text};
use crate::matcher::{Match, Method};
use crate::models::PriceSnapshot;
use crate::repository::{PACE, PriceRepository, retryable};
use crate::scan::{ScanRow, price_lines};
use crate::thai_names::has_thai_name;
use crate::trade::{TradeClient, TradeItem};
use crate::view::{Popup, TradeLine, View};
use crate::win::desktop::{Clipboard, Desktop};
use crate::win::http::HttpClient;
use crate::win::listener::{Hotkey, Listener, Signal};
use crate::win::message_loop::{Mailbox, dispatch_pending, wait};
use crate::win::overlay::Overlay;
use crate::win::settings::{SettingsEvent, SettingsWindow};
use crate::win::{ocr, thai_ocr};
use crate::{log, messages, report};

/// ป้าย Ctrl+C ไม่ควรค้างบังจอตอนเล่น จึงไม่ขึ้นกับที่ตั้งไว้ให้ F9/F7.
const POPUP_TIME: Duration = Duration::from_secs(15);
/// บรรทัดสถานะบังไอคอนบัฟของเกม จึงอยู่แค่พออ่านทัน.
const STATUS_TIME: Duration = Duration::from_secs(6);
/// โปรแกรมอื่นถือ clipboard ค้างแค่ชั่วครู่ ลองอ่านใหม่ได้เท่านี้ครั้ง.
const CLIPBOARD_RETRIES: u32 = 13;
/// รอสั้นก่อนแล้วเพิ่มเท่าตัวจนถึงเพดาน: ถูกถือแวบเดียวป้ายก็ยังขึ้นเร็ว ครบทุกครั้งรอรวมราว 1.5 วินาที.
const CLIPBOARD_FIRST_RETRY: Duration = Duration::from_millis(10);
const CLIPBOARD_RETRY_MAX: Duration = Duration::from_millis(150);
/// งานหยุดกลางทางเพราะบั๊ก (รายละเอียดอยู่ใน log).
const CRASHED: &str = "โปรแกรมทำงานพลาด";

/// เลขของคำสั่งแสดง/ซ่อนแต่ละครั้ง. ผลที่ถือเลขเก่ากว่าปัจจุบันมาช้าไป ให้ทิ้ง.
type Ticket = u64;

enum Event {
    Signal(Signal),
    Settings(SettingsEvent),
    Status(String),
    /// การดึงเบื้องหลังทำให้สถานะของราคาเปลี่ยน.
    PricesChanged,
    Leagues(Vec<String>),
    /// ลีกที่ใช้อยู่จบแล้ว: ย้ายไปลีกใหม่ แล้วดึงราคารอบที่หยุดไว้ต่อ.
    LeagueEnded {
        old: String,
        new: String,
        round: FetchRound,
    },
    Scanned(Ticket, Result<ScanResult, String>),
    IconsRead(Ticket, Result<IconResult, String>),
    Traded(Ticket, TradeLine),
}

struct ScanResult {
    rows: Vec<ScanRow>,
    /// ภาษาของเกมที่เพิ่งรู้จากชื่อของบนจอ (เฉพาะตอนตั้งไว้เป็นอัตโนมัติ).
    learned: Option<GameLanguage>,
}

struct IconResult {
    scan: IconScan,
    /// จำนวนรูปไอคอนที่โหลดไม่ได้.
    missing: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FetchRound {
    /// ครั้งแรกหลังเปิดโปรแกรม: เริ่ม thread ดึงซ้ำทุก 30 นาที (และลองใหม่เมื่อพลาด) ด้วย.
    First,
    Again,
}

struct ClipboardRetry {
    at: Instant,
    left: u32,
}

/// สิ่งที่โปรแกรมต้องใช้จากภายนอก.
pub struct Setup {
    pub config: AppConfig,
    /// ลีกเฉพาะรอบนี้ (`--league`) ไม่ถูกบันทึก.
    pub league: Option<String>,
    /// โฟลเดอร์ของ config, คลังไอคอน และบันทึกผลล่าสุด.
    pub folder: PathBuf,
    pub desktop: Arc<dyn Desktop>,
    pub open_settings: bool,
}

pub struct App {
    config: AppConfig,
    folder: PathBuf,
    desktop: Arc<dyn Desktop>,
    http: Arc<HttpClient>,
    repository: Arc<PriceRepository>,
    icons: Arc<Mutex<IconStore>>,
    trade: Arc<TradeClient>,

    overlay: Overlay,
    listener: Listener,
    settings: Option<SettingsWindow>,
    mailbox: Mailbox<Event>,
    events: Receiver<Event>,

    view: Option<View>,
    ticket: Ticket,
    /// เลขของป้าย Ctrl+C ที่ยังอยากได้ราคาเทรด; 0 = ไม่มี. worker อ่านก่อนส่งคำขอทุกครั้ง.
    trade_wanted: Arc<AtomicU64>,
    /// กำลังอ่านจอหรือจำรูปอยู่ (กันกดซ้อน).
    busy: bool,
    /// เวลาที่บรรทัดสถานะควรหาย (ดูข้อยกเว้นใน [`App::status_deadline`]).
    status_until: Option<Instant>,
    /// ปุ่มลัดที่จองไม่ได้ โชว์ค้างจนกว่าจะแก้.
    key_warning: String,
    /// ว่าง = ยังดึงรายชื่อลีกไม่ได้.
    leagues: Vec<String>,
    hide_at: Option<Instant>,
    clipboard_retry: Option<ClipboardRetry>,
    running: bool,
}

impl App {
    pub fn new(setup: Setup) -> Result<Self, Box<dyn std::error::Error>> {
        let Setup { config, league, folder, desktop, open_settings } = setup;
        let http = Arc::new(HttpClient::new()?);
        let (mailbox, events) = Mailbox::new();
        let league = league.unwrap_or_else(|| config.league.clone());
        let price_http = http.clone();
        let repository = PriceRepository::new(
            &league,
            Box::new(move |league, category| fetch_prices(&price_http, league, category)),
        )
        .with_cache(folder.join("prices.json"));
        let trade_http = http.clone();
        let signals = mailbox.clone();
        let mut app = App {
            overlay: Overlay::new(desktop.monitor(), config.window_alpha)?,
            listener: Listener::new(Box::new(move |signal| signals.send(Event::Signal(signal))))?,
            settings: None,
            repository: Arc::new(repository),
            icons: Arc::new(Mutex::new(IconStore::new(folder.join("icons"), image_fetcher(http.clone())))),
            trade: Arc::new(TradeClient::new(Box::new(move |request| trade_http.send(request)))),
            config,
            folder,
            desktop,
            http,
            mailbox,
            events,
            view: None,
            ticket: 0,
            trade_wanted: Arc::default(),
            busy: false,
            status_until: None,
            key_warning: String::new(),
            leagues: Vec::new(),
            hide_at: None,
            clipboard_retry: None,
            running: true,
        };
        app.bind_keys();
        app.listener.watch_clipboard(app.config.clipboard_mode);
        app.set_status(messages::first_fetch(&league));
        app.fetch(FetchRound::First, None);
        if open_settings {
            app.open_settings();
        }
        Ok(app)
    }

    /// วนจนผู้ใช้ปิดโปรแกรม. `settings_requested` = สัญญาณว่ามีการเปิดโปรแกรมซ้ำ.
    pub fn run(mut self, settings_requested: Option<HANDLE>) {
        while self.running {
            let timeout = self.next_deadline().map(|at| at.saturating_duration_since(Instant::now()));
            if wait(settings_requested, timeout) {
                self.open_settings();
            }
            let settings = self.settings.as_ref().map(SettingsWindow::window);
            dispatch_pending(|window| settings == Some(window));
            while let Ok(event) = self.events.try_recv() {
                self.handle(event);
            }
            self.run_timers(Instant::now());
        }
    }

    // ---- เวลา ----

    fn next_deadline(&self) -> Option<Instant> {
        let retry = self.clipboard_retry.as_ref().map(|retry| retry.at);
        self.hide_at.into_iter().chain(retry).chain(self.status_deadline()).min()
    }

    /// `None` = ยังหายไม่ได้: กำลังทำงานอยู่, ปุ่มลัดใช้ไม่ได้, หรือบอกเรื่องของราคาที่โชว์อยู่ (หายพร้อมราคา).
    fn status_deadline(&self) -> Option<Instant> {
        self.status_until.filter(|_| !self.busy && self.view.is_none() && self.key_warning.is_empty())
    }

    fn run_timers(&mut self, now: Instant) {
        if self.hide_at.is_some_and(|at| at <= now) {
            self.hide();
        }
        if self.status_deadline().is_some_and(|at| at <= now) {
            self.status_until = None;
            self.overlay.hide_status();
        }
        if let Some(retry) = self.clipboard_retry.take_if(|retry| retry.at <= now) {
            self.read_clipboard(retry.left);
        }
    }

    // ---- เหตุการณ์ ----

    fn handle(&mut self, event: Event) {
        match event {
            Event::Signal(Signal::Pressed(hotkey)) => match hotkey {
                Hotkey::Settings => self.open_settings(),
                Hotkey::Quit => self.running = false,
                Hotkey::Scan => self.toggle_scan(),
                Hotkey::Currency => self.cycle_currency(),
                Hotkey::Icons => self.toggle_icons(),
            },
            Event::Signal(Signal::ClipboardChanged) => {
                if self.config.clipboard_mode {
                    self.read_clipboard(CLIPBOARD_RETRIES);
                }
            }
            Event::Settings(SettingsEvent::Saved(edit)) => self.apply_settings(*edit),
            Event::Settings(SettingsEvent::Refresh) => self.refetch(),
            Event::Settings(SettingsEvent::Quit) => self.running = false,
            Event::Status(text) => self.set_status(text),
            Event::PricesChanged => self.show_price_status(),
            Event::Leagues(names) => self.leagues = names,
            Event::LeagueEnded { old, new, round } => self.leave_ended_league(old, &new, round),
            Event::Scanned(ticket, result) => self.show_scan(ticket, result),
            Event::IconsRead(ticket, result) => self.show_icons(ticket, result),
            Event::Traded(ticket, line) => {
                if ticket == self.ticket
                    && let Some(View::Popup(popup)) = &mut self.view
                {
                    popup.trade = line;
                    self.render();
                }
            }
        }
    }

    /// ทำงานช้าบน thread อื่น. `crashed` = ผลที่ส่งแทนถ้างานหยุดกลางทาง.
    fn spawn(&self, crashed: Event, work: impl FnOnce(&Mailbox<Event>) -> Option<Event> + Send + 'static) {
        let mailbox = self.mailbox.clone();
        std::thread::spawn(move || {
            // ผลของงานที่พังถูกทิ้งทั้งก้อน จึงไม่มีใครเห็นข้อมูลค้างครึ่งทาง
            let event = catch_unwind(AssertUnwindSafe(|| work(&mailbox))).unwrap_or(Some(crashed));
            if let Some(event) = event {
                mailbox.send(event);
            }
        });
    }

    // ---- สิ่งที่โชว์อยู่ ----

    fn next_ticket(&mut self) -> Ticket {
        self.ticket += 1;
        self.trade_wanted.store(0, Ordering::Relaxed);
        self.ticket
    }

    fn set_status(&mut self, text: String) {
        let text = self.with_price_age(text);
        self.overlay.set_status(&text, &self.key_warning);
        self.status_until = Some(Instant::now() + STATUS_TIME);
    }

    /// ทุกบรรทัดสถานะบอกอายุ ตราบที่ราคาจากดิสก์ยังไม่ถูกแทน.
    fn with_price_age(&self, text: String) -> String {
        match self.repository.snapshot().from_disk {
            Some(at) => messages::from_disk(at.elapsed().unwrap_or_default(), &text),
            None => text,
        }
    }

    fn show(&mut self, view: View) {
        self.view = Some(view);
        self.render();
    }

    /// วาดจากผลเดิม แล้วเริ่มนับเวลาซ่อนใหม่.
    fn render(&mut self) {
        let Some(view) = &self.view else { return };
        let mut screen = view.screen(&self.config, &self.repository.snapshot(), self.overlay.area());
        screen.status = self.with_price_age(screen.status);
        self.overlay.show(screen, &self.key_warning);
        let stays = match view {
            View::Popup(_) => POPUP_TIME,
            View::Scan(_) | View::Icons { .. } => Duration::from_secs(self.config.auto_hide.into()),
        };
        self.hide_at = (!stays.is_zero()).then(|| Instant::now() + stays);
    }

    fn hide(&mut self) {
        self.hide_at = None;
        // ผลที่ยังไม่กลับมาก็ไม่ต้องโชว์แล้ว
        self.next_ticket();
        self.view = None;
        self.overlay.clear();
    }

    /// ย้าย overlay ไปจอที่เกมอยู่.
    fn follow_game(&mut self) -> Area {
        let monitor = self.desktop.monitor();
        self.overlay.move_to(monitor);
        monitor
    }

    // ---- F9 ----

    fn toggle_scan(&mut self) {
        if self.view.is_some() {
            self.hide();
            return self.set_status(messages::hidden(&self.config));
        }
        if self.busy {
            return self.set_status(messages::BUSY.to_owned());
        }
        let monitor = self.follow_game();
        self.set_status(messages::READING.to_owned());
        self.busy = true;
        let ticket = self.next_ticket();
        let (desktop, repository) = (self.desktop.clone(), self.repository.clone());
        let language = self.config.game_language;
        self.spawn(Event::Scanned(ticket, Err(CRASHED.to_owned())), move |_| {
            let screen = desktop.capture(monitor).map_err(|error| error.to_string());
            let result = screen.and_then(|screen| read_items(&screen, language, &repository.snapshot()));
            Some(Event::Scanned(ticket, result))
        });
    }

    fn show_scan(&mut self, ticket: Ticket, result: Result<ScanResult, String>) {
        self.busy = false;
        match result {
            Err(error) => self.set_status(format!("สแกนพลาด: {error}")),
            Ok(ScanResult { rows, learned }) => {
                self.keep_report("last_scan.txt", &report::scan_report(&rows, self.config.show_unmatched));
                if ticket == self.ticket {
                    self.show(View::Scan(rows));
                }
                self.learn_language(learned);
                // เตรียมหลังโชว์ผลแล้ว ผลครั้งนี้จึงไม่ช้าลง. เกมภาษาอังกฤษไม่ต้องเสียอะไร
                if self.config.game_language == GameLanguage::Thai {
                    thai_ocr::prepare();
                }
            }
        }
    }

    /// ผู้ใช้อาจเลือกภาษาเองไประหว่างที่อ่านจออยู่ จึงเปลี่ยนเฉพาะตอนที่ยังเป็นอัตโนมัติ.
    fn learn_language(&mut self, learned: Option<GameLanguage>) {
        let Some(language) = learned.filter(|_| self.config.game_language == GameLanguage::Auto) else {
            return;
        };
        self.config.game_language = language;
        if language == GameLanguage::Thai {
            self.set_status(messages::thai_game(&self.config));
        }
        self.save_config();
    }

    // ---- F7 ----

    fn toggle_icons(&mut self) {
        if self.busy {
            return self.set_status(messages::BUSY.to_owned());
        }
        let was_showing = matches!(self.view, Some(View::Icons { .. }));
        // ล้างป้ายเดิมก่อนเสมอ ไม่งั้นป้ายของเราเองจะติดไปในภาพที่จับ
        self.hide();
        if was_showing {
            return self.set_status(messages::icons_hidden(&self.config));
        }
        let monitor = self.follow_game();
        self.set_status(messages::RECOGNIZING.to_owned());
        self.busy = true;
        let ticket = self.next_ticket();
        let (desktop, repository, icons) =
            (self.desktop.clone(), self.repository.clone(), self.icons.clone());
        self.spawn(Event::IconsRead(ticket, Err(CRASHED.to_owned())), move |mailbox| {
            // จับภาพก่อนทุกอย่าง: ผู้เล่นอาจปิดหน้าต่างไประหว่างที่โหลดรูปครั้งแรก
            let screen = desktop.capture(monitor).map_err(|error| error.to_string());
            let window = desktop.window().map(|window| relative_to(window, monitor));
            let result = screen.and_then(|screen| {
                let index = IconIndex::new(&repository.snapshot());
                let loaded = load_icons(&icons, &index, mailbox)?;
                let scan = scan_icons(&screen, &loaded.library, &index, window);
                scan.map(|scan| IconResult { scan, missing: loaded.missing })
                    .map_err(|error| error.to_string())
            });
            Some(Event::IconsRead(ticket, result))
        });
    }

    fn show_icons(&mut self, ticket: Ticket, result: Result<IconResult, String>) {
        self.busy = false;
        match result {
            Err(error) => self.set_status(format!("จำรูปไม่ได้: {error}")),
            Ok(IconResult { scan, missing }) => {
                self.keep_report("last_icons.txt", &report::icon_report(&scan));
                if ticket != self.ticket {
                    return;
                }
                if scan.rows.is_empty() {
                    self.set_status(messages::nothing_recognized(scan.layouts, missing));
                } else {
                    self.show(View::Icons { rows: scan.rows, missing });
                }
            }
        }
    }

    // ---- Ctrl+C ----

    /// อ่านเฉพาะตอนเกมอยู่หน้าสุด: ของที่ก๊อปจากโปรแกรมอื่นไม่ถูกเปิดดู.
    fn read_clipboard(&mut self, retries_left: u32) {
        self.clipboard_retry = None;
        if !self.desktop.game_in_front() {
            return;
        }
        match self.desktop.clipboard() {
            Clipboard::Text(text) => self.price_copied(&text),
            Clipboard::NotText => {}
            Clipboard::Busy => {
                let doubled = CLIPBOARD_FIRST_RETRY * (1 << (CLIPBOARD_RETRIES - retries_left));
                let at = Instant::now() + doubled.min(CLIPBOARD_RETRY_MAX);
                self.clipboard_retry = retries_left.checked_sub(1).map(|left| ClipboardRetry { at, left });
            }
        }
    }

    /// ข้อความที่ไม่ใช่ไอเทมถูกทิ้งทันที ไม่เก็บ ไม่ log.
    fn price_copied(&mut self, text: &str) {
        let Some(item) = parse_item_text(text) else {
            let from_game = text.lines().any(|line| line.starts_with(SEPARATOR));
            if from_game && !looks_like_item(text) {
                self.set_status(messages::unknown_language(&self.config));
            }
            return;
        };
        let snapshot = self.repository.snapshot();
        let quote = if snapshot.item_count() == 0 {
            ClipQuote::without_price(&item.name, messages::PRICES_NOT_READY)
        } else {
            quote_item(&snapshot, &item)
        };
        let monitor = self.follow_game();
        let (x, y) = self.desktop.cursor();
        let ticket = self.next_ticket();
        let ask_trade = quote.tradeable && self.config.trade_enabled;
        let trade =
            if ask_trade { TradeLine::Note(messages::ASKING_TRADE.to_owned()) } else { TradeLine::None };
        self.show(View::Popup(Popup { quote, at: (x - monitor.left, y - monitor.top), trade }));
        if !ask_trade {
            return;
        }

        self.trade_wanted.store(ticket, Ordering::Relaxed);
        let (trade, wanted) = (self.trade.clone(), self.trade_wanted.clone());
        let item = TradeItem {
            league: self.repository.league(),
            name: item.name,
            base: item.base_type,
            corrupted: item.corrupted,
        };
        self.spawn(Event::Traded(ticket, TradeLine::Note(CRASHED.to_owned())), move |_| {
            let still_wanted = || wanted.load(Ordering::Relaxed) == ticket;
            let line = match trade.price(&item, &snapshot, &still_wanted) {
                Ok(Some(price)) => TradeLine::Price(price),
                Ok(None) => TradeLine::Note(messages::NOBODY_SELLING.to_owned()),
                Err(error) => TradeLine::Note(error.to_string()),
            };
            Some(Event::Traded(ticket, line))
        });
    }

    // ---- ราคาและลีก ----

    /// ดึงราคาใหม่ทันที ไม่รอรอบ 30 นาที.
    fn refetch(&mut self) {
        self.set_status(messages::refetch(&self.repository.league()));
        self.fetch(FetchRound::Again, None);
    }

    /// เช็คลีก -> ดึงราคา -> บอกผลจริง. `switched_from` = ลีกที่เพิ่งย้ายออกมา (ไม่ต้องเช็คซ้ำ).
    fn fetch(&self, round: FetchRound, switched_from: Option<String>) {
        let (http, repository, config) = (self.http.clone(), self.repository.clone(), self.config.clone());
        let crashed = Event::Status(format!("ดึงราคาไม่ได้: {CRASHED}"));
        self.spawn(crashed, move |mailbox| {
            // ก่อนแตะเน็ต: เน็ตช้าหรือหลุดก็มีราคาใช้ทันที
            if round == FetchRound::First
                && let Some(snapshot) = repository.restore()
            {
                mailbox.send(Event::Status(messages::restored(&snapshot, &config)));
            }
            if switched_from.is_none()
                && let Some((old, new)) = check_leagues(&http, &repository, mailbox)
            {
                // thread หลักย้ายลีกแล้วเริ่มดึงรอบใหม่ให้ รอบนั้นจะบอกสถานะเอง
                return Some(Event::LeagueEnded { old, new, round });
            }
            let fetched = repository.fetch();
            if round == FetchRound::First {
                start_background(&http, &repository, mailbox);
            }
            let snapshot = fetched.unwrap_or_else(|| repository.snapshot());
            if snapshot.fetched_at.is_none() && snapshot.failed.is_empty() {
                // ผู้ใช้เปลี่ยนลีกระหว่างดึง การดึงของลีกใหม่จะบอกสถานะเอง
                return None;
            }
            let text =
                messages::fetched(&snapshot, &config, switched_from.as_deref(), repository.will_retry());
            Some(Event::Status(text))
        });
    }

    fn show_price_status(&mut self) {
        let snapshot = self.repository.snapshot();
        // ว่างทั้งคู่ = เพิ่งเปลี่ยนลีก การดึงของลีกใหม่จะบอกสถานะเอง
        if snapshot.fetched_at.is_some() || !snapshot.failed.is_empty() {
            let retrying = self.repository.will_retry();
            self.set_status(messages::fetched(&snapshot, &self.config, None, retrying));
        }
    }

    fn leave_ended_league(&mut self, old: String, new: &str, round: FetchRound) {
        // ไม่ตรง = ผู้ใช้เลือกลีกอื่นไปแล้วระหว่างนั้น ห้ามทับ
        let moved = self.repository.league() == old;
        if moved {
            self.repository.set_league(new);
            // ราคาที่โชว์อยู่เป็นของลีกเก่า
            self.hide();
            // `--league` ใช้เฉพาะรอบนี้ ไม่แตะ config
            if self.config.league == old {
                new.clone_into(&mut self.config.league);
                self.save_config();
            }
        }
        // ไม่ได้ย้ายก็ต้องดึงต่อ: รอบแรกเป็นตัวที่ตั้งการดึงซ้ำทุก 30 นาทีด้วย
        self.fetch(round, moved.then_some(old));
    }

    // ---- ตั้งค่า ----

    fn cycle_currency(&mut self) {
        self.config.currency = self.config.currency.next();
        self.render();
        self.set_status(messages::currency(&self.config));
        self.save_config();
    }

    fn bind_keys(&mut self) {
        self.key_warning = messages::keys_taken(&self.listener.bind(&self.config.keys));
    }

    fn open_settings(&mut self) {
        if let Some(settings) = self.settings.as_ref().filter(|settings| settings.is_open()) {
            return settings.bring_to_front();
        }
        let mailbox = self.mailbox.clone();
        let on_event = Box::new(move |event| mailbox.send(Event::Settings(event)));
        match SettingsWindow::open(self.overlay.window(), &self.config, &self.leagues, on_event) {
            Ok(settings) => self.settings = Some(settings),
            Err(error) => self.set_status(format!("เปิดหน้าตั้งค่าไม่ได้: {error}")),
        }
    }

    /// ใช้ค่าใหม่ก่อนแล้วค่อยบันทึก: บันทึกไม่ได้ก็ยังใช้ค่าใหม่ได้ในรอบนี้.
    fn apply_settings(&mut self, edit: ConfigEdit) {
        let ConfigEdit { before, after } = &edit;
        let (new_keys, new_league) = (after.keys != before.keys, after.league != before.league);
        self.config.apply(edit);
        self.overlay.set_alpha(self.config.window_alpha);
        self.listener.watch_clipboard(self.config.clipboard_mode);
        if !self.config.trade_enabled {
            self.trade_wanted.store(0, Ordering::Relaxed);
        }
        if new_keys {
            self.bind_keys();
        }
        if new_league {
            self.repository.set_league(&self.config.league);
            // ราคาที่โชว์อยู่เป็นของลีกเก่า
            self.hide();
            self.refetch();
        } else if self.view.is_some() {
            self.render();
        } else {
            self.set_status(messages::saved(&self.config));
        }
        self.save_config();
    }

    fn save_config(&mut self) {
        if let Err(error) = self.config.save(&self.folder.join("config.json")) {
            log!("[config] {error}");
            self.set_status(format!("บันทึกการตั้งค่าไม่ได้: {error}"));
        }
    }

    fn keep_report(&self, name: &str, text: &str) {
        let path: &Path = &self.folder.join(name);
        if let Err(error) = std::fs::write(path, text) {
            log!("[report] เขียน {} ไม่ได้: {error}", path.display());
        }
    }
}

/// อ่านชื่อของจากภาพที่จับมาครั้งเดียว ด้วยตัวอ่านของภาษาที่ตั้งไว้.
///
/// เกมภาษาไทยไม่ใช้ตัวอ่านอังกฤษ เพราะมันอ่านส่วนไทยของ "Exalted Orb ชั้นสูง" ไม่ออก จนเสี่ยงได้ราคาของ
/// "Exalted Orb" ซึ่งเป็นคนละชิ้น.
fn read_items(
    screen: &Image,
    language: GameLanguage,
    snapshot: &PriceSnapshot,
) -> Result<ScanResult, String> {
    let english = || ocr::read_lines(screen).map(|lines| price_lines(snapshot, lines));
    let thai = || thai_ocr::read_lines(screen).map(|lines| price_lines(snapshot, lines));
    match language {
        GameLanguage::English => Ok(ScanResult { rows: english()?, learned: None }),
        GameLanguage::Thai => Ok(ScanResult { rows: thai()?, learned: None }),
        GameLanguage::Auto => {
            let rows = english()?;
            if matched(&rows, |key, _| has_thai_name(key)) || shows_rumours(&rows) {
                // เกมภาษาไทยจะเขียนชื่อนี้เป็นภาษาไทย
                return Ok(ScanResult { rows, learned: Some(GameLanguage::English) });
            }
            // ชื่อที่เจอ (ถ้ามี) เขียนเหมือนกันทั้งสองภาษา เช่น Chaos Orb
            match thai() {
                Ok(rows)
                    if matched(&rows, |_, method| matches!(method, Method::Thai(_)))
                        || shows_rumours(&rows) =>
                {
                    Ok(ScanResult { rows, learned: Some(GameLanguage::Thai) })
                }
                Ok(_) => Ok(ScanResult { rows, learned: None }),
                Err(error) => {
                    log!("[ocr] {error}");
                    Ok(ScanResult { rows, learned: None })
                }
            }
        }
    }
}

/// มีหัวข้อของหน้าต่างข่าวลือ ซึ่งเขียนต่างกันตามภาษา.
fn shows_rumours(rows: &[ScanRow]) -> bool {
    rows.iter().any(|row| is_header(&row.line.text))
}

fn matched(rows: &[ScanRow], wanted: impl Fn(&str, Method) -> bool) -> bool {
    rows.iter().any(|row| matches!(&row.result, Match::Found { key, method, .. } if wanted(key, *method)))
}

/// พิกัดของเดสก์ท็อปรวม -> พิกัดในภาพของจอ `monitor`.
fn relative_to(area: Area, monitor: Area) -> Area {
    Area { left: area.left - monitor.left, top: area.top - monitor.top, ..area }
}

/// คลังไอคอนของราคาชุดนี้. ครั้งแรกสุดต้องโหลดรูปก่อน (~12 MB).
fn load_icons(
    store: &Mutex<IconStore>,
    index: &IconIndex,
    mailbox: &Mailbox<Event>,
) -> Result<LoadedIcons, String> {
    if index.icons.is_empty() {
        return Err("ยังไม่มีราคา — รอดึงราคาให้เสร็จก่อน".to_owned());
    }
    let mut store = store.lock().unwrap_or_else(PoisonError::into_inner);
    let progress = |done, total| mailbox.send(Event::Status(messages::loading_icons(done, total)));
    let loaded = store.load(&index.icons, progress).map_err(|error| error.to_string())?;
    if loaded.library.is_empty() {
        return Err("โหลดรูปไอคอนไม่ได้ — เช็คเน็ต แล้วกดใหม่".to_owned());
    }
    Ok(loaded)
}

fn start_background(http: &Arc<HttpClient>, repository: &Arc<PriceRepository>, mailbox: &Mailbox<Event>) {
    let (http, prices, events) = (http.clone(), repository.clone(), mailbox.clone());
    let before_retry = move || {
        if !prices.league_unchecked() {
            return true;
        }
        let Some((old, new)) = check_leagues(&http, &prices, &events) else { return true };
        events.send(Event::LeagueEnded { old, new, round: FetchRound::Again });
        false
    };
    let events = mailbox.clone();
    repository.start_auto_refresh(PACE, before_retry, move || events.send(Event::PricesChanged));
}

/// เติมรายชื่อลีก และเช็คว่าลีกที่ใช้อยู่จบหรือยัง. คืน (ลีกเดิม, ลีกปัจจุบันประเภทเดียวกัน) ถ้าควรย้าย.
/// พลาดได้ไม่เป็นไร ใช้ลีกเดิมต่อ แล้ว thread เบื้องหลังจะเช็คใหม่.
fn check_leagues(
    http: &HttpClient,
    repository: &PriceRepository,
    mailbox: &Mailbox<Event>,
) -> Option<(String, String)> {
    let index = fetch_leagues(http).inspect_err(|error| log!("[leagues] {error}"));
    repository.set_league_unchecked(index.as_ref().is_err_and(|error| retryable(error)));
    let index = index.ok()?;
    mailbox.send(Event::Leagues(index.names()));
    let old = repository.league();
    let new = index.successor(&old)?.to_owned();
    Some((old, new))
}
