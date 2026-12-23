//! ปุ่ม ช่องเลือก สวิตช์ และแถบเลื่อนของหน้าต่างตั้งค่า. ใช้ได้ทั้งเมาส์และคีย์บอร์ด (Tab / Space / ลูกศร).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_DOWN,
    VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DLGC_WANTARROWS, DLGC_WANTMESSAGE, GetDlgCtrlID, GetParent, KillTimer, SPI_GETCLIENTAREAANIMATION,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageW, SetTimer, SetWindowTextW, SystemParametersInfoW,
    WINDOW_EX_STYLE, WM_CAPTURECHANGED, WM_COMMAND, WM_ERASEBKGND, WM_GETDLGCODE, WM_KEYDOWN, WM_KILLFOCUS,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SETFOCUS, WM_TIMER, WS_CHILD, WS_CLIPSIBLINGS,
    WS_TABSTOP, WS_VISIBLE,
};
use windows::core::{BOOL, HSTRING, Result};

use crate::geometry::Area;
use crate::log;
use crate::win::surface::{Color, Edge, Font, Frame, Paint, Surface};
use crate::win::theme::{CARD, CORAL, DANGER, FIELD_LINE, INK, INK_HOVER, MUTED, SOFT, Theme};
use crate::win::window::{self, Handler, Message, Spec, client_size, repaint};

/// ความเข้ม 0-255 ที่หน้าตั้งค่ายอมให้ปรับ: จางกว่านี้อ่านไม่ออก.
const SLIDER_RANGE: (i32, i32) = (60, 255);
/// ลูกศรหนึ่งครั้งขยับเท่านี้.
const SLIDER_STEP: i32 = 5;
const SLIDE_TIME: Duration = Duration::from_millis(160);
const SLIDE_FRAME_MS: u32 = 10;
const SLIDE_TIMER: usize = 1;

/// หน้าตาของปุ่ม.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonLook {
    /// ปุ่มหลักสีดำ.
    Primary,
    /// ขอบบาง.
    Outline,
    /// ไม่มีขอบ ตัวอักษรสีแดง.
    Danger,
    /// ไม่มีขอบ ตัวเล็กสีจาง.
    Quiet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Button(ButtonLook),
    /// ตัวเลือกแบบแคปซูล ติดได้ทีละอัน.
    Choice,
    /// ช่องที่กดแล้วเปิดเมนู.
    Field,
    Switch,
    Slider,
}

/// ชิ้นส่วนหนึ่งอันในหน้าต่าง. กดแล้วแม่ได้ WM_COMMAND.
#[derive(Clone)]
pub struct Control {
    window: HWND,
    state: Rc<State>,
}

/// ตำแหน่งและพื้นหลังของชิ้นส่วน.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub area: Area,
    pub background: Color,
}

impl Control {
    pub fn new(
        parent: HWND,
        id: i32,
        kind: Kind,
        text: &str,
        place: Place,
        theme: &Rc<Theme>,
    ) -> Result<Self> {
        let state = Rc::new(State {
            theme: theme.clone(),
            kind,
            background: place.background,
            text: RefCell::new(text.to_owned()),
            on: Cell::new(false),
            value: Cell::new(SLIDER_RANGE.1),
            hovered: Cell::new(false),
            pressed: Cell::new(false),
            clicked: Cell::new(false),
            slide: Cell::new(None),
        });
        let spec = Spec {
            title: text,
            style: WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPSIBLINGS,
            ex_style: WINDOW_EX_STYLE::default(),
            area: place.area,
            parent: Some(parent),
            id,
        };
        Ok(Control { window: window::create(&spec, &state)?, state })
    }

    pub fn window(&self) -> HWND {
        self.window
    }

    pub fn set_text(&self, text: &str) {
        if *self.state.text.borrow() != text {
            text.clone_into(&mut self.state.text.borrow_mut());
            // SAFETY: หน้าต่างเป็นของเรา; ชื่อนี้มีไว้ให้โปรแกรมอ่านจอ
            let _ = unsafe { SetWindowTextW(self.window, &HSTRING::from(text)) };
            repaint(self.window);
        }
    }

    /// เปิด/ปิดสวิตช์ หรือเลือก/ไม่เลือก. สวิตช์ที่เพิ่งถูกคลิกจะเลื่อนไป นอกนั้นเปลี่ยนทันที.
    pub fn set_on(&self, on: bool) {
        let state = &self.state;
        if on == state.on.get() {
            return;
        }
        let from = state.knob();
        state.on.set(on);
        state.slide.set(None);
        if state.kind == Kind::Switch && state.clicked.get() && motion_allowed() {
            state.slide.set(Some(Slide { from, began: Instant::now() }));
            // SAFETY: หน้าต่างเป็นของเรา
            unsafe { SetTimer(Some(self.window), SLIDE_TIMER, SLIDE_FRAME_MS, None) };
        }
        repaint(self.window);
    }

