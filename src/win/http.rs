//! คำขอ HTTPS ผ่าน WinHTTP ของ Windows.
//!
//! ต่อได้เฉพาะเว็บใน [`Host`] ไม่ตาม redirect ไม่ส่งและไม่เก็บ cookie (ดู SECURITY.md).

use std::collections::HashMap;
use std::ffi::c_void;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use windows::Win32::Foundation::{GetLastError, WIN32_ERROR};
use windows::Win32::Networking::WinHttp::{
    ERROR_WINHTTP_TIMEOUT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DECOMPRESSION_FLAG_DEFLATE,
    WINHTTP_DECOMPRESSION_FLAG_GZIP, WINHTTP_DISABLE_AUTHENTICATION, WINHTTP_DISABLE_COOKIES,
    WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_OPTION_DECOMPRESSION,
    WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_OPTION_ENABLE_HTTP_PROTOCOL, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_PROTOCOL_FLAG_HTTP2, WINHTTP_QUERY_RAW_HEADERS_CRLF,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::core::{Error, HRESULT, HSTRING, PCWSTR, w};

use crate::log;

const HTTPS_PORT: u16 = 443;
const TIMED_OUT: HRESULT = WIN32_ERROR(ERROR_WINHTTP_TIMEOUT).to_hresult();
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
    /// การเชื่อมต่อที่ใช้ซ้ำผูกอยู่กับ session: เปลี่ยน session = ทิ้งการเชื่อมต่อเดิมทั้งหมด.
    session: Mutex<Arc<Handle>>,
}

impl HttpClient {
    pub fn new() -> Result<Self, HttpError> {
        Ok(HttpClient { session: Mutex::new(Arc::new(Self::open_session()?)) })
    }

    fn open_session() -> Result<Handle, HttpError> {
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
        // สองตัวนี้แค่ทำให้เร็วขึ้น: Windows รุ่นเก่าที่ไม่รู้จักก็ใช้แบบเดิมต่อ.
        // คลายบีบอัดแล้ว WinHTTP ตัด Content-Length ทิ้ง และ max_bytes นับขนาดหลังคลาย
        let speedups = [
            (
                WINHTTP_OPTION_DECOMPRESSION,
                WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE,
                "การบีบอัด",
            ),
            (WINHTTP_OPTION_ENABLE_HTTP_PROTOCOL, WINHTTP_PROTOCOL_FLAG_HTTP2, "HTTP/2"),
        ];
        for (option, value, name) in speedups {
            if let Err(error) = session.set_option(option, value) {
                // ไม่ใช้ Display: มันขึ้นต้นว่าต่อเน็ตไม่ได้
                log!("[http] เปิด{name}ไม่ได้ ใช้แบบเดิม: {error:?}");
            }
        }
        Ok(session)
    }

    /// ทุกรหัสตอบกลับ (รวม redirect และ error) คืนเป็น [`Response`].
    pub fn send(&self, request: &Request) -> Result<Response, HttpError> {
        // ถือ Arc ไว้จนอ่านจบ: thread อื่นเปลี่ยน session ระหว่างนี้ได้โดยคำขอนี้ไม่ล้ม
        let session = self.session().clone();
        let result = session
            .connect(request.host)
            .and_then(|connection| connection.open_request(request, WINHTTP_FLAG_SECURE)?.exchange(request));
        if matches!(&result, Err(HttpError::Connection(error)) if error.code() == TIMED_OUT) {
            self.renew(&session);
        }
        result
    }

    /// HTTP/2 ใช้สายเดียวร่วมกันทุกคำขอ และ WinHTTP ยังใช้สายที่เงียบไปแล้วต่อหลังหมดเวลา
    /// จึงเปิด session ใหม่ ให้ครั้งถัดไปต่อสายใหม่.
    fn renew(&self, failed: &Arc<Handle>) {
        let mut current = self.session();
        // หลายคำขอหมดเวลาพร้อมกัน เปลี่ยนครั้งเดียวพอ
        if Arc::ptr_eq(&current, failed) {
            match Self::open_session() {
                Ok(session) => *current = Arc::new(session),
                Err(error) => log!("[http] เปิด session ใหม่ไม่ได้ ใช้อันเดิม: {error}"),
            }
        }
    }

    fn session(&self) -> MutexGuard<'_, Arc<Handle>> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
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

    /// เรียกบน session.
    fn connect(&self, host: Host) -> Result<Handle, HttpError> {
        // SAFETY: session ยังเปิดอยู่ตลอดอายุของ self
        Handle::from_raw(unsafe { WinHttpConnect(self.0, &HSTRING::from(host.name()), HTTPS_PORT, 0) })
    }

    fn set_option(&self, option: u32, value: u32) -> Result<(), HttpError> {
        // SAFETY: ตัวเลือกที่ใช้ทั้งหมดรับค่า u32
        Ok(unsafe { WinHttpSetOption(Some(self.0), option, Some(&value.to_ne_bytes())) }?)
    }

