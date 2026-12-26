//! หน้าต่าง "วิธีใช้งาน".

use std::cell::Cell;
use std::rc::Rc;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Controls::SetScrollInfo;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_NEXT, VK_PRIOR, VK_RETURN, VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GetScrollInfo, GetSystemMetrics, SB_BOTTOM, SB_LINEDOWN, SB_LINEUP, SB_PAGEDOWN,
    SB_PAGEUP, SB_THUMBTRACK, SB_TOP, SB_VERT, SCROLLBAR_COMMAND, SCROLLINFO, SIF_PAGE, SIF_POS, SIF_RANGE,
    SIF_TRACKPOS, SM_CYSCREEN, WM_COMMAND, WM_ERASEBKGND, WM_KEYDOWN, WM_MOUSEWHEEL, WM_PAINT, WM_VSCROLL,
    WS_VSCROLL,
};
use windows::core::Result;

use crate::config::KeyBindings;
use crate::geometry::Area;
use crate::log;
use crate::win::controls::{ButtonLook, Control, Kind, Place};
use crate::win::dialog;
use crate::win::surface::Surface;
use crate::win::theme::{BACKGROUND, INK, Theme};
use crate::win::window::{self, Handler, Message, client_size, repaint};

const CLOSE: i32 = 100;
const MARGIN: i32 = 28;
const TEXT_WIDTH: i32 = 470;
/// ความกว้างช่องชื่อปุ่มลัด.
const KEY_WIDTH: i32 = 110;
/// แถบล่างที่วางปุ่มปิด.
const FOOTER: i32 = 64;
const WHEEL_NOTCH: i32 = 120;

/// ย่อหน้าหนึ่งของคู่มือ.
enum Paragraph {
    Heading(String),
    Bullet(String),
    /// บรรทัดธรรมดา.
    Text(String),
    /// (ปุ่ม, ความหมาย).
    Key(&'static str, &'static str),
}

/// เปิดหน้าต่าง. ปิดตัวเองเมื่อผู้ใช้กดปิด หรือเมื่อ `owner` ปิด.
pub fn open(owner: HWND, keys: &KeyBindings, theme: &Rc<Theme>) -> Result<HWND> {
    let paragraphs = manual(keys);
    let height: i32 = paragraphs.iter().map(|paragraph| paragraph.height(theme)).sum();
    // SAFETY: อ่านขนาดจออย่างเดียว
    let screen = f64::from(unsafe { GetSystemMetrics(SM_CYSCREEN) });
    let visible = theme.px(620).min((screen * 0.85) as i32 - theme.px(FOOTER));
    let page = Rc::new(Page { theme: theme.clone(), paragraphs, height, scroll: Cell::new(0) });

    let size = (theme.px(TEXT_WIDTH + 2 * MARGIN), visible + theme.px(FOOTER));
    let window = dialog::create("วิธีใช้งาน — PoE Price Check", size, WS_VSCROLL, Some(owner), &page)?;
    let (width, height) = client_size(window);
    let button_width = theme.body.width("ปิด") + 2 * theme.px(22);
    let button_height = theme.body.line_height + 2 * theme.px(6);
    let area = Area {
        left: (width - button_width) / 2,
        top: height - (theme.px(FOOTER) + button_height) / 2,
        width: button_width,
        height: button_height,
    };
    let place = Place { area, background: BACKGROUND };
    Control::new(window, CLOSE, Kind::Button(ButtonLook::Primary), "ปิด", place, theme)?;
    page.scroll_to(window, 0);
    dialog::show(window, theme);
    Ok(window)
}

struct Page {
    theme: Rc<Theme>,
    paragraphs: Vec<Paragraph>,
    /// ความสูงของเนื้อหาทั้งหมด.
    height: i32,
    scroll: Cell<i32>,
}

