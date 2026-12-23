//! อ่านข้อความจากภาพด้วย OCR ที่มากับ Windows.

use windows::Globalization::Language;
use windows::Media::Ocr::{OcrEngine, OcrLine as WindowsLine};
use windows::core::h;

use crate::geometry::Rect;
use crate::image::Image;
use crate::scan::OcrLine;
use crate::win::imaging::Picture;

/// ขยายภาพก่อนอ่าน ช่วยให้อ่านฟอนต์ลายมือของ Island Rumours แม่นขึ้น.
const SCALE: u32 = 3;

const NO_LANGUAGE: &str = "Windows ไม่มีภาษา OCR ที่ใช้ได้\n\n\
    วิธีแก้ (เลือกทางใดทางหนึ่ง):\n\
    1) PowerShell (Run as administrator) แล้วรัน:\n   \
    Add-WindowsCapability -Online -Name \"Language.OCR~~~en-US~0.0.1.0\"\n\
    2) Settings > Time & language > Language & region > English > ⋮ Language options\n   \
    > Optional features > เพิ่ม 'Optical character recognition'\n\
    เสร็จแล้วเปิดโปรแกรมใหม่";

pub fn read_lines(image: &Image) -> Result<Vec<OcrLine>, String> {
    let engine = english_engine().ok_or(NO_LANGUAGE)?;
    recognize(&engine, image).map_err(|error| error.to_string())
}

/// อังกฤษมาก่อนเสมอ (ชื่อไอเทมในเกมเป็นอังกฤษ) ไม่มีค่อยใช้ภาษาอื่นที่ติดตั้งไว้.
fn english_engine() -> Option<OcrEngine> {
    let languages: Vec<Language> =
        OcrEngine::AvailableRecognizerLanguages().map(|all| all.into_iter().collect()).unwrap_or_default();
    let is_english = |language: &&Language| {
        language.LanguageTag().is_ok_and(|tag| tag.to_string_lossy().to_lowercase().starts_with("en"))
    };
    let from = |language: &Language| OcrEngine::TryCreateFromLanguage(language).ok();
    Language::CreateLanguage(h!("en-US"))
        .ok()
        .and_then(|language| from(&language))
        .or_else(|| languages.iter().filter(is_english).find_map(from))
        .or_else(|| OcrEngine::TryCreateFromUserProfileLanguages().ok())
        .or_else(|| languages.iter().find_map(from))
}

fn recognize(engine: &OcrEngine, image: &Image) -> windows::core::Result<Vec<OcrLine>> {
    let (width, height) = (image.width() as u32, image.height() as u32);
    // จอใหญ่จะเกินขนาดที่ OCR รับได้ จึงขยายน้อยลง
    let limit = OcrEngine::MaxImageDimension()?;
    let scale = (1..=SCALE).rev().find(|scale| width.max(height) * scale <= limit).unwrap_or(1);
    let bitmap = Picture::from_image(image)?.scaled_bitmap(width * scale, height * scale)?;
    let lines = engine.RecognizeAsync(&bitmap)?.join()?.Lines()?;
    lines.into_iter().map(|line| read_line(&line, f64::from(scale))).collect()
}

fn read_line(line: &WindowsLine, scale: f64) -> windows::core::Result<OcrLine> {
    let mut bounds: Option<Rect> = None;
    for word in line.Words()? {
        let word = word.BoundingRect()?;
        let word = Rect {
            x: f64::from(word.X) / scale,
            y: f64::from(word.Y) / scale,
            w: f64::from(word.Width) / scale,
            h: f64::from(word.Height) / scale,
        };
        bounds = Some(bounds.map_or(word, |bounds| bounds.union(&word)));
    }
    Ok(OcrLine { text: line.Text()?.to_string_lossy(), bounds: bounds.unwrap_or_default() })
}
