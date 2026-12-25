//! จำรูปทั้งหน้าจอ: ภาพ -> ย่อ -> หาตาราง -> จำไอคอน -> ราคา (ปุ่ม F7).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use windows::core::Result;

use crate::geometry::{Area, Rect};
use crate::icon_match::layout::{Grid, Layout, find_grids, find_slots};
use crate::icon_match::library::{IconLibrary, Shape};
use crate::icon_match::matching::{IconHit, match_layout};
use crate::icon_match::numeral::{Tier, read_tier};
use crate::icon_match::parallel::in_order;
use crate::icon_match::tabs::{self, Placed};
use crate::icon_match::{CELL, CellKind};
use crate::image::Image;
use crate::models::{Currency, PriceEntry, PriceMap, PriceSnapshot};
use crate::ninja::VARIANT_SEP;
use crate::win::http::Host;
use crate::win::imaging::resize;

/// ขนาดช่องต่อความสูงหน้าต่างเกม (1080p = 52.67px): UI ของ PoE ยืดตามความสูงจออย่างเดียว.
const CELL_PER_HEIGHT: f64 = 52.67 / 1080.0;
/// โหมดจอยวาดกระเป๋าใหญ่กว่าตาราง Ritual ที่เปิดคู่กันเล็กน้อย จึงต้องลองทั้งสองขนาด.
const CELL_SCALES: [f64; 2] = [1.0, 54.0 / 52.67];
/// stash อยู่ชิดซ้าย กว้างไม่เกินเท่านี้ของความสูงหน้าต่างเกม.
const STASH_WIDTH: f64 = 0.65;
/// ช่องเดี่ยวน้อยกว่านี้ถือว่าเป็นของอย่างอื่นบนจอ.
const MIN_SLOTS: usize = 3;
/// ราคาต่างกันไม่เกินเท่านี้ ถือว่าโชว์ตัวเดียวแทนกันได้.
const SAME_PRICE: f64 = 1.3;
/// รูปในแท็บต้องตรงกับชื่อประจำช่องเกินสัดส่วนนี้ จึงเชื่อว่าเป็นแท็บนั้น.
const TRUSTED_TAB: f64 = 0.75;
/// หน้าต่างเล็กกว่านี้ไม่ใช่เกมที่เปิดเล่นอยู่.
const MIN_WINDOW: (i32, i32) = (400, 300);

type Candidates = Vec<(Arc<str>, PriceEntry)>;

/// ของหนึ่งชิ้นที่จำได้ พิกัดจอจริง. มีหลายชื่อได้ ถ้ารูปเหมือนกันหรือแยกไม่ออก.
#[derive(Clone, Debug)]
pub struct IconRow {
    pub bounds: Rect,
    pub candidates: Candidates,
    pub score: f64,
    /// มุมซ้ายบนของตารางที่ของชิ้นนี้อยู่.
    pub grid_origin: (f64, f64),
}

/// ราคาต่ำสุดที่เป็นไปได้ของของหนึ่งชิ้น.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IconPrice {
    pub value: f64,
    /// ไม่แน่ใจ = เป็นได้หลายอย่างที่ราคาต่างกัน หรือบางอย่างไม่รู้ราคา.
    pub certain: bool,
}

impl IconRow {
    /// `None` = ไม่มีข้อมูลซื้อขาย หรือไม่มีอัตราของหน่วยนี้.
    pub fn price(&self, unit: Currency) -> Option<IconPrice> {
        let values: Vec<f64> = self.candidates.iter().filter_map(|(_, entry)| entry.value(unit)).collect();
        let low = values.iter().copied().reduce(f64::min)?;
        let high = values.iter().copied().fold(low, f64::max);
        let certain = high <= low * SAME_PRICE && values.len() == self.candidates.len();
        Some(IconPrice { value: low, certain })
    }
}

#[derive(Clone, Debug, Default)]
pub struct IconScan {
    /// จำนวนตารางที่เจอ.
    pub layouts: usize,
    pub rows: Vec<IconRow>,
}

