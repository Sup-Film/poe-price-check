//! หน้าต่างของ Windows ที่ส่งข้อความเข้า [`Handler`] ของ Rust.

use std::rc::Rc;

use windows::Win32::Foundation::{ERROR_CLASS_ALREADY_EXISTS, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, HDC, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, GWLP_USERDATA, GetClientRect, GetWindowLongPtrW, HMENU,
    IDC_ARROW, LoadCursorW, RegisterClassExW, SetWindowLongPtrW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_NCCREATE,
    WM_NCDESTROY, WNDCLASSEXW,
};
use windows::core::{Error, HSTRING, PCWSTR, Result};

use crate::geometry::Area;

/// ข้อความหนึ่งอันจาก Windows.
#[derive(Clone, Copy, Debug)]
pub struct Message {
    pub id: u32,
    pub wparam: usize,
    pub lparam: isize,
}

impl Message {
    /// 16 บิตล่างของ wparam (เช่น id ใน WM_COMMAND).
    pub fn command(&self) -> i32 {
        i32::from(self.wparam as u16)
    }

    /// ตำแหน่งเมาส์ใน lparam เทียบกับมุมซ้ายบนของหน้าต่าง.
    pub fn point(&self) -> (i32, i32) {
        (i32::from(self.lparam as i16), i32::from((self.lparam >> 16) as i16))
    }
}

/// ผู้รับข้อความของหน้าต่าง. รับ `&self` เพราะ Windows ส่งข้อความซ้อนกันได้ระหว่างที่ยังทำอันเดิมไม่เสร็จ.
pub trait Handler {
    /// `None` = ให้ Windows จัดการตามปกติ.
    fn handle(&self, window: HWND, message: Message) -> Option<isize>;
}

/// หน้าต่างที่จะสร้าง.
#[derive(Clone, Copy, Debug)]
pub struct Spec<'a> {
    pub title: &'a str,
    pub style: WINDOW_STYLE,
    pub ex_style: WINDOW_EX_STYLE,
    pub area: Area,
    /// หน้าต่างแม่ หรือเจ้าของ.
    pub parent: Option<HWND>,
    /// id ที่แม่ได้รับใน WM_COMMAND (เฉพาะหน้าต่างลูก).
    pub id: i32,
}

/// สร้างหน้าต่าง. `handler` อยู่จนหน้าต่างถูกทำลาย.
pub fn create<H: Handler + 'static>(spec: &Spec, handler: &Rc<H>) -> Result<HWND> {
    let class = HSTRING::from(std::any::type_name::<H>());
    register::<H>(&class)?;
    let menu = (spec.id != 0).then_some(HMENU(spec.id as usize as *mut _));
    // SAFETY: `handler` ที่ส่งไปถูกอ่านเฉพาะตอน WM_NCCREATE ซึ่งเกิดก่อนคำสั่งนี้คืนค่า
    unsafe {
        CreateWindowExW(
            spec.ex_style,
            &class,
            &HSTRING::from(spec.title),
            spec.style,
            spec.area.left,
            spec.area.top,
            spec.area.width,
            spec.area.height,
            spec.parent,
            menu,
            Some(GetModuleHandleW(None)?.into()),
            Some(std::ptr::from_ref(handler).cast()),
        )
    }
}

fn register<H: Handler + 'static>(name: &HSTRING) -> Result<()> {
    // SAFETY: `procedure::<H>` ใช้ได้กับทุกหน้าต่างของ class นี้ เพราะชื่อ class มาจากชนิด H
    unsafe {
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure::<H>),
            hInstance: GetModuleHandleW(None)?.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: PCWSTR(name.as_ptr()),
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            let error = Error::from_thread();
            if error.code() != ERROR_CLASS_ALREADY_EXISTS.to_hresult() {
                return Err(error);
            }
        }
    }
    Ok(())
}

/// # Safety
/// Windows เป็นผู้เรียก กับหน้าต่างที่สร้างด้วย `create::<H>` เท่านั้น.
unsafe extern "system" fn procedure<H: Handler + 'static>(
    window: HWND,
    id: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: ช่อง USERDATA เป็น 0 หรือ Rc<H> หนึ่งส่วนที่เก็บไว้ตอน WM_NCCREATE และคืนตอน WM_NCDESTROY.
    // ระหว่างเรียก handler ถือ Rc เพิ่มอีกส่วน หน้าต่างจึงทำลายตัวเองกลางทางได้
    unsafe {
        if id == WM_NCCREATE {
            let create = &*(lparam.0 as *const CREATESTRUCTW);
            let handler = Rc::clone(&*create.lpCreateParams.cast::<Rc<H>>());
            SetWindowLongPtrW(window, GWLP_USERDATA, Rc::into_raw(handler) as isize);
        }
        let stored = GetWindowLongPtrW(window, GWLP_USERDATA) as *const H;
        if stored.is_null() {
            return DefWindowProcW(window, id, wparam, lparam);
        }
        Rc::increment_strong_count(stored);
        let handler = Rc::from_raw(stored);
        let answer = handler.handle(window, Message { id, wparam: wparam.0, lparam: lparam.0 });
        if id == WM_NCDESTROY {
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
            drop(Rc::from_raw(stored));
        }
        answer.map_or_else(|| DefWindowProcW(window, id, wparam, lparam), LRESULT)
    }
}

/// วาดหน้าต่างหนึ่งรอบ (ตอบ WM_PAINT).
pub fn paint(window: HWND, draw: impl FnOnce(HDC)) {
    let mut info = PAINTSTRUCT::default();
    // SAFETY: BeginPaint/EndPaint เข้าคู่กันเสมอ และ DC ใช้เฉพาะระหว่างนั้น
    unsafe {
        let dc = BeginPaint(window, &mut info);
        draw(dc);
        let _ = EndPaint(window, &info);
    }
}

/// ขอให้วาดใหม่ทั้งหน้าต่าง.
pub fn repaint(window: HWND) {
    // SAFETY: handle ที่ปิดไปแล้วแค่ทำให้คำสั่งล้มเหลว
    let _ = unsafe { InvalidateRect(Some(window), None, false) };
}

/// (กว้าง, สูง) ของพื้นที่วาด.
pub fn client_size(window: HWND) -> (i32, i32) {
    let mut area = RECT::default();
    // SAFETY: `area` เป็นของเรา; ล้มเหลว = ได้ 0x0
    let _ = unsafe { GetClientRect(window, &mut area) };
    (area.right, area.bottom)
}
