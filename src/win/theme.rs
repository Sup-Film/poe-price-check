//! สี ฟอนต์ และสัดส่วนของหน้าต่างตั้งค่า / วิธีใช้งาน: พื้นขาวอุ่น การ์ดมุมโค้ง ปุ่มทรงแคปซูล.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DwmSetWindowAttribute};

use crate::win::desktop::dpi;
use crate::win::icon::Icon;
use crate::win::surface::{Color, Font, Weight};

pub const BACKGROUND: Color = Color::hex(0xFDFCFC);
pub const CARD: Color = Color::hex(0xFFFFFF);
pub const INK: Color = Color::hex(0x000000);
pub const INK_HOVER: Color = Color::hex(0x33302D);
pub const MUTED: Color = Color::hex(0x777169);
/// พื้นตอนเมาส์ชี้.
pub const SOFT: Color = Color::hex(0xF5F3F1);
pub const LINE: Color = Color::hex(0xEBE8E4);
pub const FIELD_LINE: Color = Color::hex(0xD6D1CA);
/// จุดเน้นเดียวของหน้า + วงโฟกัส.
pub const CORAL: Color = Color::hex(0xE8664F);
pub const DANGER: Color = Color::hex(0xC0392B);
pub const OK: Color = Color::hex(0x2D7D2D);

/// มีตัวไทยในตัว และมีในทุก Windows 10/11.
const FAMILY: &str = "Leelawadee UI";
const LIGHT_FAMILY: &str = "Leelawadee UI Semilight";

pub struct Theme {
    scale: f64,
    pub body: Font,
    pub small: Font,
    pub strong: Font,
    pub section: Font,
    pub heading: Font,
    pub title: Font,
    /// ไอคอนบนแถบชื่อ; `None` = สร้างไม่ได้ ใช้ของ Windows.
    pub badge: Option<Icon>,
}

impl Theme {
    pub fn new() -> Self {
        let dpi = dpi();
        let font = |family, points, weight| Font::new(family, points, weight, dpi);
        let badge_size = (32 * dpi / 96) as i32;
        Theme {
            scale: f64::from(dpi) / 96.0,
            body: font(FAMILY, 11, Weight::Normal),
            small: font(FAMILY, 9, Weight::Normal),
            strong: font(FAMILY, 11, Weight::Bold),
            section: font(FAMILY, 13, Weight::Normal),
            heading: font(LIGHT_FAMILY, 17, Weight::Normal),
            title: font(LIGHT_FAMILY, 24, Weight::Normal),
            badge: Icon::badge(badge_size, INK, CORAL, BACKGROUND).ok(),
        }
    }

    /// ขนาดที่ออกแบบไว้ (จอ 100%) -> พิกเซลจริง.
    pub fn px(&self, length: i32) -> i32 {
        (f64::from(length) * self.scale).round() as i32
    }

    /// ความหนาเส้นขอบ.
    pub fn hairline(&self) -> f64 {
        f64::from(self.px(1).max(1))
    }

    /// ความหนาวงโฟกัส.
    pub fn ring(&self) -> f64 {
        f64::from(self.px(2).max(2))
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::new()
    }
}

/// แถบชื่อหน้าต่างสีเดียวกับพื้น (Windows 11; รุ่นเก่ากว่าไม่รู้จักค่านี้ ก็แค่ไม่เปลี่ยน).
pub fn color_caption(window: HWND) {
    let color = BACKGROUND.to_colorref();
    // SAFETY: ขนาดที่ส่งไปตรงกับ COLORREF
    let _ = unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_CAPTION_COLOR,
            std::ptr::from_ref(&color).cast(),
            size_of_val(&color) as u32,
        )
    };
}
