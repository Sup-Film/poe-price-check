//! หน้าต่างตั้งค่า.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, ES_AUTOHSCROLL, GetWindowTextLengthW, GetWindowTextW, HMENU, HWND_TOP,
    IDCANCEL, IDOK, IsWindow, SWP_NOMOVE, SWP_NOSIZE, SendMessageW, SetWindowPos, SetWindowTextW,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_COMMAND, WM_ERASEBKGND, WM_PAINT, WM_SETFONT, WS_CHILD,
    WS_CLIPSIBLINGS, WS_TABSTOP, WS_VISIBLE,
};
use windows::core::{HSTRING, Result, w};

use crate::config::{AUTO_HIDE_CHOICES, AppConfig, ConfigEdit, GameLanguage, KeyBindings};
use crate::geometry::Area;
use crate::image::Image;
use crate::keys::Key;
use crate::leagues::DEFAULT_LEAGUE;
use crate::log;
use crate::models::Currency;
use crate::win::controls::{ButtonLook, Control, Kind, Place};
use crate::win::imaging::Picture;
use crate::win::surface::{Color, Edge, Font, Frame, Paint, Surface};
use crate::win::theme::{BACKGROUND, CARD, CORAL, DANGER, INK, LINE, MUTED, OK, Theme};
use crate::win::window::{self, Handler, Message, client_size, repaint};
use crate::win::{dialog, help, menu, shell};

// ---- แบบของหน้า (พิกเซลที่จอ 100%) ----

const SIZE: (i32, i32) = (788, 620);
/// (ซ้าย, บน, กว้าง, สูง).
const HERO: (i32, i32, i32, i32) = (16, 4, 756, 116);
const CARDS: [(i32, i32, i32, i32); 4] =
    [(16, 133, 372, 224), (400, 133, 372, 224), (16, 369, 372, 156), (400, 369, 372, 156)];
/// ขอบซ้ายของเนื้อหาในการ์ดซ้าย / ขวา.
const COLUMN: [i32; 2] = [36, 420];
/// ขอบขวาของเนื้อหาในการ์ดซ้าย / ขวา.
const COLUMN_END: [i32; 2] = [368, 752];
const FOOTER: i32 = 558;
const CREDITS: i32 = 593;
const CORNER: i32 = 16;
const LEAGUE_FIELD: (i32, i32) = (228, 199);
const LANGUAGE_ROW: i32 = 281;
const REFRESH_ROW: i32 = 325;

const FIRST_CONTROL: i32 = 100;
const LEAGUE_EDIT: i32 = 90;

/// สิ่งที่ผู้ใช้สั่งจากหน้าต่างนี้.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingsEvent {
    Saved(Box<ConfigEdit>),
    Refresh,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeySlot {
    Scan,
    Icons,
    Currency,
    Settings,
}

