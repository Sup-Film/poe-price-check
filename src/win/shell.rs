//! กล่องข้อความ และการเปิดหน้าเว็บในเบราว์เซอร์ของผู้ใช้.

use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_ICONINFORMATION, MESSAGEBOX_STYLE, MessageBoxW, SW_SHOWNORMAL,
};
use windows::core::{HSTRING, PCWSTR, w};

/// หน้าสมัครสมาชิก YouTube ของผู้พัฒนา.
const SUPPORT_URL: PCWSTR = w!("https://www.youtube.com/c/NokrangerChannel/join");

pub fn open_support_page() {
    // SAFETY: เปิดลิงก์คงที่ด้วยเบราว์เซอร์ปกติของผู้ใช้
    unsafe { ShellExecuteW(None, w!("open"), SUPPORT_URL, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
}

pub fn inform(text: &str) {
    message_box(text, MB_ICONINFORMATION);
}

pub fn alert(text: &str) {
    message_box(text, MB_ICONERROR);
}

fn message_box(text: &str, icon: MESSAGEBOX_STYLE) {
    // SAFETY: ข้อความอยู่จนผู้ใช้ปิดกล่อง
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("PoE Price Check"), icon) };
}
