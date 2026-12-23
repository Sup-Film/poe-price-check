//! ส่วนที่หน้าต่างตั้งค่าและหน้าต่างวิธีใช้งานใช้เหมือนกัน: กรอบ ตำแหน่งกลางจอ และไอคอน.

use std::rc::Rc;

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{RDW_ALLCHILDREN, RDW_UPDATENOW, RedrawWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, GetSystemMetrics, ICON_BIG, ICON_SMALL, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW,
    SendMessageW, SetForegroundWindow, ShowWindow, WINDOW_STYLE, WM_SETICON, WS_CAPTION, WS_CLIPCHILDREN,
    WS_EX_TOPMOST, WS_SYSMENU,
};
use windows::core::Result;

use crate::geometry::Area;
use crate::win::theme::{Theme, color_caption};
use crate::win::window::{self, Handler, Spec};

/// สร้างหน้าต่างมีกรอบกลางจอ (ยังไม่โชว์). `size` = พื้นที่ข้างในกรอบ.
pub fn create<H: Handler + 'static>(
    title: &str,
    size: (i32, i32),
    extra_style: WINDOW_STYLE,
    owner: Option<HWND>,
    handler: &Rc<H>,
) -> Result<HWND> {
    let style = WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN | extra_style;
    let mut frame = RECT { right: size.0, bottom: size.1, ..Default::default() };
    // SAFETY: `frame` เป็นของเรา
    let (screen_width, screen_height) = unsafe {
        AdjustWindowRectEx(&mut frame, style, false, WS_EX_TOPMOST)?;
        (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
    };
    let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
    let area = Area {
        left: ((screen_width - width) / 2).max(0),
        top: ((screen_height - height) / 2).max(0),
        width,
        height,
    };
    window::create(&Spec { title, style, ex_style: WS_EX_TOPMOST, area, parent: owner, id: 0 }, handler)
}

/// โชว์แล้วรับโฟกัส.
pub fn show(window: HWND, theme: &Theme) {
    color_caption(window);
    set_icon(window, theme);
    // วาดทุกชิ้นให้เสร็จทันที ไม่งั้นปุ่มที่ยังไม่ถึงคิววาดเป็นสีดำแวบหนึ่ง
    // SAFETY: หน้าต่างเป็นของ thread นี้
    unsafe {
        let _ = ShowWindow(window, SW_SHOW);
        let _ = RedrawWindow(Some(window), None, None, RDW_UPDATENOW | RDW_ALLCHILDREN);
    }
    bring_to_front(window);
}

pub fn bring_to_front(window: HWND) {
    // SAFETY: หน้าต่างเป็นของ thread นี้; Windows อาจไม่ยอมให้แย่งโฟกัส ซึ่งไม่เป็นไร
    unsafe {
        let _ = SetForegroundWindow(window);
        let _ = SetFocus(Some(window));
    }
}

fn set_icon(window: HWND, theme: &Theme) {
    let Some(icon) = &theme.badge else { return };
    for size in [ICON_SMALL, ICON_BIG] {
        let (size, icon) = (WPARAM(size as usize), LPARAM(icon.handle().0 as isize));
        // SAFETY: icon เป็นของ theme ซึ่งหน้าต่างถือไว้จนปิด
        unsafe { SendMessageW(window, WM_SETICON, Some(size), Some(icon)) };
    }
}