    /// ค่าของแถบเลื่อน.
    pub fn value(&self) -> u8 {
        self.state.value.get() as u8
    }

    pub fn set_value(&self, value: u8) {
        self.state.value.set(i32::from(value));
        repaint(self.window);
    }
}

/// สวิตช์ที่กำลังเลื่อน.
#[derive(Clone, Copy)]
struct Slide {
    from: f64,
    began: Instant,
}

struct State {
    theme: Rc<Theme>,
    kind: Kind,
    background: Color,
    text: RefCell<String>,
    on: Cell<bool>,
    value: Cell<i32>,
    hovered: Cell<bool>,
    pressed: Cell<bool>,
    /// กดครั้งล่าสุดด้วยเมาส์ (คีย์บอร์ด = ไม่ต้องมีแอนิเมชัน).
    clicked: Cell<bool>,
    slide: Cell<Option<Slide>>,
}

impl Handler for State {
    fn handle(&self, window: HWND, message: Message) -> Option<isize> {
        match message.id {
            WM_PAINT => window::paint(window, |dc| {
                if let Err(error) = self.draw(window, dc) {
                    log!("[settings] วาดไม่ได้: {error}");
                }
            }),
            WM_ERASEBKGND => return Some(1),
            WM_SETFOCUS | WM_KILLFOCUS => repaint(window),
            WM_GETDLGCODE => return Some(self.wanted_keys(message)),
            WM_MOUSEMOVE => self.mouse_moved(window, message.point()),
            WM_MOUSELEAVE => {
                self.hovered.set(false);
                repaint(window);
            }
            WM_LBUTTONDOWN => self.mouse_pressed(window, message.point()),
            WM_LBUTTONUP => self.mouse_released(window, message.point()),
            WM_CAPTURECHANGED => {
                self.pressed.set(false);
                repaint(window);
            }
            WM_KEYDOWN => return self.key_pressed(window, message.wparam as u16),
            WM_TIMER => {
                if self.slide.get().is_none_or(|slide| slide.began.elapsed() >= SLIDE_TIME) {
                    self.slide.set(None);
                    // SAFETY: หน้าต่างเป็นของเรา
                    let _ = unsafe { KillTimer(Some(window), SLIDE_TIMER) };
                }
                repaint(window);
            }
            _ => return None,
        }
        Some(0)
    }
}

impl State {
    // ---- เมาส์และคีย์บอร์ด ----

    fn wanted_keys(&self, message: Message) -> isize {
        let arrows = matches!(self.kind, Kind::Slider | Kind::Field);
        // Enter บนปุ่ม = กดปุ่มนั้น; บนชิ้นอื่นปล่อยให้เป็น "บันทึก" ของทั้งหน้า
        let enter = matches!(self.kind, Kind::Button(_)) && message.wparam as u16 == VK_RETURN.0;
        let wanted = if enter { DLGC_WANTMESSAGE } else { 0 } | if arrows { DLGC_WANTARROWS } else { 0 };
        wanted as isize
    }