impl Handler for Page {
    fn handle(&self, window: HWND, message: Message) -> Option<isize> {
        let line = self.theme.body.line_height;
        let here = self.scroll.get();
        let page = self.visible(window);
        match message.id {
            WM_PAINT => self.paint(window),
            WM_ERASEBKGND => return Some(1),
            WM_COMMAND if message.command() == CLOSE => close(window),
            WM_MOUSEWHEEL => {
                let notches = i32::from((message.wparam >> 16) as i16);
                self.scroll_to(window, here - notches * 3 * line / WHEEL_NOTCH);
            }
            WM_VSCROLL => match SCROLLBAR_COMMAND(message.command()) {
                SB_LINEUP => self.scroll_to(window, here - line),
                SB_LINEDOWN => self.scroll_to(window, here + line),
                SB_PAGEUP => self.scroll_to(window, here - page),
                SB_PAGEDOWN => self.scroll_to(window, here + page),
                SB_TOP => self.scroll_to(window, 0),
                SB_BOTTOM => self.scroll_to(window, self.height),
                SB_THUMBTRACK => self.scroll_to(window, dragged_to(window)),
                _ => {}
            },
            WM_KEYDOWN => match message.wparam as u16 {
                key if [VK_ESCAPE.0, VK_RETURN.0, VK_SPACE.0].contains(&key) => close(window),
                key if key == VK_UP.0 => self.scroll_to(window, here - line),
                key if key == VK_DOWN.0 => self.scroll_to(window, here + line),
                key if key == VK_PRIOR.0 => self.scroll_to(window, here - page),
                key if key == VK_NEXT.0 => self.scroll_to(window, here + page),
                key if key == VK_HOME.0 => self.scroll_to(window, 0),
                key if key == VK_END.0 => self.scroll_to(window, self.height),
                _ => return None,
            },
            _ => return None,
        }
        Some(0)
    }
}

impl Page {
    /// ความสูงของส่วนที่โชว์เนื้อหา.
    fn visible(&self, window: HWND) -> i32 {
        client_size(window).1 - self.theme.px(FOOTER)
    }

    fn scroll_to(&self, window: HWND, position: i32) {
        let page = self.visible(window);
        self.scroll.set(position.min(self.height - page).max(0));
        let info = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
            nMax: self.height - 1,
            nPage: page.max(0) as u32,
            nPos: self.scroll.get(),
            ..Default::default()
        };
        // SAFETY: โครงสร้างกรอกครบและหน้าต่างเป็นของเรา
        unsafe { SetScrollInfo(window, SB_VERT, &info, true) };
        repaint(window);
    }

    fn paint(&self, window: HWND) {
        window::paint(window, |dc| {
            let (width, height) = client_size(window);
            let drawn = Surface::new(width, height).and_then(|mut surface| {
                surface.clear(BACKGROUND);
                let bottom = self.visible(window);
                let mut top = -self.scroll.get();
                for paragraph in &self.paragraphs {
                    let next = top + paragraph.height(&self.theme);
                    if next > 0 && next <= bottom {
                        paragraph.draw(&mut surface, top, &self.theme);
                    }
                    top = next;
                }
                surface.copy_to(dc)
            });
            if let Err(error) = drawn {
                log!("[help] วาดไม่ได้: {error}");
            }
        });
    }
}

impl Paragraph {
    /// (ข้อความ, ระยะเยื้องจากขอบซ้าย).
    fn body(&self, theme: &Theme) -> (&str, i32) {
        match self {
            Paragraph::Heading(text) | Paragraph::Text(text) => (text, 0),
            Paragraph::Bullet(text) => (text, theme.body.width("•  ")),
            Paragraph::Key(_, text) => (text, theme.px(KEY_WIDTH)),
        }
    }

    fn height(&self, theme: &Theme) -> i32 {
        let (text, indent) = self.body(theme);
        let width = theme.px(TEXT_WIDTH) - indent;
        match self {
            Paragraph::Heading(_) => theme.px(26) + theme.heading.line_height,
            _ => theme.px(4) + theme.body.wrapped_height(text, width),
        }
    }