impl KeySlot {
    fn of(self, keys: &mut KeyBindings) -> &mut Key {
        match self {
            KeySlot::Scan => &mut keys.toggle,
            KeySlot::Icons => &mut keys.icons,
            KeySlot::Currency => &mut keys.currency,
            KeySlot::Settings => &mut keys.settings,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Help,
    PickLeague,
    Use(Currency),
    Play(GameLanguage),
    Refresh,
    PickKey(KeySlot),
    Opacity,
    PickAutoHide,
    ToggleClipboard,
    ToggleTrade,
    Quit,
    Cancel,
    Save,
    Support,
}

pub struct SettingsWindow {
    window: HWND,
}

impl SettingsWindow {
    /// `leagues` ว่าง = ยังดึงรายชื่อลีกไม่ได้ ใช้รายชื่อสำรอง.
    pub fn open(
        owner: HWND,
        config: &AppConfig,
        leagues: &[String],
        on_event: Box<dyn Fn(SettingsEvent)>,
    ) -> Result<Self> {
        let theme = Rc::new(Theme::new());
        let form = Rc::new(Form {
            art: hero_art(&theme)?,
            opened: config.clone(),
            draft: RefCell::new(config.clone()),
            leagues: league_choices(leagues, &config.league),
            on_event,
            controls: OnceCell::new(),
            league_edit: Cell::default(),
            help: Cell::default(),
            keys_clash: Cell::new(false),
            refreshing: Cell::new(false),
            theme: theme.clone(),
        });
        let size = (theme.px(SIZE.0), theme.px(SIZE.1));
        let window =
            dialog::create("PoE Price Check — ตั้งค่า", size, WINDOW_STYLE::default(), Some(owner), &form)?;
        form.fill(window).inspect_err(|_| close(window))?;
        dialog::show(window, &theme);
        Ok(SettingsWindow { window })
    }

    pub fn window(&self) -> HWND {
        self.window
    }

    /// ผู้ใช้ยังไม่ได้ปิดหน้าต่าง.
    pub fn is_open(&self) -> bool {
        // SAFETY: ถามได้แม้ handle ถูกปิดไปแล้ว
        unsafe { IsWindow(Some(self.window)) }.as_bool()
    }

    pub fn bring_to_front(&self) {
        dialog::bring_to_front(self.window);
    }
}

struct Form {
    theme: Rc<Theme>,
    /// ภาพแถบบน.
    art: Image,
    opened: AppConfig,
    /// ค่าที่กำลังแก้ ยังไม่บันทึก.
    draft: RefCell<AppConfig>,
    leagues: Vec<String>,
    on_event: Box<dyn Fn(SettingsEvent)>,
    /// ลำดับ = ลำดับการกด Tab.
    controls: OnceCell<Vec<(Action, Control)>>,
    league_edit: Cell<HWND>,
    help: Cell<HWND>,
    keys_clash: Cell<bool>,
    refreshing: Cell<bool>,
}

impl Handler for Form {
    fn handle(&self, window: HWND, message: Message) -> Option<isize> {
        match message.id {
            WM_PAINT => window::paint(window, |dc| {
                let drawn = self.draw(client_size(window)).and_then(|surface| surface.copy_to(dc));
                if let Err(error) = drawn {
                    log!("[settings] วาดไม่ได้: {error}");
                }
            }),
            WM_ERASEBKGND => return Some(1),
            WM_COMMAND => self.run(window, self.action(message.command())?),
            _ => return None,
        }
        Some(0)
    }
}

impl Form {
    // ---- สร้างชิ้นส่วน ----

    fn fill(&self, window: HWND) -> Result<()> {
        let theme = &self.theme;
        let middle = |y: i32, height: i32| theme.px(y) - height / 2;
        let button_height = theme.body.line_height + 2 * theme.px(6);
        let field_height = theme.body.line_height + 2 * theme.px(5);
        let mut controls: Vec<(Action, Control)> = Vec::new();
        let mut add = |action: Action, kind: Kind, text: &str, area: Area, background: Color| -> Result<()> {
            let id = FIRST_CONTROL + controls.len() as i32;
            let place = Place { area, background };
            controls.push((action, Control::new(window, id, kind, text, place, theme)?));
            Ok(())
        };
        // ปุ่มที่กว้างตามข้อความ โดยขอบซ้ายหรือขอบขวาอยู่ที่กำหนด
        let sized = |text: &str, font: &Font, padding: i32, y: i32| Area {
            left: 0,
            top: middle(y, button_height),
            width: font.width(text) + 2 * theme.px(padding),
            height: button_height,
        };
        let from_left = |x: i32, area: Area| Area { left: theme.px(x), ..area };
        let to_right = |end: i32, area: Area| Area { left: end - area.width, ..area };
        // ช่องเลือกชิดขวาของการ์ด
        let field = |column: usize, width: i32, y: i32| {
            let area =
                Area { left: 0, top: middle(y, field_height), width: theme.px(width), height: field_height };
            to_right(theme.px(COLUMN_END[column]), area)
        };

        let outline = Kind::Button(ButtonLook::Outline);
        let help = to_right(theme.px(COLUMN_END[1]), sized("วิธีใช้งาน", &theme.body, 18, HERO.1 + 32));
        add(Action::Help, outline, "วิธีใช้งาน", help, self.art_color(help))?;

        let league = field(0, LEAGUE_FIELD.0, LEAGUE_FIELD.1);
        add(Action::PickLeague, Kind::Field, "", league, CARD)?;
        let mut end = theme.px(COLUMN_END[0]);
        let mut choices = Currency::ALL.map(|unit| (unit, capitalized(unit.name()), Area::default()));
        for (_, name, area) in choices.iter_mut().rev() {
            *area = to_right(end, sized(name, &theme.body, 12, 240));
            end = area.left - theme.px(6);
        }
        for (unit, name, area) in &choices {
            add(Action::Use(*unit), Kind::Choice, name, *area, CARD)?;
        }
        let mut end = theme.px(COLUMN_END[0]);
        for language in GameLanguage::ALL.into_iter().rev() {
            let name = language_label(language);
            let area = to_right(end, sized(name, &theme.body, 12, LANGUAGE_ROW));
            end = area.left - theme.px(6);
            add(Action::Play(language), Kind::Choice, name, area, CARD)?;
        }
        let text = "ดึงราคาใหม่ตอนนี้";
        let refresh = from_left(COLUMN[0], sized(text, &theme.body, 18, REFRESH_ROW));
        add(Action::Refresh, outline, text, refresh, CARD)?;

        for (y, (_, slot)) in KEY_ROWS {
            add(Action::PickKey(slot), Kind::Field, "", field(1, 108, y), CARD)?;
        }
        let slider = Area { left: theme.px(178), width: theme.px(150), ..field(0, 150, 432) };
        add(Action::Opacity, Kind::Slider, "ความทึบ", slider, CARD)?;
        add(Action::PickAutoHide, Kind::Field, "", field(0, 196, 467), CARD)?;
        let switch = |y: i32| field(1, COLUMN_END[1] - COLUMN[1], y);
        add(Action::ToggleClipboard, Kind::Switch, "เปิดโหมด Ctrl+C", switch(432), CARD)?;
        add(Action::ToggleTrade, Kind::Switch, "ถามราคาเทรดจริง", switch(481), CARD)?;

        let text = "ปิดโปรแกรม (Ctrl+Alt+Q)";
        let quit = from_left(HERO.0, sized(text, &theme.body, 20, FOOTER));
        add(Action::Quit, Kind::Button(ButtonLook::Danger), text, quit, BACKGROUND)?;
        let save = to_right(theme.px(HERO.0 + HERO.2), sized("บันทึก", &theme.body, 22, FOOTER));
        let cancel = to_right(save.left - theme.px(8), sized("ยกเลิก", &theme.body, 18, FOOTER));
        add(Action::Cancel, outline, "ยกเลิก", cancel, BACKGROUND)?;
        add(Action::Save, Kind::Button(ButtonLook::Primary), "บันทึก", save, BACKGROUND)?;
        let text = "สนับสนุนผู้พัฒนา: สมัครสมาชิกช่อง Nokranger (YouTube)";
        let support = from_left(HERO.0, sized(text, &theme.small, 20, CREDITS));
        add(Action::Support, Kind::Button(ButtonLook::Quiet), text, support, BACKGROUND)?;

        self.league_edit.set(self.create_league_edit(window, league)?);
        // สร้างครั้งเดียวตอนเปิดหน้าต่าง
        let _ = self.controls.set(controls);
        self.show_draft();
        Ok(())
    }

    /// ช่องพิมพ์ชื่อลีก วางทับช่องเลือก เหลือลูกศรด้านขวาไว้กดเปิดเมนู.
    fn create_league_edit(&self, window: HWND, field: Area) -> Result<HWND> {
        let theme = &self.theme;
        let height = theme.body.line_height;
        let (left, top) = (field.left + theme.px(12), field.top + (field.height - height) / 2);
        let style =
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS | WINDOW_STYLE(ES_AUTOHSCROLL as u32);
        let menu = HMENU(LEAGUE_EDIT as usize as *mut _);
        // SAFETY: หน้าต่างลูกของเรา; ฟอนต์อยู่ใน theme ซึ่งอยู่นานกว่าหน้าต่าง
        unsafe {
            let edit = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("EDIT"),
                &HSTRING::from(&self.opened.league),
                style,
                left,
                top,
                field.width - theme.px(12 + 28),
                height,
                Some(window),
                Some(menu),
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?;
            let font = WPARAM(theme.body.handle().0 as usize);
            SendMessageW(edit, WM_SETFONT, Some(font), Some(LPARAM(1)));
            SetWindowPos(edit, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE)?;
            Ok(edit)
        }
    }

    // ---- สั่งงาน ----

    fn action(&self, id: i32) -> Option<Action> {
        // Enter / Esc ที่ไม่ได้อยู่บนปุ่ม
        if id == IDOK.0 {
            return Some(Action::Save);
        }
        if id == IDCANCEL.0 {
            return Some(Action::Cancel);
        }
        let index = usize::try_from(id - FIRST_CONTROL).ok()?;
        self.controls.get()?.get(index).map(|(action, _)| *action)
    }

    fn run(&self, window: HWND, action: Action) {
        match action {
            Action::Help => self.open_help(window),
            Action::PickLeague => {
                let current = self.leagues.iter().position(|league| *league == self.typed_league());
                if let Some(index) = self.choose(action, &self.leagues, current) {
                    // SAFETY: ช่องพิมพ์เป็นของหน้าต่างนี้
                    let _ = unsafe {
                        SetWindowTextW(self.league_edit.get(), &HSTRING::from(&self.leagues[index]))
                    };
                }
            }
            Action::Use(unit) => self.draft.borrow_mut().currency = unit,
            Action::Play(language) => self.draft.borrow_mut().game_language = language,
            Action::Refresh => {
                self.refreshing.set(true);
                repaint(window);
                (self.on_event)(SettingsEvent::Refresh);
            }
            Action::PickKey(slot) => {
                let names = Key::ALL.map(|key| key.name.to_owned());
                let current = *slot.of(&mut self.draft.borrow_mut().keys);
                let current = Key::ALL.iter().position(|key| *key == current);
                if let Some(index) = self.choose(action, &names, current) {
                    *slot.of(&mut self.draft.borrow_mut().keys) = Key::ALL[index];
                }
            }
            Action::Opacity => {
                if let Some(slider) = self.control(action) {
                    self.draft.borrow_mut().window_alpha = slider.value();
                }
                repaint(window);
            }
            Action::PickAutoHide => {
                let current = self.draft.borrow().auto_hide;
                let mut choices = AUTO_HIDE_CHOICES.to_vec();
                choices.push(self.opened.auto_hide);
                choices.sort_unstable();
                choices.dedup();
                let labels: Vec<String> = choices.iter().map(|&seconds| hide_label(seconds)).collect();
                let current = choices.iter().position(|&seconds| seconds == current);
                if let Some(index) = self.choose(action, &labels, current) {
                    self.draft.borrow_mut().auto_hide = choices[index];
                }
            }
            Action::ToggleClipboard => {
                let mut draft = self.draft.borrow_mut();
                draft.clipboard_mode = !draft.clipboard_mode;
            }
            Action::ToggleTrade => {
                let mut draft = self.draft.borrow_mut();
                draft.trade_enabled = !draft.trade_enabled;
            }
            Action::Quit => {
                close(window);
                (self.on_event)(SettingsEvent::Quit);
                return;
            }
            Action::Cancel => return close(window),
            Action::Save => return self.save(window),
            Action::Support => shell::open_support_page(),
        }
        self.show_draft();
    }

    fn save(&self, window: HWND) {
        let mut after = self.draft.borrow().clone();
        if after.keys.has_duplicates() {
            self.keys_clash.set(true);
            return repaint(window);
        }
        let league = self.typed_league();
        if !league.is_empty() {
            after.league = league;
        }
        close(window);
        let edit = ConfigEdit { before: self.opened.clone(), after };
        (self.on_event)(SettingsEvent::Saved(Box::new(edit)));
    }

    fn open_help(&self, window: HWND) {
        let opened = self.help.get();
        // SAFETY: ถามได้แม้ handle ถูกปิดไปแล้ว
        if !opened.is_invalid() && unsafe { IsWindow(Some(opened)) }.as_bool() {
            return dialog::bring_to_front(opened);
        }
        match help::open(window, &self.opened.keys, &self.theme) {
            Ok(help) => self.help.set(help),
            Err(error) => log!("[help] เปิดไม่ได้: {error}"),
        }
    }

    /// เปิดเมนูใต้ช่องที่กด.
    fn choose(&self, action: Action, options: &[String], current: Option<usize>) -> Option<usize> {
        let field = self.control(action)?.window();
        menu::choose(field, client_size(field), options, current)
    }

    fn control(&self, action: Action) -> Option<&Control> {
        self.controls.get()?.iter().find(|(known, _)| *known == action).map(|(_, control)| control)
    }

    fn typed_league(&self) -> String {
        let edit = self.league_edit.get();
        // SAFETY: ช่องพิมพ์เป็นของหน้าต่างนี้ และ buffer เผื่อศูนย์ปิดท้ายแล้ว
        let text = unsafe {
            let mut text = vec![0; GetWindowTextLengthW(edit).max(0) as usize + 1];
            let length = GetWindowTextW(edit, &mut text);
            String::from_utf16_lossy(&text[..length.max(0) as usize])
        };
        text.trim().to_owned()
    }

    /// ให้ทุกชิ้นส่วนโชว์ค่าตามที่กำลังแก้.
    fn show_draft(&self) {
        let draft = &mut *self.draft.borrow_mut();
        for (action, control) in self.controls.get().into_iter().flatten() {
            match *action {
                Action::Use(unit) => control.set_on(unit == draft.currency),
                Action::Play(language) => control.set_on(language == draft.game_language),
                Action::PickKey(slot) => control.set_text(slot.of(&mut draft.keys).name),
                Action::Opacity => control.set_value(draft.window_alpha),
                Action::PickAutoHide => control.set_text(&hide_label(draft.auto_hide)),
                Action::ToggleClipboard => control.set_on(draft.clipboard_mode),
                Action::ToggleTrade => control.set_on(draft.trade_enabled),
                _ => {}
            }
        }
    }

    // ---- วาดพื้น ----

    fn draw(&self, (width, height): (i32, i32)) -> Result<Surface> {
        let theme = &self.theme;
        let mut surface = Surface::new(width, height)?;
        surface.clear(BACKGROUND);
        self.draw_hero(&mut surface)?;
        let radius = f64::from(theme.px(CORNER));
        for (x, y, width, height) in CARDS.map(|card| self.scaled(card)) {
            let frame = Frame { x, y, width, height, radius };
            surface.shape(frame, Paint::outlined(CARD, LINE, theme.hairline()), Edge::Smooth);
        }

        let mut left = |text: &str, x: i32, y: i32, font: &Font, color: Color| {
            surface.text(text, theme.px(x), theme.px(y) - font.line_height / 2, font, color);
        };
        let [first, second] = COLUMN;
        left("ราคา", first, 160, &theme.section, INK);
        left("ลีก", first, LEAGUE_FIELD.1, &theme.body, INK);
        left("หน่วยเงิน", first, 240, &theme.body, INK);
        left("ภาษาในเกม", first, LANGUAGE_ROW, &theme.body, INK);
        left("ปุ่มลัด", second, 160, &theme.section, INK);
        for (y, (label, _)) in KEY_ROWS {
            left(label, second, y, &theme.body, INK);
        }
        left("การแสดงผล", first, 397, &theme.section, INK);
        left("ความทึบ", first, 432, &theme.body, INK);
        left("ราคาหายเอง", first, 467, &theme.body, INK);
        left("ราคาตอนกด Ctrl+C", second, 397, &theme.section, INK);
        left("กดบนไอเทมในเกม ราคาขึ้นข้างเมาส์", second, 451, &theme.small, MUTED);
        left("เฉพาะยูนีค ต่อเน็ตไป pathofexile.com เพิ่ม", second, 500, &theme.small, MUTED);

        let mut right = |text: &str, end: i32, y: i32, font: &Font, color: Color| {
            surface.text(text, end - font.width(text), theme.px(y) - font.line_height / 2, font, color);
        };
        let first_end = theme.px(COLUMN_END[0]);
        let opacity = f64::from(self.draft.borrow().window_alpha) / 255.0 * 100.0;
        right(&format!("{opacity:.0}%"), first_end, 432, &theme.body, MUTED);
        if self.refreshing.get() {
            right("กำลังดึงราคาใหม่…", first_end, REFRESH_ROW, &theme.body, OK);
        }
        if self.keys_clash.get()
            && let Some(cancel) = self.control(Action::Cancel)
        {
            let save_width = theme.body.width("บันทึก") + 2 * theme.px(22);
            let end = theme.px(HERO.0 + HERO.2 - 8 - 14) - save_width - client_size(cancel.window()).0;
            right("ปุ่มลัดซ้ำกัน — เลือกไม่ให้ซ้ำ", end, FOOTER, &theme.body, DANGER);
        }
        right("ข้อมูลราคาจาก poe.ninja", theme.px(HERO.0 + HERO.2), CREDITS, &theme.small, MUTED);
        Ok(surface)
    }

    fn draw_hero(&self, surface: &mut Surface) -> Result<()> {
        const WHITE: Color = Color::hex(0xFFFFFF);
        const TAG: Color = Color::hex(0xD9B8B4);
        let theme = &self.theme;
        let (x, y, width, height) = self.scaled(HERO);
        surface.image(&self.art, x, y)?;
        let frame = Frame { x, y, width, height, radius: f64::from(theme.px(CORNER)) };
        surface.cut_corners(frame, BACKGROUND);

        let (left, middle) = (x + theme.px(24), y + theme.px(32));
        surface.text("PoE Price Check", left, middle - theme.strong.line_height / 2, &theme.strong, WHITE);
        let end = left + theme.strong.width("PoE Price Check");
        let dot = theme.px(7);
        let dot = Frame::pill(end + theme.px(5), middle + theme.px(3) - dot / 2, dot, dot);
        surface.shape(dot, Paint::solid(CORAL), Edge::Smooth);
        let version = concat!("v", env!("CARGO_PKG_VERSION"));
        surface.text(version, end + theme.px(22), middle - theme.small.line_height / 2, &theme.small, TAG);
        let title = y + theme.px(78) - theme.title.line_height / 2;
        surface.text("ตั้งค่า", left - theme.px(1), title, &theme.title, WHITE);
        Ok(())
    }

    fn scaled(&self, (x, y, width, height): (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
        let px = |length| self.theme.px(length);
        (px(x), px(y), px(width), px(height))
    }

    /// สีของภาพแถบบนใต้ปุ่ม: มุมปุ่มโปร่งใสไม่ได้ จึงทาสีเดียวกับภาพ (ภาพมืดเกือบเรียบตรงนั้น).
    fn art_color(&self, button: Area) -> Color {
        let (x, y, ..) = self.scaled(HERO);
        let column = (button.left + button.width / 2 - x) as usize;
        let row = (button.top + button.height / 2 - y) as usize;
        let [blue, green, red] =
            self.art.bgr(column.min(self.art.width() - 1), row.min(self.art.height() - 1));
        Color { red, green, blue }
    }
}

/// (กึ่งกลางแนวตั้ง, (ป้าย, ปุ่มที่ตั้ง)).
const KEY_ROWS: [(i32, (&str, KeySlot)); 4] = [
    (199, ("ปุ่มแสดง/ซ่อน", KeySlot::Scan)),
    (239, ("ปุ่มจำรูปในช่อง", KeySlot::Icons)),
    (279, ("ปุ่มสลับหน่วยเงิน", KeySlot::Currency)),
    (319, ("ปุ่มเปิดหน้านี้", KeySlot::Settings)),
];

fn close(window: HWND) {
    // SAFETY: หน้าต่างเป็นของ thread นี้
    let _ = unsafe { DestroyWindow(window) };
}

/// ภาพแถบบนที่กว้างเท่าแถบพอดี เอาส่วนล่าง.
fn hero_art(theme: &Theme) -> Result<Image> {
    let picture = Picture::open(include_bytes!("../../img/hero.png"))?;
    let (full_width, full_height) = picture.size()?;
    let (width, height) = (theme.px(HERO.2), theme.px(HERO.3));
    let scaled = picture.scaled(width as u32, (width as u32 * full_height).div_ceil(full_width))?;
    let top = scaled.height() as i32 - height;
    Ok(scaled.crop(Area { left: 0, top, width, height }))
}

fn league_choices(leagues: &[String], current: &str) -> Vec<String> {
    let mut choices = leagues.to_vec();
    if choices.is_empty() {
        let hardcore = format!("HC {DEFAULT_LEAGUE}");
        choices = vec![DEFAULT_LEAGUE.to_owned(), hardcore, "Standard".to_owned(), "Hardcore".to_owned()];
    }
    if !choices.iter().any(|league| league == current) {
        choices.insert(0, current.to_owned());
    }
    choices
}

fn language_label(language: GameLanguage) -> &'static str {
    match language {
        GameLanguage::Auto => "อัตโนมัติ",
        GameLanguage::English => "English",
        GameLanguage::Thai => "ไทย",
    }
}

fn hide_label(seconds: u32) -> String {
    if seconds == 0 {
        "ไม่หายเอง (กดปุ่มซ้ำ)".to_owned()
    } else {
        format!("{seconds} วินาที")
    }
}

fn capitalized(name: &str) -> String {
    let (first, rest) = name.split_at(1);
    first.to_uppercase() + rest
}
