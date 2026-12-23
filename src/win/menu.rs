//! เมนูให้เลือกหนึ่งอย่างจากรายการ.

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, HMENU, MF_CHECKED, MF_STRING, TPM_RETURNCMD, TPM_RIGHTALIGN,
    TPM_TOPALIGN, TrackPopupMenu,
};
use windows::core::{HSTRING, Result};

struct Menu(HMENU);

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: เป็นเจ้าของเมนูคนเดียว
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

/// เปิดเมนูโดยมุมขวาบนอยู่ที่ `at` (พิกัดใน `window`) แล้วรอจนเลือก. `None` = ปิดไปโดยไม่เลือก.
pub fn choose(window: HWND, at: (i32, i32), options: &[String], current: Option<usize>) -> Option<usize> {
    let picked = open(window, at, options, current).unwrap_or(0);
    // Windows คืน 0 เมื่อไม่เลือก จึงนับรายการจาก 1
    usize::try_from(picked).ok()?.checked_sub(1)
}

fn open(window: HWND, at: (i32, i32), options: &[String], current: Option<usize>) -> Result<i32> {
    let mut point = POINT { x: at.0, y: at.1 };
    // SAFETY: เมนูอยู่จนออกจากฟังก์ชัน และหน้าต่างเป็นของ thread นี้
    unsafe {
        let menu = Menu(CreatePopupMenu()?);
        for (index, option) in options.iter().enumerate() {
            let flags = if current == Some(index) { MF_STRING | MF_CHECKED } else { MF_STRING };
            AppendMenuW(menu.0, flags, index + 1, &HSTRING::from(option))?;
        }
        let _ = ClientToScreen(window, &mut point);
        let flags = TPM_RETURNCMD | TPM_TOPALIGN | TPM_RIGHTALIGN;
        Ok(TrackPopupMenu(menu.0, flags, point.x, point.y, None, window, None).0)
    }
}
