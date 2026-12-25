//! ถอดรหัสและย่อรูปด้วยตัวถอดรหัสที่มากับ Windows (WinRT).

use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform,
    ColorManagementMode, ExifOrientationMode, SoftwareBitmap,
};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
use windows::core::{Error, Result};

use crate::image::Image;

/// รูปที่เปิดแล้ว ขอพิกเซลขนาดไหนก็ได้ (BGRA premultiplied).
pub struct Picture {
    decoder: BitmapDecoder,
}

impl Picture {
    /// เปิดไฟล์รูป (png, webp, bmp ฯลฯ).
    pub fn open(file: &[u8]) -> Result<Self> {
        Ok(Picture { decoder: BitmapDecoder::CreateAsync(&memory_stream(file)?)?.join()? })
    }

    /// เปิดภาพที่อยู่ในหน่วยความจำแล้ว.
    pub fn from_image(image: &Image) -> Result<Self> {
        Self::open(&bitmap_file(image))
    }

    pub fn size(&self) -> Result<(u32, u32)> {
        Ok((self.decoder.PixelWidth()?, self.decoder.PixelHeight()?))
    }

    /// พิกเซลที่ย่อ/ขยายเป็นขนาดที่ขอ.
    pub fn scaled(&self, width: u32, height: u32) -> Result<Image> {
        let data = self
            .decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
                &smooth_transform(width, height)?,
                ExifOrientationMode::IgnoreExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .join()?;
        let pixels = data.DetachPixelData()?.to_vec();
        Image::new(pixels, width as usize, height as usize).ok_or_else(Error::empty)
    }

    /// เหมือน [`Picture::scaled`] แต่คืนเป็นชนิดที่ตัว OCR ของ Windows รับ.
    pub fn scaled_bitmap(&self, width: u32, height: u32) -> Result<SoftwareBitmap> {
        self.decoder
            .GetSoftwareBitmapTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
                &smooth_transform(width, height)?,
                ExifOrientationMode::IgnoreExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .join()
    }
}

/// ไฟล์ในหน่วยความจำ ในรูปที่ Windows อ่านได้.
pub fn memory_stream(file: &[u8]) -> Result<InMemoryRandomAccessStream> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(file)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    Ok(stream)
}

/// ย่อ/ขยายทั้งภาพตามอัตราส่วน.
pub fn resize(image: &Image, scale: f64) -> Result<Image> {
    let scaled = |length: usize| (length as f64 * scale).round_ties_even().max(1.0) as u32;
    Picture::from_image(image)?.scaled(scaled(image.width()), scaled(image.height()))
}

fn smooth_transform(width: u32, height: u32) -> Result<BitmapTransform> {
    let transform = BitmapTransform::new()?;
    transform.SetScaledWidth(width)?;
    transform.SetScaledHeight(height)?;
    transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    Ok(transform)
}

/// ห่อเป็นไฟล์ BMP 32 บิต เรียงบนลงล่าง.
pub fn bitmap_file(image: &Image) -> Vec<u8> {
    const HEADERS: u32 = 14 + 40;
    let size = image.pixels().len() as u32;
    let mut file = Vec::with_capacity((HEADERS + size) as usize);
    file.extend(b"BM");
    file.extend([HEADERS + size, 0, HEADERS].map(u32::to_le_bytes).concat());
    file.extend(40_u32.to_le_bytes());
    file.extend((image.width() as i32).to_le_bytes());
    // ความสูงติดลบ = เรียงบนลงล่าง
    file.extend((-(image.height() as i32)).to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(32_u16.to_le_bytes());
    file.extend([0, size, 0, 0, 0, 0].map(u32::to_le_bytes).concat());
    file.extend(image.pixels());
    file
}
