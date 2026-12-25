//! โหลดรูปไอคอนไอเทม + เก็บไว้ในเครื่อง. โหลดเฉพาะเมื่อผู้ใช้กดปุ่มจำรูป.
//!
//! แต่ละไฟล์คือรูปที่ย่อแล้ว: `[กว้างกี่ช่อง][สูงกี่ช่อง]` + พิกเซลขนาด [`CELL`] ต่อช่อง
//! + พิกเซลขนาด [`COARSE`] ต่อช่อง. ใช้ไฟล์ร่วมกับเวอร์ชัน Python ได้ จึงไม่ต้องโหลดซ้ำ.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows::Security::Cryptography::Core::{HashAlgorithmNames, HashAlgorithmProvider};
use windows::Security::Cryptography::CryptographicBuffer;

use crate::icon_match::library::{IconLibrary, IconSource};
use crate::icon_match::{CELL, COARSE};
use crate::image::{CHANNELS, Image};
use crate::log;
use crate::win::http::{Host, HttpClient, Request};
use crate::win::imaging::Picture;

const MAX_BYTES: usize = 2_000_000;
const TIMEOUT: Duration = Duration::from_secs(5);
const WORKERS: usize = 6;
const READERS: usize = 16;
/// ต่อไม่ติดติดกันเท่านี้ = เลิกลองเว็บนั้นในรอบนี้.
const HOST_STRIKES: u32 = 3;
const PROGRESS_EVERY: usize = 25;
/// รูปที่โหลดไม่ได้จะยังไม่ลองใหม่ภายในเวลานี้: เว็บรูปที่เงียบจะหน่วง F7 ได้ราวนาทีละครั้ง
/// และเน็ตที่กลับมาก็ได้รูปครบในการกดครั้งถัดไปหลังพ้นหนึ่งนาที.
const RETRY_AFTER: Duration = Duration::from_secs(60);

const SUFFIX: &str = ".v2.bgra";
const TEMP_SUFFIX: &str = ".v2.bgra.tmp";
/// รูปที่ไม่มีใครใช้แล้ว เก็บไว้เท่านี้ก่อนลบ.
const UNWANTED_AGE: Duration = Duration::from_secs(30 * 86_400);
/// ไฟล์ชั่วคราวที่เก่ากว่านี้คือเศษจากการเขียนที่ค้าง.
const TEMP_AGE: Duration = Duration::from_secs(3_600);

type Fetch = dyn Fn(&str) -> Result<Vec<u8>, FetchError> + Send + Sync;

/// โหลดรูปหนึ่งรูปไม่ได้.
#[derive(Debug)]
pub enum FetchError {
    /// ต่อเว็บไม่ติด.
    Unreachable(String),
    /// เว็บตอบ แต่ไม่มีรูปให้ (เช่น 404).
    Refused(String),
}

pub struct IconStore {
    folder: PathBuf,
    fetch: Box<Fetch>,
    library: Arc<IconLibrary>,
    /// ลิงก์ของรูปใน `library`.
    loaded: HashSet<Arc<str>>,
    /// ลิงก์ที่ขอรอบล่าสุดแต่ไม่ได้รูป.
    failed: HashSet<Arc<str>>,
    /// ถึงเวลานี้จึงลอง `failed` ใหม่.
    retry_at: Instant,
}

/// ผลการเตรียมคลังไอคอน.
pub struct LoadedIcons {
    pub library: Arc<IconLibrary>,
    /// จำนวนรูปที่ขอแต่ไม่ได้มา (ลองใหม่เมื่อกดอีกหลังพ้น [`RETRY_AFTER`]).
    pub missing: usize,
}

impl IconStore {
    pub fn new(folder: PathBuf, fetch: Box<Fetch>) -> Self {
        IconStore {
            folder,
            fetch,
            library: Arc::default(),
            loaded: HashSet::new(),
            failed: HashSet::new(),
            retry_at: Instant::now(),
        }
    }

