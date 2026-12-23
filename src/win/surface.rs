//! ผืนวาดในหน่วยความจำ: รูปทรงมุมโค้ง รูปภาพ และตัวอักษร.

use std::ffi::c_void;

use windows::Win32::Foundation::{COLORREF, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, AlphaBlend, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BitBlt,
    CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DEFAULT_QUALITY,
    DIB_RGB_COLORS, DRAW_TEXT_FORMAT, DT_CALCRECT, DT_NOPREFIX, DT_WORDBREAK, DeleteDC, DeleteObject,
    DrawTextW, GdiFlush, GetDC, GetTextExtentPoint32W, GetTextMetricsW, HBITMAP, HDC, HFONT, HGDIOBJ,
    OUT_DEFAULT_PRECIS, ReleaseDC, SRCCOPY, SelectObject, SetBkMode, SetTextColor, TEXTMETRICW, TRANSPARENT,
    TextOutW,
};
use windows::core::{Error, HSTRING, Result};

use crate::image::{CHANNELS, Image};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

impl Color {
    /// จากรหัสแบบ `0xRRGGBB`.
    pub const fn hex(code: u32) -> Self {
        Color { red: (code >> 16) as u8, green: (code >> 8) as u8, blue: code as u8 }
    }

    pub fn to_colorref(self) -> COLORREF {
        COLORREF(u32::from_le_bytes([self.red, self.green, self.blue, 0]))
    }

    fn bgr(self) -> [u8; 3] {
        [self.blue, self.green, self.red]
    }

    /// สีระหว่าง `self` (0) กับ `other` (1).
    pub fn mix(self, other: Color, amount: f64) -> Color {
        let blend = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * amount).round() as u8;
        Color {
            red: blend(self.red, other.red),
            green: blend(self.green, other.green),
            blue: blend(self.blue, other.blue),
        }
    }
}

/// กรอบสี่เหลี่ยมมุมโค้งบนผืนวาด.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub radius: f64,
}

impl Frame {
    pub fn pill(x: i32, y: i32, width: i32, height: i32) -> Self {
        Frame { x, y, width, height, radius: f64::from(height.min(width)) / 2.0 }
    }

    /// พิกเซล (x, y) นับจากมุมซ้ายบนของกรอบ อยู่ลึกเข้ามาจากขอบเท่าไร (ลบ = อยู่นอกกรอบ).
    fn depth(&self, x: i32, y: i32) -> f64 {
        let from_corner = |at: i32, length: i32| {
            let half = f64::from(length) / 2.0;
            (f64::from(at) + 0.5 - half).abs() - half + self.radius
        };
        let (dx, dy) = (from_corner(x, self.width), from_corner(y, self.height));
        self.radius - dx.max(0.0).hypot(dy.max(0.0)) - dx.max(dy).min(0.0)
    }
}

/// สีของรูปทรง.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub fill: Color,
    /// (สีเส้นขอบ, ความหนา).
    pub line: Option<(Color, f64)>,
    /// หดเข้าจากกรอบเท่านี้.
    pub inset: f64,
}

impl Paint {
    pub const fn solid(fill: Color) -> Self {
        Paint { fill, line: None, inset: 0.0 }
    }

    pub const fn outlined(fill: Color, line: Color, thickness: f64) -> Self {
        Paint { fill, line: Some((line, thickness)), inset: 0.0 }
    }

    pub const fn inset(self, inset: f64) -> Self {
        Paint { inset, ..self }
    }
}

/// ขอบของรูปทรง.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// ไล่สีให้เรียบเข้ากับพื้นหลัง.
    Smooth,
    /// ตัดคม: จำเป็นบนพื้นโปร่งใส ไม่งั้นสีคีย์จะปนออกมาเป็นขอบดำ.
    Hard,
}

