//! กันเปิดโปรแกรมซ้อน. ตัวที่เปิดซ้ำขอให้ตัวเดิมเปิดหน้าตั้งค่า แล้วจบไป.

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, OpenEventW, SetEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows::core::{PCWSTR, w};

const MUTEX: PCWSTR = w!("PoePriceCheck_SingleInstance_Mutex_v1");
const SETTINGS_EVENT: PCWSTR = w!("PoePriceCheck_OpenSettings_Event_v1");

/// handle ที่ปิดตัวเอง.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: เป็นเจ้าของ handle นี้คนเดียว
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// สิทธิ์เป็นตัวเดียวที่เปิดอยู่ ถือไว้จนปิดโปรแกรม.
pub struct Instance {
    /// `None` = จองไม่ได้ด้วยเหตุแปลก ๆ แต่ยังให้เปิดต่อ.
    _mutex: Option<Owned>,
    settings_requested: Option<Owned>,
}

impl Instance {
    /// `None` = มีตัวอื่นเปิดอยู่แล้ว.
    pub fn acquire() -> Option<Self> {
        // SAFETY: ชื่อเป็นค่าคงที่; อ่านรหัสผิดพลาดทันทีหลังคำสั่งที่เกี่ยวข้อง
        unsafe {
            let mutex = CreateMutexW(None, false, MUTEX).ok().map(Owned);
            if mutex.is_some() && GetLastError() == ERROR_ALREADY_EXISTS {
                return None;
            }
            // auto-reset: อ่านสัญญาณแล้วดับเอง
            let settings_requested = CreateEventW(None, false, false, SETTINGS_EVENT).ok().map(Owned);
            Some(Instance { _mutex: mutex, settings_requested })
        }
    }

    /// สัญญาณว่ามีการเปิดโปรแกรมซ้ำ = ขอเปิดหน้าตั้งค่า.
    pub fn settings_requested(&self) -> Option<HANDLE> {
        self.settings_requested.as_ref().map(|event| event.0)
    }
}

/// ขอให้ตัวที่เปิดอยู่เปิดหน้าตั้งค่า. `false` = ตัวนั้นเป็นรุ่นเก่าที่ไม่รู้จักสัญญาณนี้.
pub fn ask_running_app_for_settings() -> bool {
    // SAFETY: ชื่อเป็นค่าคงที่ และ handle ปิดเองเมื่อออก
    unsafe {
        let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, SETTINGS_EVENT) else { return false };
        let event = Owned(event);
        // ผู้ใช้เพิ่งคลิกเรา เราจึงมีสิทธิ์โฟกัส: ยกให้ตัวเดิมดึงหน้าตั้งค่าขึ้นหน้าได้
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        SetEvent(event.0).is_ok()
    }
}