/// ลิงก์รูป -> ทุกอย่างที่ใช้รูปนั้น (ยูนีคนับแยกตามฐาน).
#[derive(Default)]
pub struct IconIndex {
    by_icon: HashMap<Arc<str>, PriceMap>,
    /// ลิงก์รูปทั้งหมด ตามลำดับที่เจอ ไม่ซ้ำ.
    pub icons: Vec<Arc<str>>,
}

impl IconIndex {
    pub fn new(snapshot: &PriceSnapshot) -> Self {
        let with_bases: HashSet<&str> =
            snapshot.variants.iter().filter_map(|(key, _)| key.split(VARIANT_SEP).next()).collect();
        let mut index = IconIndex::default();
        for (key, entry) in snapshot.variants.iter().chain(snapshot.prices.iter()) {
            let Some(icon) = &entry.icon else { continue };
            if with_bases.contains(&**key) && index.by_icon.contains_key(icon) {
                continue;
            }
            let prices = index.by_icon.entry(icon.clone()).or_insert_with(|| {
                index.icons.push(icon.clone());
                PriceMap::default()
            });
            prices.insert(key, entry.clone());
        }
        // ยังไม่มีราคาเลย = ปล่อยว่างไว้ ให้ผู้เรียกบอกผู้ใช้ให้รอ
        if !index.icons.is_empty() {
            for (name, icon) in unpriced().filter(|(name, _)| snapshot.prices.get(name).is_none()) {
                let icon: Arc<str> = icon.into();
                let prices = index.by_icon.entry(icon.clone()).or_insert_with(|| {
                    index.icons.push(icon.clone());
                    PriceMap::default()
                });
                prices.insert(name, PriceEntry { market: None, icon: Some(icon) });
            }
        }
        index
    }

    /// ราคาของชื่อนี้.
    fn entry(&self, name: &str) -> Option<&PriceEntry> {
        self.by_icon.values().find_map(|prices| prices.get(name))
    }

    /// ทุกอย่างที่ใช้รูปเหล่านี้.
    pub fn prices_of(&self, icons: &[Arc<str>]) -> PriceMap {
        let mut prices = PriceMap::default();
        for (name, entry) in icons.iter().filter_map(|icon| self.by_icon.get(icon)).flat_map(PriceMap::iter) {
            prices.insert(name, entry.clone());
        }
        prices
    }
}

/// (key, ลิงก์รูป) ของที่ซื้อขายได้แต่ poe.ninja ไม่มีราคา: ขึ้น `?` แทนราคาของชิ้นที่รูปคล้ายกัน.
/// ที่มา: รายการของเว็บเทรด GGG (`/api/trade2/data/static`) ลบด้วยชื่อที่ poe.ninja มี.
fn unpriced() -> impl Iterator<Item = (&'static str, String)> {
    let rows = include_str!("unpriced.tsv").lines().filter_map(|line| line.split_once('\t'));
    rows.map(|(name, path)| (name, format!("https://{}{path}", Host::GggImages.name())))
}

/// จำของทุกชิ้นบนจอ. `window` = พื้นที่หน้าต่างเกมในภาพ: ขนาดช่องขึ้นกับความสูงหน้าต่าง
/// จึงต้องรู้ถ้าเกมไม่ได้เต็มจอ; หาไม่เจอจะลองทั้งจอ.
pub fn scan_icons(
    screen: &Image,
    library: &IconLibrary,
    index: &IconIndex,
    window: Option<Area>,
) -> Result<IconScan> {
    let full = Area { left: 0, top: 0, width: screen.width() as i32, height: screen.height() as i32 };
    let windowed = window.and_then(|window| {
        let (left, top) = (window.left.max(0), window.top.max(0));
        let width = full.width.min(window.left + window.width) - left;
        let height = full.height.min(window.top + window.height) - top;
        // หน้าต่างล้นออกนอกจอ: ขนาดช่องยังขึ้นกับความสูงจริง ไม่ใช่ส่วนที่เห็น
        (width >= MIN_WINDOW.0 && height >= MIN_WINDOW.1)
            .then_some((Area { left, top, width, height }, window.height))
    });
    let whole = (full, full.height);
    for (area, game_height) in windowed.filter(|windowed| *windowed != whole).into_iter().chain([whole]) {
        let cropped = (area != full).then(|| screen.crop(area));
        let source = cropped.as_ref().unwrap_or(screen);
        let sightings = find_layouts(source, f64::from(game_height))?;
        if !sightings.is_empty() {
            let rows =
                sightings.iter().flat_map(|sighting| sighting.rows(source, library, index, area)).collect();
            return Ok(IconScan { layouts: sightings.len(), rows });
        }
    }
    Ok(IconScan::default())
}