    fn draw(&self, surface: &mut Surface, top: i32, theme: &Theme) {
        let left = theme.px(MARGIN);
        let (text, indent) = self.body(theme);
        match self {
            Paragraph::Heading(_) => {
                surface.text(text, left, top + theme.px(20), &theme.heading, INK);
                return;
            }
            Paragraph::Bullet(_) => surface.text("•", left, top + theme.px(2), &theme.body, INK),
            Paragraph::Key(key, _) => surface.text(key, left, top + theme.px(2), &theme.body, INK),
            Paragraph::Text(_) => {}
        }
        let width = theme.px(TEXT_WIDTH) - indent;
        surface.paragraph(text, left + indent, top + theme.px(2), width, &theme.body, INK);
    }
}

fn close(window: HWND) {
    // SAFETY: หน้าต่างเป็นของ thread นี้
    let _ = unsafe { DestroyWindow(window) };
}

/// ตำแหน่งที่ผู้ใช้กำลังลากแถบเลื่อนไป (ค่าใน wparam มีแค่ 16 บิต).
fn dragged_to(window: HWND) -> i32 {
    let mut info =
        SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_TRACKPOS, ..Default::default() };
    // SAFETY: `info` เป็นของเราและบอกขนาดไว้แล้ว
    let _ = unsafe { GetScrollInfo(window, SB_VERT, &mut info) };
    info.nTrackPos
}

