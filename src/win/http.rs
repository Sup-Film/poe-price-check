//! คำขอ HTTPS ผ่าน WinHTTP ของ Windows.
//!
//! ต่อได้เฉพาะเว็บใน [`Host`] ไม่ตาม redirect ไม่ส่งและไม่เก็บ cookie (ดู SECURITY.md).

use std::collections::HashMap;
use std::ffi::c_void;
use std::fmt;
use std::time::Duration;

use windows::Win32::Foundation::GetLastError;
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DISABLE_AUTHENTICATION, WINHTTP_DISABLE_COOKIES,
    WINHTTP_FLAG_SECURE, WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_QUERY_RAW_HEADERS_CRLF, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::core::{Error, HSTRING, PCWSTR, w};

const HTTPS_PORT: u16 = 443;
const APP_AGENT: &str =
    concat!("PoePriceCheck/", env!("CARGO_PKG_VERSION"), " (+https://github.com/Sup-Film/poe-price-check)");
/// poe.ninja กรอง bot ด้วย User-Agent จึงใช้แบบเบราว์เซอร์ปกติ.
const BROWSER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                             (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36";

/// ทุกเว็บที่โปรแกรมต่อได้. เพิ่มที่นี่ต้องให้ผู้ใช้อนุมัติ และอัปเดต SECURITY.md.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Host {
    /// ราคาและรายชื่อลีก.
    PoeNinja,
    /// รูปของ currency / omen / rune ฯลฯ.
    PoeNinjaImages,
    /// รูปยูนีค (เซิร์ฟเวอร์รูปของ GGG).
    GggImages,
    /// ราคาเทรดของ GGG (เฉพาะเมื่อผู้ใช้เปิดเอง).
    GggTrade,
}

impl Host {
    pub const fn name(self) -> &'static str {
        match self {
            Host::PoeNinja => "poe.ninja",
            Host::PoeNinjaImages => "assets.poe.ninja",
            Host::GggImages => "web.poecdn.com",
            Host::GggTrade => "www.pathofexile.com",
        }
    }

    const fn user_agent(self) -> &'static str {
        match self {
            Host::PoeNinja => BROWSER_AGENT,
            Host::PoeNinjaImages | Host::GggImages | Host::GggTrade => APP_AGENT,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub host: Host,
    /// path + query ขึ้นต้นด้วย `/`.
    pub path: String,
    pub referer: Option<String>,
    /// มี = POST เป็น JSON; ไม่มี = GET.
    pub json: Option<String>,
    pub timeout: Duration,
    /// คำตอบยาวเกินนี้ถือว่าผิดปกติ.
    pub max_bytes: usize,
}

impl Request {
    pub fn get(host: Host, path: String, timeout: Duration) -> Self {
        const MAX_BYTES: usize = 32 << 20;
        Request { host, path, referer: None, json: None, timeout, max_bytes: MAX_BYTES }
    }

