//! หน้าต่างโปร่งใสที่วาดราคาทับเกม: คลิกทะลุทุกจุด และไม่แย่งโฟกัส.

use std::cell::RefCell;
use std::rc::Rc;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::UpdateWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, HWND_TOPMOST, LWA_ALPHA, LWA_COLORKEY, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SetLayeredWindowAttributes, SetWindowPos, ShowWindow, WM_ERASEBKGND, WM_PAINT, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::Result;

use crate::expedition::Rumour;
use crate::geometry::Area;
use crate::image::Image;
use crate::log;
use crate::models::Currency;
use crate::specials::SpecialIcon;
use crate::view::{Label, LabelIcon, LabelSize, RumourTable, Screen, Tone};
use crate::win::desktop::dpi;
use crate::win::imaging::Picture;
use crate::win::surface::{Color, Edge, Font, Frame, Paint, Surface, Weight};
use crate::win::window::{self, Handler, Message, Spec, client_size};

/// สีที่ Windows ทำให้โปร่งใส 100%.
const KEY: Color = Color::hex(0x010101);
const LIGHT: Color = Color::hex(0xFDFCFC);
const DARK: Color = Color::hex(0x14090D);
const MUTED: Color = Color::hex(0xB3ABA3);
const UNSURE: Color = Color::hex(0xFFB3A4);
const CORAL: Color = Color::hex(0xE8664F);
const MIRROR: Color = Color::hex(0x7FE3FF);
const MAGEBLOOD: Color = Color::hex(0xFF9D5C);

/// ความสูงไอคอนโดยประมาณในป้ายปกติ / ป้ายเล็ก.
const ICON_HEIGHT: u32 = 22;
const SMALL_ICON_HEIGHT: u32 = 13;

const TABLE_WIDTH: i32 = 572;
const TABLE_ROW: i32 = 24;
const TABLE_PADDING: i32 = 16;
const TABLE_COLUMNS: [(i32, &str); 4] = [(0, "Rumour"), (175, "Map"), (330, "Mods"), (510, "Rating")];

pub struct Overlay {
    window: HWND,
    area: Area,
    painter: Rc<Painter>,
}

impl Overlay {
    pub fn new(area: Area, alpha: u8) -> Result<Self> {
        let painter = Rc::new(Painter::new());
        let spec = Spec {
            title: "PoE Price Check Overlay",
            style: WS_POPUP,
            ex_style: WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            area,
            parent: None,
            id: 0,
        };
        let window = window::create(&spec, &painter)?;
        let overlay = Overlay { window, area, painter };
        overlay.set_alpha(alpha);
        // SAFETY: หน้าต่างเป็นของเราและยังอยู่
        let _ = unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
        Ok(overlay)
    }

    pub fn window(&self) -> HWND {
        self.window
    }

    /// จอที่คลุมอยู่. พิกัดของป้ายทั้งหมดนับจากมุมซ้ายบนของจอนี้.
    pub fn area(&self) -> Area {
        self.area
    }

    pub fn move_to(&mut self, area: Area) {
        if area == self.area {
            return;
        }
        self.area = area;
        let Area { left, top, width, height } = area;
        // SAFETY: หน้าต่างเป็นของเราและยังอยู่
        let moved = unsafe {
            SetWindowPos(self.window, Some(HWND_TOPMOST), left, top, width, height, SWP_NOACTIVATE)
        };
        if let Err(error) = moved {
            log!("[overlay] ย้ายจอไม่ได้: {error}");
        }
    }

    /// ความทึบของทุกอย่างที่วาด.
    pub fn set_alpha(&self, alpha: u8) {
        // SAFETY: หน้าต่างเป็นของเราและมี WS_EX_LAYERED
        let set = unsafe {
            SetLayeredWindowAttributes(self.window, KEY.to_colorref(), alpha, LWA_COLORKEY | LWA_ALPHA)
        };
        if let Err(error) = set {
            log!("[overlay] ปรับความทึบไม่ได้: {error}");
        }
    }