/// กลุ่มช่องที่เจอ ในภาพที่ย่อด้วยอัตราหนึ่ง.
struct Sighting {
    layout: Layout,
    shrunk: Arc<Shrunk>,
    kind: CellKind,
    /// แท็บที่รู้จัก: มุมของช่อง -> ชื่อของสิ่งเดียวที่วางได้.
    names: HashMap<(i32, i32), String>,
}

/// ภาพที่ย่อให้หนึ่งช่องในเกม = [`CELL`] พิกเซล.
struct Shrunk {
    image: Image,
    scale: f64,
}

impl Shrunk {
    /// `cell_size` = ขนาดช่องที่หา เทียบกับช่องปกติ.
    fn new(source: &Image, game_height: f64, cell_size: f64) -> Result<Arc<Self>> {
        let scale = CELL as f64 / (CELL_PER_HEIGHT * game_height * cell_size);
        Ok(Arc::new(Shrunk { image: resize(source, scale)?, scale }))
    }
}

impl Sighting {
    /// `source` = ภาพก่อนย่อ ที่มุมซ้ายบนอยู่ที่มุมของ `area` บนจอ.
    fn rows(&self, source: &Image, library: &IconLibrary, index: &IconIndex, area: Area) -> Vec<IconRow> {
        let scale = self.shrunk.scale;
        let on_screen = |x: f64, y: f64| (f64::from(area.left) + x / scale, f64::from(area.top) + y / scale);
        let origin = self.layout.origin();
        let hits = match_layout(&self.shrunk.image, &self.layout, library, &self.kind);
        let mut answers: Vec<Answer> = hits
            .into_iter()
            .map(|hit| {
                // ช่องเล็กและของชิ้นใหญ่ไม่มีเลขให้อ่าน
                let tier = (self.kind.size == 1.0 && hit.shape == Shape::SINGLE).then(|| {
                    let corner = (f64::from(hit.x) / scale, f64::from(hit.y) / scale);
                    read_tier(source, corner, CELL as f64 / scale)
                });
                let candidates = of_tier(index.prices_of(&hit.icons), tier);
                Answer { hit, tier, candidates }
            })
            .collect();
        self.settle(&mut answers, index);
        answers
            .into_iter()
            .filter_map(|Answer { hit, candidates, .. }| {
                let (x, y) = on_screen(f64::from(hit.x), f64::from(hit.y));
                let size = |cells: usize| (cells * CELL) as f64 / scale;
                let bounds = Rect { x, y, w: size(hit.shape.cols), h: size(hit.shape.rows) };
                let grid_origin = on_screen(origin.0, origin.1);
                (!candidates.is_empty()).then_some(IconRow {
                    bounds,
                    candidates,
                    score: hit.score,
                    grid_origin,
                })
            })
            .collect()
    }

    /// แท็บที่รู้จัก: ช่องหนึ่งวางได้อย่างเดียว จึงใช้ตำแหน่งตัดสินรูปที่คล้ายกันและเลขขั้นที่ถูกบัง.
    /// ถ้ารูปส่วนใหญ่ไม่ตรงกับชื่อประจำช่อง แปลว่าไม่ใช่แท็บนั้น จึงเชื่อรูปอย่างเดียว.
    fn settle(&self, answers: &mut [Answer], index: &IconIndex) {
        let mut fixed: Vec<(&mut Answer, &String)> = answers
            .iter_mut()
            .filter_map(|answer| {
                let name = self.names.get(&(answer.hit.x, answer.hit.y))?;
                Some((answer, name))
            })
            .collect();
        let agreeing = fixed.iter().filter(|(answer, name)| answer.allows(name, index)).count();
        if (agreeing as f64) < fixed.len() as f64 * TRUSTED_TAB {
            return;
        }
        for (answer, name) in &mut fixed {
            if let Some(entry) = index.entry(name) {
                answer.candidates = vec![(Arc::from(name.as_str()), entry.clone())];
            }
        }
    }
}