    /// คลังของรูปที่ขอ โหลดเฉพาะรูปที่ยังไม่มีในเครื่อง. `on_progress(ได้แล้ว, ทั้งหมด)`.
    pub fn load(&mut self, urls: &[Arc<str>], on_progress: impl Fn(usize, usize)) -> io::Result<LoadedIcons> {
        // เทียบเป็นเซต: ดึงราคาใหม่แล้วลำดับรูปเปลี่ยนได้
        let same = urls.len() == self.loaded.len() + self.failed.len()
            && urls.iter().all(|url| self.loaded.contains(url) || self.failed.contains(url));
        // ถ้ารูปขาดเป็นส่วนใหญ่ (เช่นครั้งแรกตอนเน็ตหลุด) คลังแทบใช้ไม่ได้ จึงลองใหม่ทุกครั้งที่กด
        let waiting = self.failed.len() < self.loaded.len() && Instant::now() < self.retry_at;
        if same && (self.failed.is_empty() || waiting) {
            return Ok(LoadedIcons { library: self.library.clone(), missing: self.failed.len() });
        }
        fs::create_dir_all(&self.folder)?;
        let mut sources = self.read_all(urls);
        let missing: Vec<&Arc<str>> =
            urls.iter().zip(&sources).filter(|(_, source)| source.is_none()).map(|(url, _)| url).collect();
        if !missing.is_empty() {
            self.download(&missing, on_progress);
            for (url, source) in urls.iter().zip(&mut sources).filter(|(_, source)| source.is_none()) {
                *source = self.read(url);
            }
        }
        self.failed = urls
            .iter()
            .zip(&sources)
            .filter(|(_, source)| source.is_none())
            .map(|(url, _)| url.clone())
            .collect();
        self.retry_at = Instant::now() + RETRY_AFTER;
        let sources: Vec<IconSource> = sources.into_iter().flatten().collect();
        if self.failed.is_empty() {
            self.prune(urls);
        }
        if sources.len() != self.loaded.len()
            || !sources.iter().all(|source| self.loaded.contains(&source.key))
        {
            self.loaded = sources.iter().map(|source| source.key.clone()).collect();
            self.library = Arc::new(IconLibrary::new(sources));
        }
        Ok(LoadedIcons { library: self.library.clone(), missing: self.failed.len() })
    }

    /// อ่านหลายไฟล์พร้อมกัน: ตัวป้องกันไวรัสสแกนไฟล์ใหม่ทีละไฟล์ อ่านเรียงกันพันกว่าไฟล์อาจรอเป็นสิบวินาที.
    fn read_all(&self, urls: &[Arc<str>]) -> Vec<Option<IconSource>> {
        std::thread::scope(|scope| {
            let jobs: Vec<_> = urls
                .chunks(urls.len().div_ceil(READERS).max(1))
                .map(|urls| scope.spawn(|| urls.iter().map(|url| self.read(url)).collect::<Vec<_>>()))
                .collect();
            jobs.into_iter().flat_map(|job| job.join().unwrap_or_else(|panic| resume_unwind(panic))).collect()
        })
    }

    fn download(&self, urls: &[&Arc<str>], on_progress: impl Fn(usize, usize)) {
        let queue = Mutex::new(alternating_hosts(urls).into_iter());
        let strikes: Mutex<HashMap<Host, u32>> = Mutex::default();
        // หยิบผ่าน closure ให้ล็อกคิวปล่อยก่อนโหลด: ถ้าเขียน `lock` ใน `while let` ตรงๆ
        // ล็อกจะค้างทั้งรอบ แล้ว worker จะโหลดได้ทีละคน
        let next = || lock(&queue).next();
        let (done, results) = mpsc::channel();
        std::thread::scope(|scope| {
            for _ in 0..WORKERS {
                let done = done.clone();
                let (next, strikes) = (&next, &strikes);
                scope.spawn(move || {
                    while let Some((host, url)) = next() {
                        // ฝั่งรับอยู่จนทุก worker จบ จึงส่งไม่พลาด
                        let _ = done.send(self.download_one(host, url, strikes));
                    }
                });
            }
            drop(done);
            let mut saved = 0;
            for (count, ok) in (1..).zip(results) {
                saved += usize::from(ok);
                if count % PROGRESS_EVERY == 0 || count == urls.len() {
                    on_progress(saved, urls.len());
                }
            }
        });
    }