    pub fn show(&self, screen: Screen, warning: &str) {
        let status = Status { text: screen.status, warning: warning.to_owned() };
        let Screen { labels, rumours, .. } = screen;
        self.change(|content| *content = Content { labels, rumours, status: Some(status) });
    }

    /// บรรทัดมุมซ้ายบน. `warning` ว่าง = ไม่มีคำเตือน.
    pub fn set_status(&self, text: &str, warning: &str) {
        self.change(|content| {
            content.status = Some(Status { text: text.to_owned(), warning: warning.to_owned() })
        });
    }

    pub fn hide_status(&self) {
        self.change(|content| content.status = None);
    }

    pub fn clear(&self) {
        self.change(|content| *content = Content::default());
    }

    /// วาดทันที: งานจับภาพจอที่ตามมาต้องไม่เห็นป้ายเดิม.
    fn change(&self, edit: impl FnOnce(&mut Content)) {
        edit(&mut self.painter.content.borrow_mut());
        window::repaint(self.window);
        // SAFETY: หน้าต่างเป็นของเราและยังอยู่
        let _ = unsafe { UpdateWindow(self.window) };
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        // SAFETY: เป็นเจ้าของหน้าต่างคนเดียว
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

#[derive(Default)]
struct Content {
    labels: Vec<Label>,
    rumours: Option<RumourTable>,
    status: Option<Status>,
}

struct Status {
    text: String,
    warning: String,
}

struct Painter {
    content: RefCell<Content>,
    /// ตัวเลขราคา.
    price: Font,
    compact: Font,
    tiny: Font,
    /// ข้อความนำหน้า และเนื้อหาในตาราง.
    text: Font,
    small: Font,
    icons: Icons,
    small_icons: Icons,
    /// ตัวอักษรใหญ่ขึ้นเท่าไรเทียบกับจอ 100%.
    scale: f64,
}

impl Handler for Painter {
    fn handle(&self, window: HWND, message: Message) -> Option<isize> {
        match message.id {
            WM_PAINT => window::paint(window, |dc| {
                let (width, height) = client_size(window);
                let drawn = Surface::new(width, height).and_then(|mut surface| {
                    self.draw(&mut surface, width, height)?;
                    surface.copy_to(dc)
                });
                if let Err(error) = drawn {
                    log!("[overlay] วาดไม่ได้: {error}");
                }
            }),
            // วาดทับทั้งผืนอยู่แล้ว ลบพื้นก่อนจะกะพริบ
            WM_ERASEBKGND => return Some(1),
            _ => return None,
        }
        Some(0)
    }
}

impl Painter {
    fn new() -> Self {
        let dpi = dpi();
        Painter {
            content: RefCell::default(),
            price: Font::new("Leelawadee UI", 12, Weight::Bold, dpi),
            compact: Font::new("Segoe UI", 9, Weight::Bold, dpi),
            tiny: Font::new("Segoe UI", 7, Weight::Bold, dpi),
            text: Font::new("Leelawadee UI", 11, Weight::Normal, dpi),
            small: Font::new("Leelawadee UI", 10, Weight::Normal, dpi),
            icons: Icons::load(ICON_HEIGHT),
            small_icons: Icons::load(SMALL_ICON_HEIGHT),
            scale: f64::from(dpi) / 96.0,
        }
    }

    fn draw(&self, surface: &mut Surface, width: i32, height: i32) -> Result<()> {
        let content = self.content.borrow();
        surface.clear(KEY);
        for label in &content.labels {
            self.draw_label(surface, label)?;
        }
        if let Some(table) = &content.rumours {
            self.draw_table(surface, table, width, height);
        }
        if let Some(status) = &content.status {
            self.draw_status(surface, status);
        }
        Ok(())
    }

    fn draw_label(&self, surface: &mut Surface, label: &Label) -> Result<()> {
        let (font, icons, icon_gap, pad_x, pad_y) = match label.size {
            LabelSize::Normal => (&self.price, &self.icons, 5, 9, 3),
            LabelSize::Compact => (&self.compact, &self.small_icons, 1, 4, 0),
            LabelSize::Tiny => (&self.tiny, &self.small_icons, 1, 2, -1),
        };
        let icon = label.icon.and_then(|icon| icons.get(icon));
        // ไม่มีรูป = เขียนชื่อหน่วยแทน
        let text = match label.icon {
            Some(LabelIcon::Money(unit)) if icon.is_none() => format!("{} {}", label.text, unit.name()),
            _ => label.text.clone(),
        };
        let (x, middle) = (label.x.round() as i32, label.y.round() as i32);
        let lead_width = label.lead.as_ref().map_or(0, |lead| self.text.width(lead) + 8);
        let icon_width = icon.map_or(0, |icon| icon.width() as i32 + icon_gap);
        let width = lead_width + icon_width + font.width(&text);
        let height = [
            Some(font.line_height),
            label.lead.as_ref().map(|_| self.text.line_height),
            icon.map(|icon| icon.height() as i32),
        ];
        let height = height.into_iter().flatten().fold(0, i32::max);

        let (fill, ink) = tone_colors(label.tone);
        let lead_ink = if label.tone == Tone::Dear { ink } else { LIGHT };
        draw_pill(
            surface,
            x - pad_x,
            middle - height / 2 - pad_y,
            width + 2 * pad_x,
            height + 2 * pad_y,
            fill,
        );
        if let Some(lead) = &label.lead {
            surface.text(lead, x, middle - self.text.line_height / 2, &self.text, lead_ink);
        }
        if let Some(icon) = icon {
            surface.image(icon, x + lead_width, middle - icon.height() as i32 / 2)?;
        }
        surface.text(&text, x + lead_width + icon_width, middle - font.line_height / 2, font, ink);
        Ok(())
    }

    /// `width`/`height` = ขนาดจอ: ตารางถูกดันให้อยู่ในจอเสมอ.
    fn draw_table(&self, surface: &mut Surface, table: &RumourTable, width: i32, height: i32) {
        let px = |length: i32| (f64::from(length) * self.scale).round() as i32;
        let (table_width, row_height, padding) = (px(TABLE_WIDTH), px(TABLE_ROW), px(TABLE_PADDING));
        let table_height = 2 * padding + row_height * (table.rows.len() as i32 + 1);
        let x = (table.x as i32).min(width - table_width - 8).max(8);
        let y = (table.y as i32).min(height - table_height - 8).max(8);
        let frame = Frame { x, y, width: table_width, height: table_height, radius: 16.0 };
        surface.shape(frame, Paint::solid(DARK), Edge::Hard);

        let left = x + padding;
        let mut top = y + padding;
        for (column, title) in TABLE_COLUMNS {
            surface.text(title, left + px(column), top, &self.small, MUTED);
        }
        for rumour in &table.rows {
            top += row_height;
            let Rumour { name, map, thai_name, thai_map, mods, rating, .. } = rumour;
            let (name, map) = if table.thai { (thai_name, thai_map) } else { (name, map) };
            let cells = [(*name, &self.text, LIGHT), (*map, &self.text, LIGHT), (*mods, &self.text, LIGHT)];
            let rating = (*rating, &self.price, rating_color(rating));
            for ((column, _), (text, font, color)) in
                TABLE_COLUMNS.into_iter().zip(cells.into_iter().chain([rating]))
            {
                surface.text(text, left + px(column), top, font, color);
            }
        }
    }

    fn draw_status(&self, surface: &mut Surface, status: &Status) {
        const DOT_LEFT: i32 = 20;
        const LEFT: i32 = 34;
        const PAD_X: i32 = 10;
        const PAD_Y: i32 = 5;
        const TOP: i32 = 14;
        const GAP: i32 = 12;
        let font = &self.small;
        let (message, hint) = status.text.split_once(" — ").unwrap_or((&status.text, ""));
        let parts = [("PoE Price Check", LIGHT), (message, LIGHT), (hint, MUTED)];
        let parts = parts.into_iter().filter(|(text, _)| !text.is_empty());

        let mut x = LEFT;
        let placed: Vec<(i32, &str, Color)> = parts
            .map(|(text, color)| {
                let at = x;
                x += font.width(text) + GAP;
                (at, text, color)
            })
            .collect();
        let has_warning = !status.warning.is_empty();
        let right = (x - GAP).max(LEFT + font.width(&status.warning));
        let height = font.line_height * if has_warning { 2 } else { 1 };
        draw_pill(
            surface,
            DOT_LEFT - PAD_X,
            TOP - PAD_Y,
            right - DOT_LEFT + 2 * PAD_X,
            height + 2 * PAD_Y,
            DARK,
        );
        let dot = Frame::pill(DOT_LEFT, TOP + font.line_height / 2 - 3, 6, 6);
        surface.shape(dot, Paint::solid(CORAL), Edge::Hard);
        for (at, text, color) in placed {
            surface.text(text, at, TOP, font, color);
        }
        if has_warning {
            surface.text(&status.warning, LEFT, TOP + font.line_height, font, UNSURE);
        }
    }
}

fn draw_pill(surface: &mut Surface, x: i32, y: i32, width: i32, height: i32, fill: Color) {
    let radius = (f64::from(height.min(width)) / 2.0).min(14.0);
    surface.shape(Frame { x, y, width, height, radius }, Paint::solid(fill), Edge::Hard);
}

/// (พื้น, ตัวอักษร).
fn tone_colors(tone: Tone) -> (Color, Color) {
    match tone {
        Tone::Plain => (DARK, LIGHT),
        Tone::Dear => (LIGHT, DARK),
        Tone::Unsure => (DARK, UNSURE),
        Tone::Muted => (DARK, MUTED),
        Tone::Special(SpecialIcon::Mirror) => (DARK, MIRROR),
        Tone::Special(SpecialIcon::Mageblood) => (DARK, MAGEBLOOD),
    }
}

/// ยิ่งดียิ่งเด่น.
fn rating_color(rating: &str) -> Color {
    match rating.trim() {
        "S+" | "S" => Color::hex(0xFFD24A),
        "A+" | "A" => Color::hex(0x7BE06B),
        "B+" | "B" => Color::hex(0x5AA9FF),
        "C" => Color::hex(0xE6C84A),
        "D" => Color::hex(0xE69A4A),
        "F" => Color::hex(0xE0564A),
        _ => MUTED,
    }
}

/// รูปหน่วยเงินและของพิเศษที่ฝังมากับโปรแกรม.
struct Icons(Vec<(LabelIcon, Image)>);

impl Icons {
    fn load(height: u32) -> Self {
        let files: [(LabelIcon, &[u8]); 5] = [
            (LabelIcon::Money(Currency::Divine), include_bytes!("../../img/divine.png")),
            (LabelIcon::Money(Currency::Exalted), include_bytes!("../../img/exalt.png")),
            (LabelIcon::Money(Currency::Chaos), include_bytes!("../../img/chaos.png")),
            (LabelIcon::Special(SpecialIcon::Mirror), include_bytes!("../../img/Mirror.png")),
            (LabelIcon::Special(SpecialIcon::Mageblood), include_bytes!("../../img/Mageblood.png")),
        ];
        let load = |(icon, file): (LabelIcon, &[u8])| {
            let image =
                shrunk(file, height).inspect_err(|error| log!("[overlay] เปิดรูป {icon:?} ไม่ได้: {error}"));
            Some((icon, image.ok()?))
        };
        Icons(files.into_iter().filter_map(load).collect())
    }

    fn get(&self, icon: LabelIcon) -> Option<&Image> {
        self.0.iter().find(|(known, _)| *known == icon).map(|(_, image)| image)
    }
}

/// ย่อด้วยอัตราส่วนเต็มหน่วย ให้สูงใกล้ `height` ที่สุด.
fn shrunk(file: &[u8], height: u32) -> Result<Image> {
    let picture = Picture::open(file)?;
    let (full_width, full_height) = picture.size()?;
    let step = (f64::from(full_height) / f64::from(height)).round().max(1.0) as u32;
    picture.scaled(full_width.div_ceil(step), full_height.div_ceil(step))
}
