//! ฟังปุ่มลัดและการเปลี่ยนแปลงของ clipboard โดยให้ Windows ปลุกเมื่อมีเหตุการณ์ (ไม่มีการวนเช็ค).
//!
//! ใช้ RegisterHotKey ซึ่งเห็นเฉพาะปุ่มที่จองไว้ ไม่ใช่ตัวดักคีย์บอร์ด จึงไม่เห็นปุ่มอื่นที่ผู้ใช้พิมพ์.

use std::cell::Cell;
use std::rc::Rc;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLIPBOARDUPDATE, WM_HOTKEY,
};
use windows::core::Result;

use crate::config::KeyBindings;
use crate::geometry::Area;
use crate::log;
use crate::win::window::{self, Handler, Message, Spec};

const KEY_Q: u32 = 0x51;

/// สิ่งที่สั่งได้ด้วยปุ่มลัด. ลำดับ = ลำดับการจอง: ทางออกฉุกเฉินต้องมาก่อน
/// ถ้าปุ่มใน config ซ้ำกัน ตัวแรกชนะ ผู้ใช้จึงยังเปิดหน้าตั้งค่าไปแก้ได้เสมอ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hotkey {
    Settings,
    Quit,
    Scan,
    Currency,
    Icons,
}

impl Hotkey {
    const ALL: [Hotkey; 5] = [Hotkey::Settings, Hotkey::Quit, Hotkey::Scan, Hotkey::Currency, Hotkey::Icons];

    /// เลขที่ใช้จองกับ Windows.
    pub const fn id(self) -> i32 {
        self as i32 + 1
    }

    fn from_id(id: usize) -> Option<Hotkey> {
        Self::ALL.into_iter().find(|hotkey| hotkey.id() as usize == id)
    }

    fn binding(self, keys: &KeyBindings) -> (HOT_KEY_MODIFIERS, u32) {
        let none = HOT_KEY_MODIFIERS::default();
        match self {
            Hotkey::Settings => (none, keys.settings.code),
            Hotkey::Quit => (MOD_CONTROL | MOD_ALT, KEY_Q),
            Hotkey::Scan => (none, keys.toggle.code),
            Hotkey::Currency => (none, keys.currency.code),
            Hotkey::Icons => (none, keys.icons.code),
        }
    }

    fn name(self, keys: &KeyBindings) -> &'static str {
        match self {
            Hotkey::Settings => keys.settings.name,
            Hotkey::Quit => "Ctrl+Alt+Q",
            Hotkey::Scan => keys.toggle.name,
            Hotkey::Currency => keys.currency.name,
            Hotkey::Icons => keys.icons.name,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Pressed(Hotkey),
    ClipboardChanged,
}

struct Receiver {
    on_signal: Box<dyn Fn(Signal)>,
}

impl Handler for Receiver {
    fn handle(&self, _: HWND, message: Message) -> Option<isize> {
        match message.id {
            WM_HOTKEY => (self.on_signal)(Signal::Pressed(Hotkey::from_id(message.wparam)?)),
            WM_CLIPBOARDUPDATE => (self.on_signal)(Signal::ClipboardChanged),
            _ => return None,
        }
        Some(0)
    }
}

/// หน้าต่างที่มองไม่เห็น มีไว้รับสัญญาณ. ปล่อยปุ่มทั้งหมดเมื่อเลิกใช้.
pub struct Listener {
    window: HWND,
    watching_clipboard: Cell<bool>,
}

impl Listener {
    pub fn new(on_signal: Box<dyn Fn(Signal)>) -> Result<Self> {
        let spec = Spec {
            title: "PoE Price Check Listener",
            style: WINDOW_STYLE::default(),
            ex_style: WINDOW_EX_STYLE::default(),
            area: Area::default(),
            parent: Some(HWND_MESSAGE),
            id: 0,
        };
        let window = window::create(&spec, &Rc::new(Receiver { on_signal }))?;
        Ok(Listener { window, watching_clipboard: Cell::new(false) })
    }

    /// จองปุ่มชุดใหม่แทนชุดเดิม. คืนชื่อปุ่มที่โปรแกรมอื่นจองไว้ก่อนแล้ว.
    pub fn bind(&self, keys: &KeyBindings) -> Vec<&'static str> {
        self.release_keys();
        Hotkey::ALL
            .into_iter()
            .filter(|hotkey| {
                let (modifiers, key) = hotkey.binding(keys);
                // SAFETY: หน้าต่างเป็นของเราและยังอยู่
                let bound =
                    unsafe { RegisterHotKey(Some(self.window), hotkey.id(), modifiers | MOD_NOREPEAT, key) };
                bound.inspect_err(|error| log!("[hotkeys] จองปุ่ม {hotkey:?} ไม่ได้: {error}")).is_err()
            })
            .map(|hotkey| hotkey.name(keys))
            .collect()
    }

    /// เริ่มหรือเลิกฟัง clipboard. ของที่ก๊อปไว้ก่อนเริ่มฟังไม่ถือเป็นสัญญาณ.
    pub fn watch_clipboard(&self, watch: bool) {
        if watch == self.watching_clipboard.replace(watch) {
            return;
        }
        // SAFETY: หน้าต่างเป็นของเราและยังอยู่
        let result = unsafe {
            if watch {
                AddClipboardFormatListener(self.window)
            } else {
                RemoveClipboardFormatListener(self.window)
            }
        };
        if let Err(error) = result {
            log!("[clipboard] ฟังไม่ได้: {error}");
        }
    }

    pub fn window(&self) -> HWND {
        self.window
    }

    fn release_keys(&self) {
        for hotkey in Hotkey::ALL {
            // ปุ่มที่ไม่ได้จองไว้ = ไม่มีอะไรให้ปล่อย
            // SAFETY: หน้าต่างเป็นของเราและยังอยู่
            let _ = unsafe { UnregisterHotKey(Some(self.window), hotkey.id()) };
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.watch_clipboard(false);
        self.release_keys();
        // SAFETY: เป็นเจ้าของหน้าต่างคนเดียว
        let _ = unsafe { DestroyWindow(self.window) };
    }
}