    fn download_one(&self, host: Host, url: &str, strikes: &Mutex<HashMap<Host, u32>>) -> bool {
        if lock(strikes).get(&host).is_some_and(|&count| count >= HOST_STRIKES) {
            return false;
        }
        let file = (self.fetch)(url);
        match &file {
            Err(FetchError::Unreachable(_)) => *lock(strikes).entry(host).or_default() += 1,
            Ok(_) | Err(FetchError::Refused(_)) => drop(lock(strikes).insert(host, 0)),
        }
        let saved = match file {
            Ok(file) => self.save(url, &file),
            Err(FetchError::Unreachable(reason) | FetchError::Refused(reason)) => Err(reason),
        };
        saved.inspect_err(|reason| log!("[icons] {url}: {reason}")).is_ok()
    }

    fn save(&self, url: &str, file: &[u8]) -> Result<(), String> {
        let data = shrunk_file(file).map_err(|error| error.to_string())?;
        let path = self.path(url).ok_or("คำนวณชื่อไฟล์ไม่ได้")?;
        let temp = path.with_extension("bgra.tmp");
        fs::write(&temp, data).and_then(|()| fs::rename(&temp, &path)).map_err(|error| error.to_string())
    }

    /// รูปจากในเครื่อง; `None` = ยังไม่มี หรือไฟล์ขาด.
    pub fn read(&self, url: &Arc<str>) -> Option<IconSource> {
        let data = fs::read(self.path(url)?).ok()?;
        let (&[cols, rows], pixels) = data.split_first_chunk()?;
        let image = |pixels: &[u8], cell: usize| {
            Image::new(pixels.to_vec(), usize::from(cols) * cell, usize::from(rows) * cell)
        };
        let (picture, coarse) =
            pixels.split_at_checked(usize::from(cols) * usize::from(rows) * CELL * CELL * CHANNELS)?;
        Some(IconSource { key: url.clone(), picture: image(picture, CELL)?, coarse: image(coarse, COARSE)? })
    }

    fn path(&self, url: &str) -> Option<PathBuf> {
        Some(self.folder.join(sha1_hex(url).ok()? + SUFFIX))
    }

    /// ลบรูปที่ไม่ได้ใช้นานแล้ว และเศษจากการเขียนที่ค้าง. ไฟล์อื่นในโฟลเดอร์ไม่ถูกแตะ.
    fn prune(&self, wanted: &[Arc<str>]) {
        let keep: HashSet<PathBuf> = wanted.iter().filter_map(|url| self.path(url)).collect();
        let entries = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        for path in entries.map(|entry| entry.path()).filter(|path| !keep.contains(path)) {
            let Some(max_age) = expiry(&path) else { continue };
            let age =
                path.metadata().and_then(|meta| meta.modified()).ok().and_then(|time| time.elapsed().ok());
            if age.is_some_and(|age| age > max_age)
                && let Err(error) = fs::remove_file(&path)
            {
                log!("[icons] ลบ {} ไม่ได้: {error}", path.display());
            }
        }
    }
}

