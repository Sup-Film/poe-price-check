//! ไอคอนบนแถบชื่อหน้าต่าง: จุดสีส้มบนพื้นดำ.

use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, DestroyIcon, HICON, ICONINFO};
use windows::core::Result;

use crate::win::surface::{Color, Edge, Frame, Paint, Surface};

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

    pub fn badge(size: i32, tile: Color, dot: Color, background: Color) -> Result<Self> {
        let mut surface = Surface::new(size, size)?;
        surface.clear(background);
        let frame = Frame { x: 0, y: 0, width: size, height: size, radius: f64::from(size) * 0.28 };
        surface.shape(frame, Paint::solid(tile), Edge::Smooth);
        let center = Frame::pill(size / 4, size / 4, size / 2, size / 2);
        surface.shape(center, Paint::solid(dot), Edge::Smooth);
        let mut pixels = surface.to_image()?.pixels().to_vec();
        for [.., alpha] in pixels.as_chunks_mut::<4>().0 {
            *alpha = 255;
        }
        // SAFETY: ขนาดของ `pixels` ตรงกับ size x size x 32 บิต; Windows คัดลอก bitmap ทั้งสองไปใส่ icon
        // เสร็จแล้วจึงลบได้
        unsafe {
            let color = CreateBitmap(size, size, 1, 32, Some(pixels.as_ptr().cast()));
            let mask = CreateBitmap(size, size, 1, 1, None);
            let info = ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: color, ..Default::default() };
            let icon = CreateIconIndirect(&info);
            let _ = DeleteObject(color.into());
            let _ = DeleteObject(mask.into());
            icon.map(Icon)
        }
    }
}
