//! เปิดโปรแกรมจริงทั้งตัว แต่ให้ "จอ" กับ clipboard เป็นไฟล์ ใช้ตรวจหน้าตาและการทำงานโดยไม่ต้องเปิดเกม.
//!
//! ใช้: `on_picture <โฟลเดอร์ข้อมูล>` แล้ววางไฟล์ในโฟลเดอร์นั้น (เปลี่ยนระหว่างเปิดอยู่ได้)
//!   - `screen.png`    ภาพจอ ถ้าเล็กกว่า 1920x1080 เติมขอบดำให้
//!   - `clipboard.txt` ข้อความที่ก๊อป; ไม่มีไฟล์ = ไม่ใช่ข้อความ
//!
//! ทุกครั้งที่จับภาพ จะเขียนภาพที่โปรแกรมเห็นไว้ที่ `captured.bmp`.

use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use poe_price_check::app::{App, Setup};
use poe_price_check::config::AppConfig;
use poe_price_check::geometry::Area;
use poe_price_check::image::{CHANNELS, Image};
use poe_price_check::log;
use poe_price_check::win::desktop::{Clipboard, Desktop, set_dpi_aware};
use poe_price_check::win::imaging::{Picture, bitmap_file};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG};

const SCREEN: Area = Area { left: 0, top: 0, width: 1920, height: 1080 };
/// ตำแหน่งเมาส์จำลอง.
const CURSOR: (i32, i32) = (700, 400);

struct PictureDesktop {
    folder: PathBuf,
}

impl Desktop for PictureDesktop {
    fn monitor(&self) -> Area {
        SCREEN
    }

    fn window(&self) -> Option<Area> {
        Some(SCREEN)
    }

    fn capture(&self, _: Area) -> windows::core::Result<Image> {
        let file = fs::read(self.folder.join("screen.png")).map_err(|_| E_FAIL)?;
        let picture = Picture::open(&file)?;
        let (width, height) = picture.size()?;
        let screen = on_black(&picture.scaled(width, height)?).ok_or(E_INVALIDARG)?;
        if let Err(error) = fs::write(self.folder.join("captured.bmp"), bitmap_file(&screen)) {
            log!("[on_picture] เขียน captured.bmp ไม่ได้: {error}");
        }
        Ok(screen)
    }

    fn game_in_front(&self) -> bool {
        true
    }

    fn clipboard(&self) -> Clipboard {
        fs::read_to_string(self.folder.join("clipboard.txt")).map_or(Clipboard::NotText, Clipboard::Text)
    }

    fn cursor(&self) -> (i32, i32) {
        CURSOR
    }
}

/// วางภาพมุมซ้ายบนของจอดำขนาด [`SCREEN`]. `None` = ภาพใหญ่กว่าจอ.
fn on_black(picture: &Image) -> Option<Image> {
    let (width, height) = (SCREEN.width as usize, SCREEN.height as usize);
    let mut pixels = [0, 0, 0, 255].repeat(width * height);
    if picture.width() > width || picture.height() > height {
        return None;
    }
    let rows = picture.pixels().chunks_exact(picture.width() * CHANNELS);
    for (screen, row) in pixels.chunks_exact_mut(width * CHANNELS).zip(rows) {
        screen[..row.len()].copy_from_slice(row);
    }
    Image::new(pixels, width, height)
}

fn main() -> Result<(), Box<dyn Error>> {
    let folder = PathBuf::from(std::env::args().nth(1).ok_or("ต้องบอกโฟลเดอร์ข้อมูล")?);
    set_dpi_aware();
    let setup = Setup {
        config: AppConfig::load(&folder.join("config.json")),
        league: None,
        desktop: Arc::new(PictureDesktop { folder: folder.clone() }),
        folder,
        open_settings: false,
    };
    App::new(setup)?.run(None);
    Ok(())
}