/// อายุสูงสุดของไฟล์ในคลัง; `None` = ไม่ใช่ไฟล์ของเรา.
fn expiry(path: &Path) -> Option<Duration> {
    let name = path.file_name()?.to_str()?;
    let (hash, max_age) = match name.strip_suffix(SUFFIX) {
        Some(hash) => (hash, UNWANTED_AGE),
        None => (name.strip_suffix(TEMP_SUFFIX)?, TEMP_AGE),
    };
    (hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some(max_age)
}

/// สลับเว็บกัน เว็บที่เงียบจะได้ไม่ทำให้อีกเว็บต้องรอคิว. ลิงก์นอกรายชื่อถูกตัดทิ้ง.
fn alternating_hosts<'a>(urls: &[&'a Arc<str>]) -> Vec<(Host, &'a str)> {
    let mut ordered: Vec<(usize, Host, &str)> = Vec::new();
    let mut counts: HashMap<Host, usize> = HashMap::new();
    for url in urls {
        if let Some((host, _)) = split_url(url) {
            let turn = counts.entry(host).or_default();
            ordered.push((*turn, host, url));
            *turn += 1;
        }
    }
    ordered.sort_by_key(|(turn, ..)| *turn);
    ordered.into_iter().map(|(_, host, url)| (host, url)).collect()
}

/// (เว็บ, path) ของลิงก์รูป; `None` = ไม่ใช่ HTTPS จากเว็บรูปที่อนุญาต.
fn split_url(url: &str) -> Option<(Host, &str)> {
    let rest = url.strip_prefix("https://")?;
    [Host::PoeNinjaImages, Host::GggImages].into_iter().find_map(|host| {
        let path = rest.strip_prefix(host.name())?;
        path.starts_with('/').then_some((host, path))
    })
}

/// ตัวโหลดรูปจริงสำหรับ [`IconStore`].
pub fn image_fetcher(http: Arc<HttpClient>) -> Box<Fetch> {
    Box::new(move |url| {
        let (host, path) =
            split_url(url).ok_or_else(|| FetchError::Refused("ไม่โหลดรูปจากเว็บนอกรายชื่อ".to_owned()))?;
        let request = Request { max_bytes: MAX_BYTES, ..Request::get(host, path.to_owned(), TIMEOUT) };
        let response = http.send(&request).map_err(|error| FetchError::Unreachable(error.to_string()))?;
        if response.status == 200 {
            Ok(response.body)
        } else {
            Err(FetchError::Refused(format!("HTTP {}", response.status)))
        }
    })
}

/// ไฟล์รูป (png/webp) -> เนื้อไฟล์ที่เก็บในคลัง.
fn shrunk_file(file: &[u8]) -> windows::core::Result<Vec<u8>> {
    let picture = Picture::open(file)?;
    let (width, height) = picture.size()?;
    let (cols, rows) = cell_shape(width, height);
    let scaled = |cell: usize| picture.scaled(u32::from(cols) * cell as u32, u32::from(rows) * cell as u32);
    Ok([&[cols, rows], scaled(CELL)?.pixels(), scaled(COARSE)?.pixels()].concat())
}

/// ขนาดรูป -> จำนวนช่องที่ของชิ้นนั้นกิน. รูปยูนีค = 47px ต่อช่อง, รูปอื่นราว 106px
/// (มีตัวแปลกขนาด 80x80 = ช่องเดียว).
fn cell_shape(width: u32, height: u32) -> (u8, u8) {
    const UNIQUE: u32 = 47;
    const OTHER: u32 = 106;
    let unit = if width % UNIQUE <= 1 && height % UNIQUE <= 1 { UNIQUE } else { OTHER };
    let cells = |length: u32| (f64::from(length) / f64::from(unit)).round_ties_even().clamp(1.0, 255.0) as u8;
    (cells(width), cells(height))
}