    /// ส่งคำขอบน handle ที่เปิดแล้ว และอ่านคำตอบจนจบ.
    fn exchange(&self, request: &Request) -> Result<Response, HttpError> {
        self.transmit(request)?;
        let (status, headers) = parse_head(&self.raw_headers()?);
        let body = self.read_body(request.max_bytes)?;
        let expected = headers.get("content-length").and_then(|length| length.parse().ok());
        match expected {
            Some(expected) if expected != body.len() => {
                Err(HttpError::Truncated { received: body.len(), expected })
            }
            _ => Ok(Response { status, headers, body }),
        }
    }

    fn open_request(
        &self,
        request: &Request,
        flags: WINHTTP_OPEN_REQUEST_FLAGS,
    ) -> Result<Handle, HttpError> {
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
                flags,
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

/// (รหัสตอบกลับ, header) จาก "HTTP/1.1 200 OK\r\nName: value\r\n...". บน HTTP/2 WinHTTP ให้ "HTTP/1.1 200 "
/// ที่ไม่มีข้อความหลังรหัส.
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
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn parse_head_should_read_status_and_lowercase_names() {
        let (status, headers) = parse_head("HTTP/1.1 429 Too Many\r\nRetry-After: 60\r\n\r\n\0");
        assert_eq!((status, headers["retry-after"].as_str()), (429, "60"));
    }

    #[test]
    fn parse_head_should_read_an_http2_status_line_without_a_reason() {
        let (status, headers) = parse_head("HTTP/1.1 429 \r\nx-rate-limit-rules: Ip\r\n\r\n\0");
        assert_eq!((status, headers["x-rate-limit-rules"].as_str()), (429, "Ip"));
    }

    /// gzip ของ 'a' 100,000 ตัว: บีบเหลือ 133 ไบต์.
    const GZIP: &[u8] =
        b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x02\xff\xed\xc1\x31\x01\x00\x00\x00\xc2\xa0\xac\xeb\x5f\xc2\x1a\
        \x1e\x40\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\
        \x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\
        \x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\
        \x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\
        \x00\x00\x00\xaf\x06\x87\xfa\xe2\x1b\xa0\x86\x01\x00";

    /// รับคำขอเดียวจาก client จริง (HTTP ธรรมดาบน loopback) ตอบ `reply` แล้วปิดสาย.
    fn fetch_from_loopback(reply: Vec<u8>, max_bytes: usize) -> Result<Response, HttpError> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                head.push(byte[0]);
            }
            // client ที่เลิกอ่านกลางทาง (TooLarge) ทำให้เขียนไม่จบได้
            let _ = stream.write_all(&reply);
        });
        let session = HttpClient::open_session().unwrap();
        let connection = Handle::from_raw(unsafe {
            // SAFETY: session ยังเปิดอยู่ตลอดอายุของ session
            WinHttpConnect(session.0, w!("127.0.0.1"), port, 0)
        })
        .unwrap();
        let request =
            Request { max_bytes, ..Request::get(Host::PoeNinja, "/".into(), Duration::from_secs(5)) };
        let result = connection.open_request(&request, Default::default()).unwrap().exchange(&request);
        server.join().unwrap();
        result
    }

    /// คำตอบที่ตัดเนื้อเหลือ `sent` ไบต์ โดยหัวยังบอกว่ามีครบ `body`.
    fn reply(encoding: &str, chunked: bool, body: &[u8], sent: usize) -> Vec<u8> {
        let framing = if chunked {
            format!("Transfer-Encoding: chunked\r\n\r\n{:x}\r\n", body.len())
        } else {
            format!("Content-Length: {}\r\n\r\n", body.len())
        };
        let mut reply = format!("HTTP/1.1 200 OK\r\nContent-Encoding: {encoding}\r\n{framing}").into_bytes();
        reply.extend_from_slice(&body[..sent]);
        if chunked && sent == body.len() {
            reply.extend_from_slice(b"\r\n0\r\n\r\n");
        }
        reply
    }

    #[test]
    fn send_should_decode_gzip_replies() {
        for chunked in [false, true] {
            let response = fetch_from_loopback(reply("gzip", chunked, GZIP, GZIP.len()), 1 << 20).unwrap();
            assert_eq!(response.body, vec![b'a'; 100_000], "chunked={chunked}");
        }
    }

    #[test]
    fn send_should_fail_when_the_body_is_cut() {
        let plain = [b'a'; 1000];
        for (encoding, body) in [("identity", &plain[..]), ("gzip", GZIP)] {
            for chunked in [false, true] {
                let result = fetch_from_loopback(reply(encoding, chunked, body, body.len() / 2), 1 << 20);
                assert!(result.is_err(), "{encoding} chunked={chunked}: {result:?}");
            }
        }
    }

    #[test]
    fn send_should_limit_the_decoded_size() {
        // ตัวบีบอัดเล็กกว่าเพดาน แต่คลายแล้วเกิน
        let result = fetch_from_loopback(reply("gzip", false, GZIP, GZIP.len()), 1000);
        assert!(matches!(result, Err(HttpError::TooLarge)), "{result:?}");
    }

    #[test]
    fn percent_encode_should_escape_spaces_and_thai() {
        assert_eq!(percent_encode("HC ก/b"), "HC%20%E0%B8%81%2Fb");
    }
}