fn manual(keys: &KeyBindings) -> Vec<Paragraph> {
    use Paragraph::{Bullet, Heading, Key, Text};
    let (scan, icons, unit, settings) =
        (keys.toggle.name, keys.icons.name, keys.currency.name, keys.settings.name);
    let heading = |text: &str| Heading(text.to_owned());
    let bullet = |text: &str| Bullet(text.to_owned());
    let text = |text: &str| Text(text.to_owned());
    vec![
        heading("เริ่มใช้งาน"),
        text("1. ตั้งเกมเป็นโหมด Windowed หรือ Borderless"),
        text("    (ห้าม Fullscreen เด็ดขาด — ไม่งั้นจอดำ ราคาไม่ขึ้น)"),
        text("2. เปิดโปรแกรม รอมุมซ้ายบนขึ้น “พร้อม! ได้ราคา…”"),
        text("3. ในเกม เปิดกระเป๋า / stash / Ritual แล้วเลื่อนเมาส์ออกจากของ"),
        Text(format!("4. กด {icons} → ราคาขึ้นบนแต่ละช่อง (กดอีกครั้ง = ซ่อน)")),
        heading("ใช้ได้อีก 2 แบบ"),
        Bullet(format!("มีชื่อของขึ้นบนจอ เช่น รายการรางวัล แล้วกด {scan} = ราคาขึ้นข้างชื่อ")),
        text("    (เกมภาษาไทย: ถ้าราคาไม่ขึ้น ตั้ง “ภาษาในเกม” เป็นไทยในหน้าตั้งค่า)"),
        bullet("ชี้ของชิ้นเดียวแล้วกด Ctrl+C = ราคาขึ้นข้างเมาส์ แม่นที่สุด (เกมภาษาอังกฤษ / ไทย)"),
        heading("ปุ่มลัด"),
        Key(icons, "ราคาของในกระเป๋า / stash / Ritual (ดูจากรูป ใช้ได้ทุกภาษา)"),
        Key(scan, "ราคาข้างชื่อของบนจอ (เกมภาษาอังกฤษ / ไทย)"),
        Key(unit, "สลับหน่วยเงิน (divine / exalted / chaos)"),
        Key(settings, "เปิดหน้าตั้งค่า (หรือเปิดไฟล์ Settings ในโฟลเดอร์โปรแกรม)"),
        Key("Ctrl + Alt + Q", "ปิดโปรแกรม"),
        heading("เคล็ดลับ"),
        bullet("ข้อความมุมซ้ายบนหายเองใน 6 วินาที จะได้ไม่บังเกม กดปุ่มไหนก็ขึ้นใหม่"),
        Bullet(format!("เลื่อนหน้า/เปลี่ยนของ แล้วกด {scan} ใหม่ เพื่ออ่านอีกรอบ")),
        Bullet(format!("ราคาจาก {scan} / {icons} หายเองได้ — ปรับเวลาหรือปิดในหน้าตั้งค่า ช่อง “ราคาหายเอง”")),
        bullet("กดปุ่มเปิดหน้าตั้งค่าแล้วเกมถ่ายภาพหน้าจอ = ปุ่มชนกับเกม เปลี่ยน “ปุ่มเปิดหน้านี้” เป็นปุ่มอื่นได้"),
        bullet("ป้ายสีขาว = ราคาตั้งแต่ 1 divine ขึ้นไป"),
        bullet("ลีกจบเมื่อไหร่ โปรแกรมเปลี่ยนเป็นลีกใหม่ให้เอง (HC ไป HC)"),
        bullet("อยากเลือกเองก็ได้ ในช่อง “ลีก”"),
        bullet("ราคาอัปเดตเองทุก 30 นาที — อยากได้สดกด “ดึงราคาใหม่ตอนนี้”"),
        bullet("ราคายูนีค = ราคาเฉลี่ยบน poe.ninja (ไม่ดู roll / corrupt ของชิ้นจริง)"),
        Heading(format!("โหมดจำรูป {icons} (หน้าต่างที่ไม่มีชื่อ)")),
        Bullet(format!("เปิดหน้าต่าง Ritual / กระเป๋า / stash เลื่อนเมาส์ออกจากไอเทม แล้วกด {icons}")),
        bullet("ราคาขึ้นในแต่ละช่อง เป็นราคาต่อ 1 ชิ้น (กดอีกครั้ง = ซ่อน)"),
        Bullet(format!("ไอคอนหน้าตัวเลข = หน่วยเงิน กด {unit} เปลี่ยนได้ทันที")),
        bullet("ลงท้าย + = รูปนี้มีหลายแบบ ราคาอย่างน้อยเท่านี้ — กด Ctrl+C ดูตัวจริง"),
        bullet("ช่องที่ไม่มีราคา = จำไม่ได้ / rare / magic"),
        bullet("ครั้งแรกต้องโหลดรูปไอคอนก่อน (~12 MB ครั้งเดียว)"),
        heading("โหมด Ctrl+C (แม่นที่สุด)"),
        bullet("เอาเมาส์ชี้ไอเทมในเกม แล้วกด Ctrl+C — ราคาขึ้นข้างเมาส์ (หายเองใน 15 วินาที)"),
        bullet("ใช้ได้กับเกมภาษาอังกฤษและไทย"),
        bullet("รู้ชื่อ + ฐานเป๊ะ ยูนีคได้ราคาของฐานนั้นจริง (เช่น Runemastered)"),
        bullet(
            "เปิด “ถามราคาเทรดจริง” = ยูนีคจะได้ราคาจากเว็บเทรด GGG ด้วย (ค่ากลางของ 10 ชิ้นที่ซื้อได้ทันทีถูกสุด · ไม่ใช้บัญชีของคุณ)",
        ),
        heading("ราคาไม่ขึ้น? เช็คนี่"),
        bullet("เกมต้องเป็น Windowed / Borderless"),
        Bullet(format!("เกมภาษาไทยแล้ว {scan} ไม่ขึ้นราคา → ตั้ง “ภาษาในเกม” เป็นไทยในหน้าตั้งค่า")),
        bullet("ถ้าขึ้น “ดึงราคาไม่ได้” → กด “ดึงราคาใหม่ตอนนี้”"),
        bullet("ยูนีคที่ยังไม่ identify (เห็นแค่ชื่อฐาน) ตีราคาไม่ได้"),
        bullet("ของบางชนิด (เจมตัด / Precursor Tablet) ยังไม่รองรับ"),
    ]
}
