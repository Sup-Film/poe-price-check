//! ไอคอนของโปรแกรมที่ `build.rs` ใส่ไว้ใน .exe.

use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW};
use windows::core::{PCWSTR, Result};

/// id ของสารบัญไอคอนที่ `build.rs` ตั้ง.
const APP: usize = 1;

pub struct Icon(HICON);

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: เป็นเจ้าของ icon คนเดียว
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

impl Icon {
    pub fn handle(&self) -> HICON {
        self.0
    }

    pub fn app(size: i32) -> Result<Self> {
        // SAFETY: ตัวเลขแทนชื่อ resource ได้ (MAKEINTRESOURCE); ไม่ได้ขอแบบ LR_SHARED จึงเป็นเจ้าของ icon เอง
        let icon = unsafe {
            let program = GetModuleHandleW(None)?;
            LoadImageW(
                Some(program.into()),
                PCWSTR(APP as *const u16),
                IMAGE_ICON,
                size,
                size,
                LR_DEFAULTCOLOR,
            )
        }?;
        Ok(Icon(HICON(icon.0)))
    }
}