/// ของหนึ่งชิ้นที่จำได้จากรูป กับสิ่งที่เป็นไปได้.
struct Answer {
    hit: IconHit,
    tier: Option<Tier>,
    candidates: Candidates,
}

impl Answer {
    /// รูปและเลขขั้นไม่ขัดกับชื่อนี้. ไม่เห็นเลข = อาจถูกบัง จึงไม่นับว่าขัด.
    fn allows(&self, name: &str, index: &IconIndex) -> bool {
        match self.tier {
            Some(Tier::Greater | Tier::Perfect) => self.candidates.iter().any(|(known, _)| **known == *name),
            Some(Tier::Base) | None => index.prices_of(&self.hit.icons).get(name).is_some(),
        }
    }
}

/// ช่องเดี่ยวนอกตารางที่เจอแล้ว. ช่องของแท็บ essence เล็กกว่าแท็บอื่น จึงต้องหาอีกขนาดถ้ายังไม่เจอแท็บที่รู้จัก.
fn find_single_slots(
    source: &Image,
    game_height: f64,
    normal: Arc<Shrunk>,
    picked: &[FoundGrid],
) -> Result<Option<Sighting>> {
    let slots_in = |shrunk: &Shrunk| {
        let grids = picked.iter().map(|found| found.grid.scaled(shrunk.scale / found.shrunk.scale));
        let slots = find_slots(&shrunk.image, &grids.collect::<Vec<_>>());
        (slots.len() >= MIN_SLOTS).then_some(slots)
    };
    let sighting = |shrunk, kind, Placed { corners, names }| Sighting {
        layout: Layout::Slots(corners),
        shrunk,
        kind,
        names,
    };
    let slots = slots_in(&normal);
    if let Some(tab) = slots.as_ref().and_then(|slots| tabs::place(slots, &CellKind::SINGLE)) {
        return Ok(Some(sighting(normal, CellKind::SINGLE, tab)));
    }
    let small = Shrunk::new(source, game_height, CellKind::ESSENCE.size)?;
    if let Some(tab) = slots_in(&small).and_then(|slots| tabs::place(&slots, &CellKind::ESSENCE)) {
        return Ok(Some(sighting(small, CellKind::ESSENCE, tab)));
    }
    let unknown = |corners| Placed { corners, ..Placed::default() };
    Ok(slots.map(|corners| sighting(normal, CellKind::SINGLE, unknown(corners))))
}

/// ตารางที่เจอ พร้อมภาพที่ใช้หา.
struct FoundGrid {
    grid: Grid,
    shrunk: Arc<Shrunk>,
    kind: CellKind,
}

impl FoundGrid {
    /// ระยะช่องที่วัดได้ห่างจากขนาดที่คาดไว้เท่าไร.
    fn misfit(&self) -> f64 {
        (self.grid.pitch_x - CELL as f64).abs() + (self.grid.pitch_y - CELL as f64).abs()
    }

    /// กรอบบนภาพก่อนย่อ.
    fn bounds(&self) -> Rect {
        let grid = self.grid.scaled(1.0 / self.shrunk.scale);
        Rect { x: grid.x, y: grid.y, w: grid.right() - grid.x, h: grid.bottom() - grid.y }
    }
}