    fn mouse_moved(&self, window: HWND, (x, _): (i32, i32)) {
        if !self.hovered.replace(true) {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: window,
                dwHoverTime: 0,
            };
            // SAFETY: โครงสร้างกรอกครบและหน้าต่างเป็นของเรา
            let _ = unsafe { TrackMouseEvent(&mut track) };
            repaint(window);
        }
        if self.kind == Kind::Slider && self.pressed.get() {
            self.slide_to(window, x);
        }
    }

    fn mouse_pressed(&self, window: HWND, (x, _): (i32, i32)) {
        self.clicked.set(true);
        match self.kind {
            // เมนูเปิดตั้งแต่กดลง เหมือนช่องเลือกทั่วไป
            Kind::Field => return self.notify(window),
            Kind::Slider => self.slide_to(window, x),
            Kind::Button(_) | Kind::Choice | Kind::Switch => {}
        }
        self.pressed.set(true);
        // SAFETY: หน้าต่างเป็นของเรา
        unsafe { SetCapture(window) };
        repaint(window);
    }

    fn mouse_released(&self, window: HWND, (x, y): (i32, i32)) {
        if !self.pressed.get() {
            return;
        }
        // SAFETY: คืนเมาส์ที่จับไว้ตอนกดลง
        let _ = unsafe { ReleaseCapture() };
        let (width, height) = client_size(window);
        let inside = (0..width).contains(&x) && (0..height).contains(&y);
        if inside && self.kind != Kind::Slider {
            self.notify(window);
        }
    }

    fn key_pressed(&self, window: HWND, key: u16) -> Option<isize> {
        self.clicked.set(false);
        let is = |keys: &[u16]| keys.contains(&key);
        match self.kind {
            Kind::Slider if is(&[VK_LEFT.0, VK_DOWN.0]) => {
                self.set_value(window, self.value.get() - SLIDER_STEP)
            }
            Kind::Slider if is(&[VK_RIGHT.0, VK_UP.0]) => {
                self.set_value(window, self.value.get() + SLIDER_STEP)
            }
            Kind::Field if is(&[VK_SPACE.0, VK_DOWN.0]) => self.notify(window),
            Kind::Button(_) if is(&[VK_SPACE.0, VK_RETURN.0]) => self.notify(window),
            Kind::Choice | Kind::Switch if is(&[VK_SPACE.0]) => self.notify(window),
            _ => return None,
        }
        Some(0)
    }

    fn slide_to(&self, window: HWND, x: i32) {
        let (width, _) = client_size(window);
        let knob = self.theme.px(16);
        let along = f64::from(x - knob / 2) / f64::from((width - knob).max(1));
        let (low, high) = SLIDER_RANGE;
        self.set_value(window, low + (along * f64::from(high - low)).round() as i32);
    }

    fn set_value(&self, window: HWND, value: i32) {
        self.value.set(value.clamp(SLIDER_RANGE.0, SLIDER_RANGE.1));
        repaint(window);
        self.notify(window);
    }

    /// บอกแม่ว่าถูกกด หรือค่าเปลี่ยน.
    fn notify(&self, window: HWND) {
        // SAFETY: หน้าต่างเป็นของเราและมีแม่เสมอ
        unsafe {
            let Ok(parent) = GetParent(window) else { return };
            let id = WPARAM(GetDlgCtrlID(window) as u16 as usize);
            SendMessageW(parent, WM_COMMAND, Some(id), Some(LPARAM(window.0 as isize)));
        }
    }

    // ---- วาด ----

    fn draw(&self, window: HWND, dc: HDC) -> Result<()> {
        let (width, height) = client_size(window);
        // SAFETY: อ่านโฟกัสของ thread นี้
        let focused = unsafe { GetFocus() } == window;
        let mut surface = Surface::new(width, height)?;
        surface.clear(self.background);
        match self.kind {
            Kind::Button(look) => self.draw_button(&mut surface, look, focused),
            Kind::Choice => self.draw_choice(&mut surface, focused),
            Kind::Field => self.draw_field(&mut surface, focused),
            Kind::Switch => self.draw_switch(&mut surface, focused),
            Kind::Slider => self.draw_slider(&mut surface, focused),
        }
        surface.copy_to(dc)
    }

    fn draw_button(&self, surface: &mut Surface, look: ButtonLook, focused: bool) {
        let (theme, hovered) = (&self.theme, self.hovered.get());
        let line = theme.hairline();
        let (rest, hover, ink, font) = match look {
            ButtonLook::Primary => (Paint::solid(INK), Paint::solid(INK_HOVER), CARD, &theme.body),
            ButtonLook::Outline => (
                Paint::outlined(CARD, FIELD_LINE, line),
                Paint::outlined(SOFT, FIELD_LINE, line),
                INK,
                &theme.body,
            ),
            ButtonLook::Danger => (Paint::solid(self.background), Paint::solid(SOFT), DANGER, &theme.body),
            ButtonLook::Quiet => {
                let ink = if hovered { INK } else { MUTED };
                (Paint::solid(self.background), Paint::solid(SOFT), ink, &theme.small)
            }
        };
        let paint = if self.pressed.get() {
            // หดลงนิดเดียว ให้รู้ว่ากดติด
            hover.inset(line)
        } else if focused {
            Paint::outlined(rest.fill, CORAL, theme.ring())
        } else if hovered {
            hover
        } else {
            rest
        };
        self.draw_capsule(surface, paint, ink, font);
    }

    fn draw_choice(&self, surface: &mut Surface, focused: bool) {
        let theme = &self.theme;
        let (fill, ink) = match (self.on.get(), self.hovered.get()) {
            (true, _) => (INK, CARD),
            (false, true) => (SOFT, INK),
            (false, false) => (CARD, INK),
        };
        let paint = if focused {
            Paint::outlined(fill, CORAL, theme.ring())
        } else if self.on.get() {
            Paint::solid(fill)
        } else {
            Paint::outlined(fill, FIELD_LINE, theme.hairline())
        };
        self.draw_capsule(surface, paint, ink, &theme.body);
    }

    fn draw_capsule(&self, surface: &mut Surface, paint: Paint, ink: Color, font: &Font) {
        let (width, height) = surface.size();
        surface.shape(Frame::pill(0, 0, width, height), paint, Edge::Smooth);
        let text = self.text.borrow();
        surface.text(&text, (width - font.width(&text)) / 2, (height - font.line_height) / 2, font, ink);
    }

    fn draw_field(&self, surface: &mut Surface, focused: bool) {
        let theme = &self.theme;
        let (width, height) = surface.size();
        let line = if self.hovered.get() { MUTED } else { FIELD_LINE };
        let paint = if focused {
            Paint::outlined(CARD, CORAL, theme.ring())
        } else {
            Paint::outlined(CARD, line, theme.hairline())
        };
        let frame = Frame { x: 0, y: 0, width, height, radius: f64::from(theme.px(10)) };
        surface.shape(frame, paint, Edge::Smooth);
        let top = (height - theme.body.line_height) / 2;
        surface.text(&self.text.borrow(), theme.px(12), top, &theme.body, INK);
        self.draw_chevron(surface, width - theme.px(15), height / 2);
    }

    /// ลูกศรลงเส้นบาง กึ่งกลางที่ (x, y).
    fn draw_chevron(&self, surface: &mut Surface, x: i32, y: i32) {
        let half = self.theme.px(4);
        let size = self.theme.px(1).max(1);
        for step in -half..=half {
            let drop = half / 2 - step.abs();
            surface.shape(
                Frame::pill(x + step - size / 2, y + drop, size, size),
                Paint::solid(MUTED),
                Edge::Smooth,
            );
        }
    }

    /// ตำแหน่งปุ่มของสวิตช์: 0 = ปิด, 1 = เปิด, ระหว่างนั้น = กำลังเลื่อน.
    fn knob(&self) -> f64 {
        let target = f64::from(u8::from(self.on.get()));
        self.slide.get().map_or(target, |slide| {
            let time = slide.began.elapsed().div_duration_f64(SLIDE_TIME).min(1.0);
            // พุ่งแรงตอนต้น: ตอบสนองทันทีที่คลิก
            slide.from + (target - slide.from) * (1.0 - (1.0 - time).powi(4))
        })
    }

    fn draw_switch(&self, surface: &mut Surface, focused: bool) {
        let theme = &self.theme;
        let (width, height) = surface.size();
        surface.text(&self.text.borrow(), 0, (height - theme.body.line_height) / 2, &theme.body, INK);

        let (track_width, track_height, knob, gap) = (theme.px(38), theme.px(22), theme.px(16), theme.px(3));
        let (x, y) = (width - track_width, (height - track_height) / 2);
        let on = self.knob();
        let color = FIELD_LINE.mix(INK, on);
        let paint = if focused { Paint::outlined(color, CORAL, theme.ring()) } else { Paint::solid(color) };
        surface.shape(Frame::pill(x, y, track_width, track_height), paint, Edge::Smooth);
        let travel = f64::from(track_width - knob - 2 * gap) * on;
        let knob = Frame::pill(x + gap + travel.round() as i32, (height - knob) / 2, knob, knob);
        surface.shape(knob, Paint::solid(CARD), Edge::Smooth);
    }

    fn draw_slider(&self, surface: &mut Surface, focused: bool) {
        let theme = &self.theme;
        let (width, height) = surface.size();
        let (track, knob) = (theme.px(4), theme.px(16));
        surface.shape(
            Frame::pill(0, (height - track) / 2, width, track),
            Paint::solid(FIELD_LINE),
            Edge::Smooth,
        );
        let (low, high) = SLIDER_RANGE;
        let along = f64::from((self.value.get() - low).max(0)) / f64::from(high - low);
        let x = (f64::from(width - knob) * along).round() as i32;
        let paint = if focused { Paint::outlined(INK, CORAL, theme.ring()) } else { Paint::solid(INK) };
        surface.shape(Frame::pill(x, (height - knob) / 2, knob, knob), paint, Edge::Smooth);
    }
}

/// ผู้ใช้เปิดภาพเคลื่อนไหวใน Windows ไว้ไหม.
fn motion_allowed() -> bool {
    let mut enabled = BOOL(1);
    // SAFETY: คำสั่งนี้เขียน BOOL หนึ่งตัว; อ่านไม่ได้ = ถือว่าเปิด
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(std::ptr::from_mut(&mut enabled).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    enabled.as_bool()
}

/// ให้คีย์บอร์ดไปที่หน้าต่างนี้.
pub fn focus(window: HWND) {
    // SAFETY: หน้าต่างเป็นของ thread นี้
    let _ = unsafe { SetFocus(Some(window)) };
}