fn sha1_hex(text: &str) -> windows::core::Result<String> {
    let algorithm = HashAlgorithmProvider::OpenAlgorithm(&HashAlgorithmNames::Sha1()?)?;
    let hash = algorithm.HashData(&CryptographicBuffer::CreateFromByteArray(text.as_bytes())?)?;
    Ok(CryptographicBuffer::EncodeToHexString(&hash)?.to_string_lossy())
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[test]
    fn split_url_should_accept_only_https_from_image_hosts() {
        let refused = [
            "http://web.poecdn.com/a.png",
            "https://web.poecdn.com.evil.test/a.png",
            "https://poe.ninja/a.png",
            "https://web.poecdn.com@evil.test/a.png",
        ];
        assert!(refused.iter().all(|url| split_url(url).is_none()));
        assert_eq!(split_url("https://web.poecdn.com/a.png"), Some((Host::GggImages, "/a.png")));
    }

    #[test]
    fn cell_shape_should_follow_picture_family() {
        let shapes = [(94, 188), (47, 47), (106, 106), (80, 80), (212, 106)].map(|(w, h)| cell_shape(w, h));
        assert_eq!(shapes, [(2, 4), (1, 1), (1, 1), (1, 1), (2, 1)]);
    }

    #[test]
    fn sha1_should_match_file_names_of_the_python_version() {
        assert_eq!(sha1_hex("abc").unwrap(), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    const PNG: &[u8] = include_bytes!("../img/divine.png");

    /// โฟลเดอร์ชั่วคราวที่ลบตัวเอง.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("poe-icons-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            Folder(path)
        }

        fn store(
            &self,
            fetch: impl Fn(&str) -> Result<Vec<u8>, FetchError> + Send + Sync + 'static,
        ) -> IconStore {
            IconStore::new(self.0.clone(), Box::new(fetch))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn urls(host: &str, count: usize) -> Vec<Arc<str>> {
        (0..count).map(|n| format!("https://{host}/{n}.png").into()).collect()
    }

    #[test]
    fn icons_should_be_downloaded_once_and_then_read_from_disk() {
        let folder = Folder::new("once");
        let urls = urls("web.poecdn.com", 2);
        let first = folder.store(|_| Ok(PNG.to_vec())).load(&urls, |_, _| {}).unwrap();
        assert_eq!((first.library.len(), first.missing), (2, 0));
        let offline = folder.store(|url| panic!("โหลดซ้ำ: {url}")).load(&urls, |_, _| {}).unwrap();
        assert_eq!((offline.library.len(), offline.missing), (2, 0));
    }

    #[test]
    fn icons_should_be_downloaded_at_the_same_time() {
        use std::sync::Condvar;
        let folder = Folder::new("together");
        let arrived = (Mutex::new(0), Condvar::new());
        // ตัวโหลดปลอมไม่ให้รูปจนกว่าจะมีคำขอค้างพร้อมกันครบทุก worker; มีเวลาจำกัด เทสต์จึงไม่ค้าง
        let mut store = folder.store(move |_| {
            let (count, changed) = &arrived;
            let mut count = lock(count);
            *count += 1;
            changed.notify_all();
            let (_count, wait) = changed
                .wait_timeout_while(count, Duration::from_secs(5), |count| *count < WORKERS)
                .unwrap_or_else(PoisonError::into_inner);
            if wait.timed_out() {
                return Err(FetchError::Refused("โหลดไม่พร้อมกัน".to_owned()));
            }
            Ok(PNG.to_vec())
        });
        let loaded = store.load(&urls("web.poecdn.com", WORKERS), |_, _| {}).unwrap();
        assert_eq!(loaded.missing, 0);
    }

    #[test]
    fn broken_file_should_be_downloaded_again() {
        let folder = Folder::new("broken");
        let urls = urls("web.poecdn.com", 1);
        let mut store = folder.store(|_| Ok(PNG.to_vec()));
        store.load(&urls, |_, _| {}).unwrap();
        fs::write(store.path(&urls[0]).unwrap(), b"\x01\x01half").unwrap();
        let again = folder.store(|_| Ok(PNG.to_vec())).load(&urls, |_, _| {}).unwrap();
        assert_eq!((again.library.len(), again.missing), (1, 0));
    }

    /// ตัวโหลดปลอมที่นับคำขอ: ขณะ `down` จะตอบว่าไม่มีรูปให้ลิงก์ที่ลงท้ายด้วย `gone`.
    fn flaky(folder: &Folder, gone: &'static str) -> (IconStore, Arc<AtomicBool>, Arc<AtomicUsize>) {
        let (down, asked) = (Arc::new(AtomicBool::new(true)), Arc::new(AtomicUsize::new(0)));
        let (offline, counter) = (down.clone(), asked.clone());
        let store = folder.store(move |url| {
            counter.fetch_add(1, Ordering::Relaxed);
            if offline.load(Ordering::Relaxed) && url.ends_with(gone) {
                return Err(FetchError::Refused("HTTP 404".to_owned()));
            }
            Ok(PNG.to_vec())
        });
        (store, down, asked)
    }

    #[test]
    fn missing_icon_should_not_be_asked_again_right_away() {
        let folder = Folder::new("pause");
        let (mut store, _, asked) = flaky(&folder, "/2.png");
        let mut urls = urls("web.poecdn.com", 3);
        let first = store.load(&urls, |_, _| {}).unwrap();
        urls.reverse();
        let second = store.load(&urls, |_, _| {}).unwrap();
        assert!(Arc::ptr_eq(&first.library, &second.library));
        assert_eq!((second.library.len(), second.missing, asked.load(Ordering::Relaxed)), (2, 1, 3));
    }

    #[test]
    fn missing_icon_should_return_after_the_pause() {
        let folder = Folder::new("return");
        let (mut store, down, _) = flaky(&folder, "/2.png");
        let urls = urls("web.poecdn.com", 3);
        store.load(&urls, |_, _| {}).unwrap();
        down.store(false, Ordering::Relaxed);
        store.retry_at = Instant::now();
        let loaded = store.load(&urls, |_, _| {}).unwrap();
        assert_eq!((loaded.library.len(), loaded.missing), (3, 0));
    }

    #[test]
    fn changed_icon_list_should_be_loaded_during_the_pause() {
        let folder = Folder::new("changed");
        let (mut store, _, _) = flaky(&folder, "/2.png");
        let mut urls = urls("web.poecdn.com", 3);
        store.load(&urls, |_, _| {}).unwrap();
        urls[2] = "https://web.poecdn.com/new.png".into();
        let replaced = store.load(&urls, |_, _| {}).unwrap();
        assert_eq!((replaced.library.len(), replaced.missing), (3, 0));
        let shorter = store.load(&urls[..2], |_, _| {}).unwrap();
        assert_eq!((shorter.library.len(), shorter.missing), (2, 0));
    }

    #[test]
    fn mostly_failed_load_should_be_retried_on_the_next_press() {
        // "" = พลาดทุกรูป (ออฟไลน์), "/1.png" = พลาดครึ่งหนึ่ง
        for gone in ["", "/1.png"] {
            let folder = Folder::new("offline");
            let (mut store, down, _) = flaky(&folder, gone);
            let urls = urls("web.poecdn.com", 2);
            assert!(store.load(&urls, |_, _| {}).unwrap().missing > 0);
            down.store(false, Ordering::Relaxed);
            let loaded = store.load(&urls, |_, _| {}).unwrap();
            assert_eq!((loaded.library.len(), loaded.missing), (2, 0));
        }
    }

    #[test]
    fn silent_host_should_be_given_up_without_losing_the_other() {
        let folder = Folder::new("silent");
        let asked = Arc::new(AtomicUsize::new(0));
        let counter = asked.clone();
        let mut store = folder.store(move |url| {
            if url.contains("poecdn") {
                counter.fetch_add(1, Ordering::Relaxed);
                return Err(FetchError::Unreachable("เงียบ".to_owned()));
            }
            Ok(PNG.to_vec())
        });
        let urls = [urls("web.poecdn.com", 40), urls("assets.poe.ninja", 5)].concat();
        let loaded = store.load(&urls, |_, _| {}).unwrap();
        assert_eq!((loaded.library.len(), loaded.missing), (5, 40));
        assert!(asked.load(Ordering::Relaxed) < HOST_STRIKES as usize + WORKERS);
    }
}