    fn headers(&self) -> String {
        let mut headers = format!("User-Agent: {}\r\n", self.host.user_agent());
        if let Some(referer) = &self.referer {
            headers += &format!("Referer: {referer}\r\n");
        }
        if self.json.is_some() {
            headers += "Content-Type: application/json\r\n";
        }
        headers
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Response {
    pub status: u16,
    /// ชื่อ header เป็นตัวพิมพ์เล็ก.
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

#[derive(Debug)]
pub enum HttpError {
    Connection(Error),
    /// สายขาดกลางทาง.
    Truncated {
        received: usize,
        expected: usize,
    },
    TooLarge,
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            HttpError::Connection(error) => write!(f, "ต่อเน็ตไม่ได้: {error}"),
            HttpError::Truncated { received, expected } => {
                write!(f, "ข้อมูลมาไม่ครบ {received}/{expected} ไบต์")
            }
            HttpError::TooLarge => write!(f, "ข้อมูลใหญ่ผิดปกติ"),
        }
    }
}

impl std::error::Error for HttpError {}

impl From<Error> for HttpError {
    fn from(error: Error) -> Self {
        HttpError::Connection(error)
    }
}

/// ใช้ร่วมกันได้ทุก thread และใช้การเชื่อมต่อเดิมซ้ำ.
pub struct HttpClient {
    session: Handle,
}

impl HttpClient {
    pub fn new() -> Result<Self, HttpError> {
        // SAFETY: ข้อความเป็นค่าคงที่ที่จบด้วยศูนย์ และตรวจ handle ที่ได้ก่อนใช้
        let session = Handle::from_raw(unsafe {
            WinHttpOpen(
                PCWSTR::null(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        })?;
        session.set_option(WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER)?;
        Ok(HttpClient { session })
    }

    /// ทุกรหัสตอบกลับ (รวม redirect และ error) คืนเป็น [`Response`].
    pub fn send(&self, request: &Request) -> Result<Response, HttpError> {
        let connection = self.connect(request.host)?;
        let handle = connection.open_request(request)?;
        handle.transmit(request)?;
        let (status, headers) = parse_head(&handle.raw_headers()?);
        let body = handle.read_body(request.max_bytes)?;
        let expected = headers.get("content-length").and_then(|length| length.parse().ok());
        match expected {
            Some(expected) if expected != body.len() => {
                Err(HttpError::Truncated { received: body.len(), expected })
            }
            _ => Ok(Response { status, headers, body }),
        }
    }

    fn connect(&self, host: Host) -> Result<Handle, HttpError> {
        // SAFETY: session ยังเปิดอยู่ตลอดอายุของ self
        Handle::from_raw(unsafe {
            WinHttpConnect(self.session.0, &HSTRING::from(host.name()), HTTPS_PORT, 0)
        })
    }
}

/// handle ของ WinHTTP ที่ปิดตัวเองเมื่อเลิกใช้.
struct Handle(*mut c_void);

// SAFETY: WinHTTP อนุญาตให้ใช้ handle ข้าม thread ได้ และแต่ละคำขอมี handle ของตัวเอง
unsafe impl Send for Handle {}
// SAFETY: เหตุผลเดียวกับ Send; session ที่ใช้ร่วมกันถูกอ่านอย่างเดียวหลังสร้างเสร็จ
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: เป็นเจ้าของ handle นี้คนเดียว และปิดครั้งเดียว. ปิดไม่สำเร็จไม่มีอะไรให้ทำต่อ
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

impl Handle {
    fn from_raw(raw: *mut c_void) -> Result<Self, HttpError> {
        if raw.is_null() {
            // SAFETY: อ่านรหัสผิดพลาดของ thread นี้ ไม่มีเงื่อนไข
            return Err(Error::from(unsafe { GetLastError() }).into());
        }
        Ok(Handle(raw))
    }

    fn set_option(&self, option: u32, value: u32) -> Result<(), HttpError> {
        // SAFETY: ตัวเลือกที่ใช้ทั้งหมดรับค่า u32
        Ok(unsafe { WinHttpSetOption(Some(self.0), option, Some(&value.to_ne_bytes())) }?)
    }

    fn open_request(&self, request: &Request) -> Result<Handle, HttpError> {
        let verb = if request.json.is_some() { w!("POST") } else { w!("GET") };
        let accept = [w!("application/json"), w!("image/*"), PCWSTR::null()];
        // SAFETY: รายการ accept จบด้วย null และทุกข้อความอยู่จนคำสั่งจบ
        let handle = Handle::from_raw(unsafe {
            WinHttpOpenRequest(
                self.0,
                verb,
                &HSTRING::from(&request.path),
                PCWSTR::null(),
                PCWSTR::null(),
                accept.as_ptr(),
                WINHTTP_FLAG_SECURE,
            )
        })?;
        handle.set_option(
            WINHTTP_OPTION_DISABLE_FEATURE,
            WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION,
        )?;
        let timeout = i32::try_from(request.timeout.as_millis()).unwrap_or(i32::MAX);
        // SAFETY: handle เพิ่งเปิดและยังไม่ได้ส่งคำขอ
        unsafe { WinHttpSetTimeouts(handle.0, timeout, timeout, timeout, timeout) }?;
        Ok(handle)
    }

    fn transmit(&self, request: &Request) -> Result<(), HttpError> {
        let headers: Vec<u16> = request.headers().encode_utf16().collect();
        let body = request.json.as_deref().unwrap_or_default().as_bytes();
        let pointer = (!body.is_empty()).then_some(body.as_ptr().cast());
        // SAFETY: headers และ body อยู่จนได้หัวของคำตอบ และความยาวตรงกับข้อมูล
        unsafe {
            WinHttpSendRequest(self.0, Some(&headers), pointer, body.len() as u32, body.len() as u32, 0)?;
            WinHttpReceiveResponse(self.0, std::ptr::null_mut())?;
        }
        Ok(())
    }

    fn raw_headers(&self) -> Result<String, HttpError> {
        let mut bytes = 0;
        let mut query = |buffer: Option<*mut c_void>| {
            // SAFETY: `bytes` บอกขนาดจริงของ buffer; ไม่มี buffer = ถามขนาดอย่างเดียว
            unsafe {
                WinHttpQueryHeaders(
                    self.0,
                    WINHTTP_QUERY_RAW_HEADERS_CRLF,
                    PCWSTR::null(),
                    buffer,
                    &mut bytes,
                    std::ptr::null_mut(),
                )
            }
            .map(|()| bytes)
            .map_err(|error| (error, bytes))
        };
        // ครั้งแรกล้มเหลวเสมอ แต่บอกขนาดที่ต้องใช้
        let size = query(None).unwrap_or_else(|(_, size)| size);
        let mut text = vec![0_u16; size as usize / 2 + 1];
        query(Some(text.as_mut_ptr().cast())).map_err(|(error, _)| error)?;
        Ok(String::from_utf16_lossy(&text))
    }

    fn read_body(&self, max_bytes: usize) -> Result<Vec<u8>, HttpError> {
        const CHUNK: usize = 64 << 10;
        let mut body = Vec::new();
        loop {
            let start = body.len();
            body.resize(start + CHUNK, 0);
            let mut read = 0;
            // SAFETY: buffer มีที่ว่าง CHUNK ไบต์นับจาก start
            unsafe { WinHttpReadData(self.0, body[start..].as_mut_ptr().cast(), CHUNK as u32, &mut read) }?;
            body.truncate(start + read as usize);
            if read == 0 {
                return Ok(body);
            }
            if body.len() > max_bytes {
                return Err(HttpError::TooLarge);
            }
        }
    }
}

/// (รหัสตอบกลับ, header) จาก "HTTP/1.1 200 OK\r\nName: value\r\n...".
fn parse_head(raw: &str) -> (u16, HashMap<String, String>) {
    let mut lines = raw.trim_end_matches('\0').lines();
    let status = lines.next().and_then(|line| line.split(' ').nth(1)?.parse().ok()).unwrap_or(0);
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_owned()))
        .collect();
    (status, headers)
}

/// เข้ารหัสข้อความให้ใส่ใน URL ได้.
pub fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte.into()),
            _ => out += &format!("%{byte:02X}"),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_head_should_read_status_and_lowercase_names() {
        let (status, headers) = parse_head("HTTP/1.1 429 Too Many\r\nRetry-After: 60\r\n\r\n\0");
        assert_eq!((status, headers["retry-after"].as_str()), (429, "60"));
    }

    #[test]
    fn percent_encode_should_escape_spaces_and_thai() {
        assert_eq!(percent_encode("HC ก/b"), "HC%20%E0%B8%81%2Fb");
    }
}