/// ภาพ BGRA + เครื่องมือวาดของ Windows ที่ชี้หน่วยความจำเดียวกัน.
pub struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    replaced: HGDIOBJ,
    pixels: *mut u8,
    width: i32,
    height: i32,
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: ทั้งสามอย่างสร้างใน `new` และยังไม่ถูกปล่อย; คืน bitmap เดิมก่อนลบตามกติกาของ GDI
        unsafe {
            SelectObject(self.dc, self.replaced);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

impl Surface {
    /// ผืนสีดำล้วน.
    pub fn new(width: i32, height: i32) -> Result<Self> {
        if width <= 0 || height <= 0 {
            return Err(Error::empty());
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // ติดลบ = เรียงบนลงล่าง
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels: *mut c_void = std::ptr::null_mut();
        // SAFETY: `info` อธิบายภาพ 32 บิตขนาดบวก และตรวจทุก handle ก่อนใช้
        unsafe {
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut pixels, None, 0)?;
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                let _ = DeleteObject(bitmap.into());
                return Err(Error::from_thread());
            }
            let replaced = SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            Ok(Surface { dc, bitmap, replaced, pixels: pixels.cast(), width, height })
        }
    }

    /// ภาพของเดสก์ท็อปบริเวณนี้.
    pub fn of_desktop(left: i32, top: i32, width: i32, height: i32) -> Result<Self> {
        let surface = Self::new(width, height)?;
        // SAFETY: คืน DC ของจอหลังใช้ทันที
        unsafe {
            let screen = GetDC(None);
            let copied = BitBlt(surface.dc, 0, 0, width, height, Some(screen), left, top, SRCCOPY);
            ReleaseDC(None, screen);
            copied?;
        }
        Ok(surface)
    }

    /// (กว้าง, สูง).
    pub fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    pub fn to_image(&mut self) -> Result<Image> {
        let (width, height) = (self.width as usize, self.height as usize);
        Image::new(self.pixels().to_vec(), width, height).ok_or_else(Error::empty)
    }

    /// คัดลอกทั้งผืนไปที่มุมซ้ายบนของ `target`.
    pub fn copy_to(&self, target: HDC) -> Result<()> {
        // SAFETY: DC ของผืนนี้ยังอยู่ และผู้เรียกถือ DC ปลายทางระหว่างวาด
        unsafe { BitBlt(target, 0, 0, self.width, self.height, Some(self.dc), 0, 0, SRCCOPY) }
    }

    fn pixels(&mut self) -> &mut [u8] {
        let length = self.width as usize * self.height as usize * CHANNELS;
        // SAFETY: GdiFlush รอคำสั่งวาดที่ค้างอยู่ให้เสร็จ; DIB section ยาวเท่านี้พอดีและอยู่เท่าอายุของ self
        // ส่วน `&mut self` กันไม่ให้มีใครวาดพร้อมกัน
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.pixels, length)
        }
    }

    pub fn clear(&mut self, color: Color) {
        let [blue, green, red] = color.bgr();
        for pixel in self.pixels().as_chunks_mut::<CHANNELS>().0 {
            *pixel = [blue, green, red, 0];
        }
    }

    pub fn shape(&mut self, frame: Frame, paint: Paint, edge: Edge) {
        self.blend(frame, |depth| {
            let depth = depth - paint.inset;
            let covered = |depth: f64| match edge {
                Edge::Smooth => (depth + 0.5).clamp(0.0, 1.0),
                Edge::Hard => f64::from(u8::from(depth >= 0.0)),
            };
            let color = match paint.line {
                Some((line, thickness)) => line.mix(paint.fill, covered(depth - thickness)),
                None => paint.fill,
            };
            (color, covered(depth))
        });
    }

    /// ทาทุกอย่างในกรอบที่อยู่นอกมุมโค้ง: ใช้ทำให้ภาพที่วาดไว้แล้วดูมุมมน.
    pub fn cut_corners(&mut self, frame: Frame, background: Color) {
        self.blend(frame, |depth| (background, (0.5 - depth).clamp(0.0, 1.0)));
    }

    /// `ink(ความลึกจากขอบ)` = (สี, ความทึบ 0..1).
    fn blend(&mut self, frame: Frame, ink: impl Fn(f64) -> (Color, f64)) {
        let (width, height) = (self.width, self.height);
        let pixels = self.pixels();
        for y in frame.y.max(0)..(frame.y + frame.height).min(height) {
            for x in frame.x.max(0)..(frame.x + frame.width).min(width) {
                let (color, amount) = ink(frame.depth(x - frame.x, y - frame.y));
                if amount <= 0.0 {
                    continue;
                }
                let at = (y as usize * width as usize + x as usize) * CHANNELS;
                for (under, over) in pixels[at..at + 3].iter_mut().zip(color.bgr()) {
                    *under =
                        (f64::from(*under) + (f64::from(over) - f64::from(*under)) * amount).round() as u8;
                }
            }
        }
    }

    /// วาดรูป (alpha คูณมาแล้ว) โดยมุมซ้ายบนอยู่ที่ (x, y) อาจล้นออกนอกผืนได้.
    pub fn image(&mut self, image: &Image, x: i32, y: i32) -> Result<()> {
        let (width, height) = (image.width() as i32, image.height() as i32);
        let mut source = Surface::new(width, height)?;
        source.pixels().copy_from_slice(image.pixels());
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: DC ทั้งสองยังอยู่ และขนาดต้นทางตรงกับภาพ
        unsafe { AlphaBlend(self.dc, x, y, width, height, source.dc, 0, 0, width, height, blend) }.ok()
    }

    /// ข้อความบรรทัดเดียว มุมซ้ายบนอยู่ที่ (x, y).
    pub fn text(&mut self, text: &str, x: i32, y: i32, font: &Font, color: Color) {
        let text: Vec<u16> = text.encode_utf16().collect();
        self.with_font(font, color, |dc| {
            // SAFETY: DC ยังอยู่ และความยาวมาจาก slice เอง
            let _ = unsafe { TextOutW(dc, x, y, &text) };
        });
    }

    /// ข้อความตัดบรรทัดตามความกว้าง.
    pub fn paragraph(&mut self, text: &str, x: i32, y: i32, width: i32, font: &Font, color: Color) {
        let mut text: Vec<u16> = text.encode_utf16().collect();
        let mut area = RECT { left: x, top: y, right: x + width, bottom: y + self.height };
        self.with_font(font, color, |dc| {
            // SAFETY: DC และ buffer อยู่จนคำสั่งจบ
            unsafe { DrawTextW(dc, &mut text, &mut area, WRAPPED) };
        });
    }

    fn with_font(&mut self, font: &Font, color: Color, draw: impl FnOnce(HDC)) {
        // SAFETY: เลือกฟอนต์แล้วคืนของเดิมก่อนออก ฟอนต์จึงไม่ถูกลบทั้งที่ยังเลือกอยู่
        unsafe {
            SetTextColor(self.dc, color.to_colorref());
            let previous = SelectObject(self.dc, font.handle.into());
            draw(self.dc);
            SelectObject(self.dc, previous);
        }
    }
}

