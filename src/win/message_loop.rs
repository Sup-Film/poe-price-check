//! รอข้อความของ Windows โดยไม่กิน CPU และปลุก thread หลักจาก thread อื่น.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Threading::{GetCurrentThreadId, INFINITE};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GA_ROOT, GetAncestor, IsDialogMessageW, MSG, MWMO_INPUTAVAILABLE,
    MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, PostThreadMessageW, QS_ALLINPUT, TranslateMessage,
    WM_NULL,
};

/// ส่งเหตุการณ์ไป thread หลักแล้วปลุกให้ตื่น.
pub struct Mailbox<T> {
    sender: Sender<T>,
    thread: u32,
}

impl<T> Clone for Mailbox<T> {
    fn clone(&self) -> Self {
        Mailbox { sender: self.sender.clone(), thread: self.thread }
    }
}

impl<T> Mailbox<T> {
    /// ผู้รับคือ thread ที่เรียกฟังก์ชันนี้.
    pub fn new() -> (Self, Receiver<T>) {
        let (sender, receiver) = channel();
        // SAFETY: ไม่มีเงื่อนไข
        (Mailbox { sender, thread: unsafe { GetCurrentThreadId() } }, receiver)
    }

    pub fn send(&self, event: T) {
        // ฝั่งรับหายไป = โปรแกรมกำลังปิด ไม่มีใครต้องการเหตุการณ์นี้แล้ว
        if self.sender.send(event).is_ok() {
            // SAFETY: ข้อความเปล่า มีไว้ปลุกอย่างเดียว
            let _ = unsafe { PostThreadMessageW(self.thread, WM_NULL, WPARAM(0), LPARAM(0)) };
        }
    }
}

/// รอจนมีข้อความ ครบเวลา หรือ `signal` ดัง. คืนว่า `signal` ดังหรือไม่.
pub fn wait(signal: Option<HANDLE>, timeout: Option<Duration>) -> bool {
    // ปัดขึ้น: ปัดลงจะตื่นก่อนเวลาแล้ววนรอถี่ ๆ
    let timeout = timeout
        .map_or(INFINITE, |time| u32::try_from(time.as_micros().div_ceil(1000)).unwrap_or(INFINITE - 1));
    // SAFETY: handle เป็นของผู้เรียกและยังเปิดอยู่
    let woken = unsafe {
        MsgWaitForMultipleObjectsEx(signal.as_slice().into(), timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
    };
    signal.is_some() && woken == WAIT_OBJECT_0
}

/// ส่งข้อความที่ค้างอยู่ทั้งหมดให้หน้าต่างของมัน. `dialogs` = หน้าต่างที่ใช้ Tab / Enter / Esc แบบฟอร์ม.
pub fn dispatch_pending(is_dialog: impl Fn(HWND) -> bool) {
    let mut message = MSG::default();
    // SAFETY: `message` เป็นของเรา และหน้าต่างทั้งหมดเป็นของ thread นี้
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let root = GetAncestor(message.hwnd, GA_ROOT);
            if is_dialog(root) && IsDialogMessageW(root, &message).as_bool() {
                continue;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
