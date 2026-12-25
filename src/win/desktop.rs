//! สิ่งที่อ่านจากเดสก์ท็อป: ภาพจอ หน้าต่างหน้าสุด เมาส์ และ clipboard. อ่านอย่างเดียวทั้งหมด.

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HGLOBAL, POINT, RECT};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetClientRect, GetCursorPos, GetForegroundWindow, GetSystemMetrics, SM_CXSCREEN,
    SM_CYSCREEN,
};
use windows::core::Result;

use crate::geometry::Area;
use crate::image::Image;
use crate::log;
use crate::win::surface::Surface;

/// ชื่อ class หน้าต่างของ client PoE.
const GAME_CLASS: &str = "POEWindowClass";
/// CF_UNICODETEXT.
const TEXT_FORMAT: u32 = 13;
/// ข้อความไอเทมยาวไม่กี่พันตัว ยาวเกินนี้ (หน่วย UTF-16) ไม่ใช่ไอเทมแน่ ไม่แปลงให้ thread หลักค้าง.
const TEXT_LIMIT: usize = 64 * 1024;

/// ข้อความใน clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Clipboard {
    Text(String),
    /// เป็นรูป ไฟล์ ว่างเปล่า หรือข้อความยาวเกินกว่าจะเป็นไอเทม.
    NotText,
    /// โปรแกรมอื่นถืออยู่ ลองใหม่ได้.
    Busy,
}

/// จอที่ผู้เล่นมองอยู่. เป็น trait เพื่อให้ลองทั้งโปรแกรมกับภาพที่เตรียมไว้ได้ โดยไม่แตะจอจริง.
pub trait Desktop: Send + Sync {
    /// จอที่หน้าต่างหน้าสุดอยู่ เป็นพิกัดของเดสก์ท็อปรวมทุกจอ (จอทางซ้ายของจอหลักติดลบได้).
    fn monitor(&self) -> Area;
    /// พื้นที่ของหน้าต่างหน้าสุด ไม่รวมกรอบและแถบชื่อ.
    fn window(&self) -> Option<Area>;
    fn capture(&self, area: Area) -> Result<Image>;
    fn game_in_front(&self) -> bool;
    fn clipboard(&self) -> Clipboard;
    fn cursor(&self) -> (i32, i32);
}

/// เดสก์ท็อปจริงของผู้ใช้.
pub struct UserDesktop;

impl Desktop for UserDesktop {
    fn monitor(&self) -> Area {
        // SAFETY: อ่านข้อมูลจอของหน้าต่างหน้าสุดอย่างเดียว ไม่มีหน้าต่างก็แค่ได้ handle ว่าง
        unsafe {
            let window = GetForegroundWindow();
            let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !window.is_invalid() && GetMonitorInfoW(monitor, &mut info).as_bool() {
                let RECT { left, top, right, bottom } = info.rcMonitor;
                return Area { left, top, width: right - left, height: bottom - top };
            }
            Area {
                left: 0,
                top: 0,
                width: GetSystemMetrics(SM_CXSCREEN),
                height: GetSystemMetrics(SM_CYSCREEN),
            }
        }
    }

    fn window(&self) -> Option<Area> {
        let (mut size, mut origin) = (RECT::default(), POINT::default());
        // SAFETY: ถามแค่ตำแหน่งหน้าต่างจาก Windows ไม่ได้เปิดโปรเซสเกม
        unsafe {
            let window = GetForegroundWindow();
            GetClientRect(window, &mut size).ok()?;
            ClientToScreen(window, &mut origin).ok().ok()?;
        }
        (size.right > 0 && size.bottom > 0).then_some(Area {
            left: origin.x,
            top: origin.y,
            width: size.right,
            height: size.bottom,
        })
    }

    fn capture(&self, area: Area) -> Result<Image> {
        // รอให้จอแสดงภาพที่ไม่มีป้ายเดิมของเราก่อน: เฟรมแรกอาจเริ่มประกอบไปแล้ว
        for _ in 0..2 {
            // SAFETY: รอเฟรมถัดไป ไม่มีเงื่อนไข; ล้มเหลวได้เมื่อไม่มี DWM ซึ่งไม่ต้องรออยู่แล้ว
            let _ = unsafe { DwmFlush() };
        }
        Surface::of_desktop(area.left, area.top, area.width, area.height)?.to_image()
    }

    /// ดูจากชื่อ class ของหน้าต่าง: ชื่อหน้าต่างใช้ไม่ได้ เพราะแท็บเบราว์เซอร์มีคำว่า "Path of Exile 2" ได้.
    fn game_in_front(&self) -> bool {
        let mut name = [0; 64];
        // SAFETY: buffer เป็นของเรา และความยาวมาจาก slice เอง
        let length = unsafe { GetClassNameW(GetForegroundWindow(), &mut name) };
        String::from_utf16_lossy(&name[..length.max(0) as usize]) == GAME_CLASS
    }

    fn clipboard(&self) -> Clipboard {
        // SAFETY: เปิด clipboard เพื่ออ่าน แล้วปิดทุกทางออก
        unsafe {
            if IsClipboardFormatAvailable(TEXT_FORMAT).is_err() {
                return Clipboard::NotText;
            }
            if let Err(error) = OpenClipboard(None) {
                if error.code() != ERROR_ACCESS_DENIED.to_hresult() {
                    log!("[clipboard] {error}");
                }
                return Clipboard::Busy;
            }
            let text = clipboard_text();
            let _ = CloseClipboard();
            text.map_or(Clipboard::NotText, Clipboard::Text)
        }
    }

    fn cursor(&self) -> (i32, i32) {
        let mut point = POINT::default();
        // SAFETY: `point` เป็นของเรา; อ่านไม่ได้ = มุมซ้ายบน
        let _ = unsafe { GetCursorPos(&mut point) };
        (point.x, point.y)
    }
}

/// # Safety
/// ต้องเปิด clipboard อยู่.
unsafe fn clipboard_text() -> Option<String> {
    // SAFETY: หน่วยความจำเป็นของ clipboard ซึ่งเปิดค้างไว้; อ่านไม่เกินขนาดที่ Windows บอก
    unsafe {
        let memory = HGLOBAL(GetClipboardData(TEXT_FORMAT).ok()?.0);
        let length = GlobalSize(memory) / size_of::<u16>();
        if length > TEXT_LIMIT {
            return None;
        }
        let start = GlobalLock(memory).cast::<u16>().cast_const();
        if start.is_null() {
            return None;
        }
        let units = std::slice::from_raw_parts(start, length);
        let text = String::from_utf16_lossy(units.split(|&unit| unit == 0).next().unwrap_or_default());
        let _ = GlobalUnlock(memory);
        Some(text)
    }
}

/// พิกัดทุกอย่างเป็นพิกเซลจริงของจอ. ต้องเรียกก่อนสร้างหน้าต่างแรก.
pub fn set_dpi_aware() {
    // SAFETY: ตั้งค่าของโปรเซสเราเอง
    if let Err(error) = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) } {
        log!("[desktop] ตั้ง DPI ไม่ได้: {error}");
    }
}

/// ความละเอียดของจอหลัก (96 = 100%).
pub fn dpi() -> u32 {
    // SAFETY: ไม่มีเงื่อนไข
    unsafe { GetDpiForSystem() }
}