fn find_layouts(source: &Image, game_height: f64) -> Result<Vec<Sighting>> {
    let grids_in = |shrunk: &Arc<Shrunk>, kind: CellKind| -> Vec<FoundGrid> {
        find_grids(&shrunk.image, kind.cols)
            .into_iter()
            .map(|grid| FoundGrid { grid, shrunk: shrunk.clone(), kind })
            .collect()
    };
    let stash_width = |height: f64| (height * STASH_WIDTH).round_ties_even() as i32;

    let left = Area { left: 0, top: 0, width: stash_width(game_height), height: source.height() as i32 };
    let left = source.crop(left);
    // ย่อและหาตารางทีละขนาด; ช่องเล็กขนาดที่สองใช้ต่อเมื่อขนาดแรกไม่เจอ
    let passes = [
        (source, CELL_SCALES[0], CellKind::NORMAL),
        (source, CELL_SCALES[1], CellKind::NORMAL),
        (&left, CELL_SCALES[0], CellKind::SMALL),
        (&left, CELL_SCALES[1], CellKind::SMALL),
    ];
    let mut done = Vec::new();
    in_order(
        passes.len(),
        || (),
        |(), at| {
            let (image, scale, kind) = passes[at];
            let shrunk = Shrunk::new(image, game_height, scale * kind.size)?;
            let mut grids = grids_in(&shrunk, kind);
            let small = kind.size == CellKind::SMALL.size;
            // แคบกว่า 24 ช่องมาก = จับลายอื่นบนจอ
            grids.retain(|found| !small || found.grid.cols * 3 >= CellKind::SMALL.cols * 2);
            let last = small && !grids.is_empty();
            Ok((shrunk, grids, last))
        },
        |pass: Result<_>| {
            let enough = pass.as_ref().map_or(true, |&(.., last)| last);
            done.push(pass);
            enough
        },
    );
    let mut normal = None;
    let mut found = Vec::new();
    for pass in done {
        let (shrunk, grids, _) = pass?;
        normal.get_or_insert(shrunk);
        found.extend(grids);
    }
    let Some(normal) = normal else { return Ok(Vec::new()) };

    let picked = without_overlaps(found);
    // เปิด stash แบบตารางช่องเล็กอยู่ = ไม่มีแท็บช่องเดี่ยว
    let singles = if picked.iter().any(|found| found.kind.size == CellKind::SMALL.size) {
        None
    } else {
        find_single_slots(&left, game_height, normal, &picked)?
    };
    let grids = picked.into_iter().map(|found| Sighting {
        layout: Layout::Grid(found.grid),
        shrunk: found.shrunk,
        kind: found.kind,
        names: HashMap::new(),
    });
    Ok(grids.chain(singles).collect())
}

/// ตารางเดียวกันอาจเจอในหลายขนาดช่อง: เอาอันที่กว้างครบก่อน (อันที่ขนาดผิดมักจับได้แค่บางส่วน)
/// แล้วค่อยดูว่าระยะช่องพอดีกว่า.
fn without_overlaps(mut found: Vec<FoundGrid>) -> Vec<FoundGrid> {
    found.sort_by(|a, b| b.grid.cols.cmp(&a.grid.cols).then(a.misfit().total_cmp(&b.misfit())));
    let mut picked: Vec<FoundGrid> = Vec::new();
    for candidate in found {
        let bounds = candidate.bounds();
        if !picked.iter().any(|known| known.bounds().overlaps(&bounds)) {
            picked.push(candidate);
        }
    }
    picked
}

/// exalted / greater exalted / perfect exalted ใช้รูปเดียวกัน ต่างที่เลข II, III มุมช่อง: เหลือขั้นที่ตรง.
fn of_tier(prices: PriceMap, tier: Option<Tier>) -> Candidates {
    let all = || prices.iter().map(|(name, entry)| (name.clone(), entry.clone())).collect();
    let Some(tier) = tier else { return all() };
    let bases: HashSet<&str> = prices.iter().map(|(name, _)| base_name(name)).collect();
    let mut bases = bases.into_iter();
    let (Some(base), None) = (bases.next(), bases.next()) else { return all() };
    // rune มีสามขั้นเหมือนกัน แต่เกมไม่เขียนเลขขั้นให้
    if prices.len() == 1 || !base.split_whitespace().any(|word| word == "orb") {
        return all();
    }
    let name = match tier {
        Tier::Base => base.to_owned(),
        Tier::Greater => format!("greater {base}"),
        Tier::Perfect => format!("perfect {base}"),
    };
    prices.get(&name).map_or_else(all, |entry| vec![(Arc::from(name.as_str()), entry.clone())])
}

fn base_name(name: &str) -> &str {
    let name = name.strip_prefix("greater ").unwrap_or(name);
    name.strip_prefix("perfect ").unwrap_or(name)
}