const WRAPPED: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_WORDBREAK.0 | DT_NOPREFIX.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Normal,
    Bold,
}

pub struct Font {
    handle: HFONT,
    /// ความสูงหนึ่งบรรทัด.
    pub line_height: i32,
}

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: เป็นเจ้าของฟอนต์คนเดียว และไม่มี DC ไหนเลือกค้างไว้ (ดู `with_font`)
        let _ = unsafe { DeleteObject(self.handle.into()) };
    }
}

impl Font {
    /// `points` = ขนาดเป็นพอยต์, `dpi` = ความละเอียดของจอ.
    pub fn new(family: &str, points: i32, weight: Weight, dpi: u32) -> Self {
        let pixels = (f64::from(points) * f64::from(dpi) / 72.0).round() as i32;
        let boldness = match weight {
            Weight::Normal => 400,
            Weight::Bold => 700,
        };
        // SAFETY: ชื่อฟอนต์อยู่จนคำสั่งจบ; หาฟอนต์ไม่เจอ Windows เลือกตัวใกล้เคียงให้
        let handle = unsafe {
            CreateFontW(
                -pixels,
                0,
                0,
                0,
                boldness,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                DEFAULT_QUALITY,
                0,
                &HSTRING::from(family),
            )
        };
        let mut font = Font { handle, line_height: pixels };
        let mut metrics = TEXTMETRICW::default();
        font.measure(|dc| {
            // SAFETY: DC ยังอยู่และ metrics เป็นของเรา
            let _ = unsafe { GetTextMetricsW(dc, &mut metrics) };
        });
        font.line_height = metrics.tmHeight.max(1);
        font
    }

    pub fn handle(&self) -> HFONT {
        self.handle
    }

    pub fn width(&self, text: &str) -> i32 {
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE::default();
        self.measure(|dc| {
            // SAFETY: DC ยังอยู่ และความยาวมาจาก slice เอง
            let _ = unsafe { GetTextExtentPoint32W(dc, &text, &mut size) };
        });
        size.cx
    }

    /// ความสูงเมื่อตัดบรรทัดตามความกว้างนี้.
    pub fn wrapped_height(&self, text: &str, width: i32) -> i32 {
        let mut text: Vec<u16> = text.encode_utf16().collect();
        let mut area = RECT { right: width, ..Default::default() };
        self.measure(|dc| {
            // SAFETY: DT_CALCRECT วัดอย่างเดียว ไม่วาด
            unsafe { DrawTextW(dc, &mut text, &mut area, WRAPPED | DT_CALCRECT) };
        });
        area.bottom
    }

    fn measure(&self, measure: impl FnOnce(HDC)) {
        // SAFETY: DC ชั่วคราวถูกลบก่อนออก หลังคืนฟอนต์เดิม
        unsafe {
            let dc = CreateCompatibleDC(None);
            let previous = SelectObject(dc, self.handle.into());
            measure(dc);
            SelectObject(dc, previous);
            let _ = DeleteDC(dc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Color = Color::hex(0xFFFFFF);

    #[test]
    fn hard_shape_should_leave_no_blended_pixels() {
        let mut surface = Surface::new(40, 20).unwrap();
        surface.shape(Frame::pill(0, 0, 40, 20), Paint::solid(WHITE), Edge::Hard);
        assert!(surface.pixels().chunks(4).all(|pixel| matches!(pixel[0], 0 | 255)));
        assert_eq!(&surface.pixels()[..3], [0, 0, 0]);
    }

    #[test]
    fn shape_should_ignore_parts_outside_the_surface() {
        let mut surface = Surface::new(10, 10).unwrap();
        surface.shape(Frame::pill(-20, -20, 60, 60), Paint::solid(WHITE), Edge::Smooth);
        assert_eq!(&surface.pixels()[..3], [255, 255, 255]);
    }
}
