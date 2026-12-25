//! เทียบของในแต่ละช่องกับคลังไอคอน. ช่องที่ไม่มั่นใจถูกเว้นว่าง ไม่เดา.

use std::collections::HashMap;
use std::sync::Arc;

use super::layout::{CellShift, Grid, Layout, background};
use super::library::{IconGroup, IconLibrary, RowStats, Shape};
use super::parallel::{in_order, threads};
use super::stencil::{Stencil, patch};
use super::{CELL, COARSE, CellKind, Cover, FINE, Marks, NumberPlace};
use crate::image::Image;

/// ตัวรองห่างไม่ถึงเท่านี้ = แยกไม่ออก.
const TIE_MARGIN: f64 = 0.04;
/// ชิ้นที่เริ่มจากช่องที่ดูว่างต้องมั่นใจกว่าปกติ: ส่วนหนึ่งของของชิ้นใหญ่ที่ไม่รู้จัก
/// หลุดมาเป็นของชิ้นเล็กได้คะแนนถึง 0.91.
const HIDDEN_MIN_SCORE: f64 = 0.93;
/// เชื่อได้เลย: ไม่ต้องลองขนาดอื่น และใช้วัดระยะเหลื่อมของตารางได้.
const CERTAIN: f64 = 0.93;
/// จำได้ชัดกี่ชิ้นถึงพอวัดระยะเหลื่อมของตาราง (และน้อยสุดที่ยังวัดได้).
const SETTLE_ON: usize = 9;
const SETTLE_LEAST: usize = 3;
/// เว้นที่ตัวเลขสองแบบ คะแนนต่างกันไม่ถึงเท่านี้ = เข้ากันดีเท่ากัน.
const SAME_FIT: f64 = 0.03;
/// เหลือพิกเซลให้เทียบน้อยกว่า `SCANT` ของช่อง ต้องได้คะแนนถึง `SCANT_SCORE`.
const SCANT: f64 = 0.13;
const SCANT_SCORE: f64 = 0.90;
/// ชั้นคัดก่อนเลื่อน / หลังเลื่อน: ต่ำกว่านี้ไม่ไปต่อ.
const SCREEN_START: f64 = 0.45;
const SCREEN_MIN: f64 = 0.6;
/// ตัวเลขบังเกินเท่านี้ของช่อง = เหลือหลักฐานน้อย.
const CROWDED: f64 = 0.3;
/// รู้ตำแหน่งแล้ว ชั้นคัดแม่นขึ้น จึงลองแค่เท่านี้.
const EXACT_TRIES: usize = 12;

const ONE_DIGIT: Marks = Marks([Some(Cover::new(6, 8, 20, 24)), None]);

/// ของหนึ่งชิ้นที่จำได้ พิกัดเป็นพิกเซลของภาพที่ย่อแล้ว.
#[derive(Clone, Debug, PartialEq)]
pub struct IconHit {
    pub x: i32,
    pub y: i32,
    pub shape: Shape,
    /// ไอคอนที่คะแนนใกล้กันจนแยกไม่ออก (ตัวแรก = คะแนนสูงสุด).
    pub icons: Vec<Arc<str>>,
    pub score: f64,
}

type Offset = (i32, i32);

/// ผลเทียบที่ดีที่สุด ณ ตำแหน่งหนึ่ง.
#[derive(Clone)]
struct Best {
    score: f64,
    /// ลำดับใน `IconGroup::icons`; หลายตัว = แยกไม่ออก.
    icons: Vec<usize>,
    offset: Offset,
}

struct Found<'a> {
    group: &'a IconGroup,
    best: Best,
}

/// (ช่องซ้าย, ช่องบน, ขนาด) ของการเทียบหนึ่งครั้ง.
type Place = (usize, usize, Shape);

/// รูปหนึ่งตัวในรอบตัดสิน ที่ระยะเลื่อนที่เข้ากันที่สุด.
struct Contender {
    icon: usize,
    score: f64,
    stencil: Stencil,
    offset: Offset,
}

pub fn match_layout(image: &Image, layout: &Layout, library: &IconLibrary, kind: &CellKind) -> Vec<IconHit> {
    let mut matcher =
        Matcher { image, library, kind, exact: false, stats: HashMap::new(), ready: HashMap::new() };
    let mut board = Board::new(image, layout);
    if board.is_done() {
        return Vec::new();
    }
    let settled = match layout {
        Layout::Grid(grid) => matcher.settle(grid, &board).map(Layout::Grid),
        Layout::Slots(_) => None,
    };
    matcher.exact = settled.is_some();
    let layout = settled.as_ref().unwrap_or(layout);

    let mut hits = Vec::new();
    matcher.prepare(layout, &board, &board.waiting());
    for (col, row) in board.waiting() {
        // ไม่รออยู่แล้ว = ชิ้นก่อนครอบไปแล้ว
        if board.background(col, row).is_some()
            && let Some(found) = matcher.best_at(layout, &board, col, row)
        {
            hits.push(matcher.take(layout, &mut board, col, row, found));
        }
    }
    if board.is_done() {
        return hits;
    }

    // ของชิ้นใหญ่ที่รูปบังพื้นหลังช่องซ้ายบนมิด: ช่องนั้นดูว่าง จึงยังไม่เคยเป็นจุดเริ่ม.
    // ทำหลังรอบแรก จะได้ไม่แย่งช่องจากของที่จำได้แล้ว
    matcher.prepare(layout, &board, &board.blank().collect::<Vec<_>>());
    let mut hidden: Vec<(usize, usize, Found)> = board
        .blank()
        .filter_map(|(col, row)| Some((col, row, matcher.best_at(layout, &board, col, row)?)))
        .filter(|(_, _, found)| found.best.score >= HIDDEN_MIN_SCORE)
        .collect();
    hidden.sort_by(|a, b| b.2.best.score.total_cmp(&a.2.best.score));
    for (col, row, found) in hidden {
        if !board.is_taken(col, row, found.group.shape) {
            hits.push(matcher.take(layout, &mut board, col, row, found));
        }
    }
    hits
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CellState {
    /// ไม่เห็นพื้นหลังของช่องที่มีของ.
    Blank,
    /// มีของที่ยังจำไม่ได้ พร้อมสีพื้นหลัง.
    Waiting([u8; 3]),
    Taken,
}

/// สถานะของทุกช่องระหว่างจำของ.
struct Board {
    cols: usize,
    rows: usize,
    cells: Vec<CellState>,
}

impl Board {
    fn new(image: &Image, layout: &Layout) -> Self {
        let (cols, rows) = (layout.cols(), layout.rows());
        let state = |(col, row): (usize, usize)| {
            let (x, y) = layout.cell(col, row);
            let inside = |at: i32, limit: usize| usize::try_from(at).ok().filter(|at| at + CELL <= limit);
            let tint = inside(x, image.width())
                .zip(inside(y, image.height()))
                .and_then(|(x, y)| background(image, x, y));
            tint.map_or(CellState::Blank, CellState::Waiting)
        };
        let cells = (0..rows).flat_map(|row| (0..cols).map(move |col| (col, row))).map(state).collect();
        Board { cols, rows, cells }
    }

    fn get(&self, col: usize, row: usize) -> CellState {
        self.cells[row * self.cols + col]
    }

    fn background(&self, col: usize, row: usize) -> Option<[u8; 3]> {
        match self.get(col, row) {
            CellState::Waiting(colour) => Some(colour),
            CellState::Blank | CellState::Taken => None,
        }
    }

    fn is_done(&self) -> bool {
        !self.cells.iter().any(|cell| matches!(cell, CellState::Waiting(_)))
    }

    fn positions(&self) -> impl Iterator<Item = (usize, usize)> + use<> {
        let (cols, rows) = (self.cols, self.rows);
        (0..rows).flat_map(move |row| (0..cols).map(move |col| (col, row)))
    }

    fn waiting(&self) -> Vec<(usize, usize)> {
        self.positions().filter(|&(col, row)| self.background(col, row).is_some()).collect()
    }

    fn blank(&self) -> impl Iterator<Item = (usize, usize)> {
        self.positions().filter(|&(col, row)| self.get(col, row) == CellState::Blank)
    }

    fn covered(col: usize, row: usize, shape: Shape) -> impl Iterator<Item = (usize, usize)> {
        (0..shape.cols).flat_map(move |a| (0..shape.rows).map(move |b| (col + a, row + b)))
    }

    fn is_taken(&self, col: usize, row: usize, shape: Shape) -> bool {
        Self::covered(col, row, shape).any(|(col, row)| self.get(col, row) == CellState::Taken)
    }

    /// สีพื้นหลังของชิ้นขนาดนี้ที่เริ่มจากช่องนี้; `None` = วางไม่ได้.
    fn room_for(&self, col: usize, row: usize, shape: Shape) -> Option<[u8; 3]> {
        if col + shape.cols > self.cols || row + shape.rows > self.rows || self.is_taken(col, row, shape) {
            return None;
        }
        let mut tints = Self::covered(col, row, shape).filter_map(|(col, row)| self.background(col, row));
        let first = tints.next()?;
        // ของชิ้นใหญ่อาจบังพื้นหลังจนบางช่องดูว่าง ขอแค่ครึ่งหนึ่งที่เห็นพื้นหลัง
        ((1 + tints.count()) * 2 >= shape.cols * shape.rows).then_some(first)
    }

    fn take(&mut self, col: usize, row: usize, shape: Shape) {
        for (col, row) in Self::covered(col, row, shape) {
            self.cells[row * self.cols + col] = CellState::Taken;
        }
    }
}

struct Matcher<'a> {
    image: &'a Image,
    library: &'a IconLibrary,
    kind: &'a CellKind,
    /// วัดตำแหน่งรูปในตารางแล้ว จึงไม่ต้องลองเลื่อนไกล.
    exact: bool,
    /// ค่าสถิติของชั้นคัด ใช้ซ้ำข้ามช่องที่ตัวเลขทับแบบเดียวกัน.
    stats: HashMap<(Shape, usize, Marks), Vec<Option<RowStats>>>,
    /// ผลเทียบที่คิดไว้แล้ว ด้วยตารางและ `exact` ปัจจุบัน. สีพื้นของที่หนึ่งไม่เปลี่ยนตลอดการจำ
    /// (ช่องที่ถูกจับจองไปแล้ว `room_for` จะไม่ให้เทียบอีก) จึงใช้แทนการเทียบใหม่ได้.
    ready: HashMap<Place, Option<Best>>,
}

impl<'a> Matcher<'a> {
    /// เลื่อนตารางให้ตรงกับรูปไอเทม. เกมวางรูปเหลื่อมจากเส้นเท่ากันทุกช่อง จึงวัดจากไม่กี่ช่องที่จำได้ชัด
    /// แล้วใช้กับทุกช่อง. `None` = วัดไม่ได้.
    fn settle(&mut self, grid: &Grid, board: &Board) -> Option<Grid> {
        const STRIDE: usize = 5;
        let group = self.library.group(Shape::SINGLE)?;
        let waiting = board.waiting();
        let layout = Layout::Grid(*grid);
        // หยิบแบบกระโดด ให้ได้ช่องที่กระจายทั่วตาราง
        let spread: Vec<(usize, usize)> =
            (0..STRIDE).flat_map(|start| waiting.iter().skip(start).step_by(STRIDE)).copied().collect();
        let mut shifts = Vec::new();
        let mut tried = Vec::new();
        in_order(
            spread.len(),
            || self.helper(),
            |helper, at| {
                let (col, row) = spread[at];
                let tint = board.background(col, row);
                let best = tint.and_then(|tint| helper.compare(layout.cell(col, row), group, tint));
                ((col, row, group.shape), best)
            },
            |(place, best)| {
                if let Some(Best { score, offset: (dx, dy), .. }) = best
                    && score >= CERTAIN
                {
                    shifts.push(CellShift { col: place.0, row: place.1, dx, dy });
                }
                tried.push((place, best));
                shifts.len() == SETTLE_ON
            },
        );
        if shifts.len() < SETTLE_LEAST {
            // วัดไม่ได้ = ตารางและ `exact` เหมือนรอบหลัก จึงไม่ต้องเทียบช่องเหล่านี้ซ้ำ
            self.ready.extend(tried);
            return None;
        }
        Some(grid.settled(&shifts))
    }

    /// ตัวเทียบของอีก thread หนึ่ง.
    fn helper(&self) -> Matcher<'a> {
        let Matcher { image, library, kind, exact, .. } = *self;
        Matcher { image, library, kind, exact, stats: HashMap::new(), ready: HashMap::new() }
    }

    /// เทียบช่องเหล่านี้ล่วงหน้าหลาย thread กับกระดานตอนนี้ แล้วรอบหลักตัดสินตามลำดับเดิมจาก `ready`.
    /// thread เดียวไม่ต้องทำ: รอบหลักเทียบเองและข้ามช่องที่ถูกจับจองได้.
    fn prepare(&mut self, layout: &Layout, board: &Board, cells: &[(usize, usize)]) {
        if threads() == 1 {
            return;
        }
        let library = self.library;
        let mut computed = Vec::new();
        in_order(
            cells.len(),
            || self.helper(),
            |helper, at| {
                let (col, row) = cells[at];
                let mut new = Vec::new();
                largest_fit(library, layout, board, col, row, |group, tint| {
                    let place = (col, row, group.shape);
                    if let Some(known) = self.ready.get(&place) {
                        return known.clone();
                    }
                    let best = helper.compare(layout.cell(col, row), group, tint);
                    new.push((place, best.clone()));
                    best
                });
                new
            },
            |new| {
                computed.extend(new);
                false
            },
        );
        self.ready.extend(computed);
    }

    /// ชิ้นที่เข้ากันที่สุดโดยมีช่องนี้เป็นมุมซ้ายบน.
    fn best_at(&mut self, layout: &Layout, board: &Board, col: usize, row: usize) -> Option<Found<'a>> {
        largest_fit(self.library, layout, board, col, row, |group, tint| {
            match self.ready.remove(&(col, row, group.shape)) {
                Some(known) => known,
                None => self.compare(layout.cell(col, row), group, tint),
            }
        })
    }

    /// ไอคอนขนาดนี้ที่น่าจะใช่ ณ ตำแหน่งนี้.
    fn compare(&mut self, at: (i32, i32), group: &IconGroup, tint: [u8; 3]) -> Option<Best> {
        // ของช่องเดียวเท่านั้นที่ซ้อนได้ (มีตัวเลข)
        if group.shape == Shape::SINGLE {
            let choices = self.number_choices(at.0, at.1);
            self.match_at(at, group, self.kind.look, tint, &choices)
        } else {
            self.match_at(at, group, COARSE, tint, &[Marks::NONE])
        }
    }

    fn take(&self, layout: &Layout, board: &mut Board, col: usize, row: usize, found: Found) -> IconHit {
        let Found { group, best } = found;
        board.take(col, row, group.shape);
        let (x, y) = layout.cell(col, row);
        IconHit {
            x,
            y,
            shape: group.shape,
            icons: best.icons.iter().flat_map(|&i| group.icons[i].keys.iter().cloned()).collect(),
            score: best.score,
        }
    }

    /// ไอคอนที่น่าจะใช่ ณ ตำแหน่งนี้. ลองเลื่อนรอบ ๆ เพราะขอบตารางหลังย่อภาพไม่ลงพิกเซลพอดี.
    fn match_at(
        &mut self,
        at: (i32, i32),
        group: &IconGroup,
        look: usize,
        tint: [u8; 3],
        choices: &[Marks],
    ) -> Option<Best> {
        let candidates = self.screen(at, group, look, choices)?;
        let drawn = self.judge(at, group, tint, choices, &candidates);
        let (marks, contenders) = fairest(drawn)?;
        self.decide(at, group, choices, marks, contenders)
    }

    /// ชั้นคัด: รูปที่พอมีแวว กับระยะเลื่อนที่เข้ากันที่สุด. `None` = ช่องเลยขอบภาพ.
    fn screen(
        &mut self,
        at: (i32, i32),
        group: &IconGroup,
        look: usize,
        choices: &[Marks],
    ) -> Option<Vec<(usize, Offset)>> {
        const AROUND: [Offset; 5] = [(0, 0), (-2, 0), (2, 0), (0, -2), (0, 2)];
        let tries = if self.exact { self.kind.tries.min(EXACT_TRIES) } else { self.kind.tries };
        let sheet = group.sheet(look);
        let near =
            self.patches(at, group.shape, sheet.cell, &AROUND[..if self.exact { 1 } else { AROUND.len() }]);
        let (centre_offset, centre) = near.first()?;

        let mut best: Vec<(usize, f64, Offset)> = Vec::new();
        for &marks in choices {
            let stats =
                self.stats.entry((group.shape, sheet.cell, marks)).or_insert_with(|| sheet.stats(marks));
            let scores = sheet.scores(centre, marks, stats);
            let mut rough: Vec<(usize, f64)> = sheet
                .members
                .iter()
                .copied()
                .zip(scores)
                .filter(|(_, score)| *score >= SCREEN_START)
                .collect();
            rough.sort_by(|a, b| b.1.total_cmp(&a.1));
            for (icon, score) in rough.into_iter().take(tries * 3) {
                // ลองเลื่อนเฉพาะตัวที่พอมีแววตอนวางตรงกลาง
                let shifted = (near.len() > 1)
                    .then(|| group.icons[icon].scaled(sheet.cell))
                    .and_then(|picture| Stencil::new(picture, sheet.cell, marks, super::stencil::NAVY))
                    .and_then(|stencil| best_offset(&stencil, &near));
                let (score, offset) = shifted.unwrap_or((score, *centre_offset));
                match best.iter_mut().find(|(known, ..)| *known == icon) {
                    Some(known) if score > known.1 => *known = (icon, score, offset),
                    Some(_) => {}
                    None => best.push((icon, score, offset)),
                }
            }
        }
        best.retain(|(_, score, _)| *score >= SCREEN_MIN);
        best.sort_by(|a, b| b.1.total_cmp(&a.1));
        best.truncate(tries);
        let mut candidates: Vec<(usize, Offset)> =
            best.into_iter().map(|(icon, _, offset)| (icon, offset)).collect();

        // ของผอม ๆ วัดในชั้นคัดไม่ได้ (เช่นขวดเลือด, lesser essence ที่มีเลขสองหลัก) จึงลองทุกตัว
        let widest = choices.last().and_then(|&marks| self.stats.get(&(group.shape, sheet.cell, marks)));
        for icon in widest.into_iter().flat_map(|stats| sheet.thin(stats)) {
            candidates.extend(near.iter().map(|(offset, _)| (icon, *offset)));
        }
        Some(candidates)
    }

    /// ชั้นละเอียด: คะแนนจริงของทุกตัวเลือก แยกตามส่วนที่เว้นไว้ให้ตัวเลข.
    fn judge(
        &self,
        at: (i32, i32),
        group: &IconGroup,
        tint: [u8; 3],
        choices: &[Marks],
        candidates: &[(usize, Offset)],
    ) -> Vec<(Marks, Vec<Contender>)> {
        let mut drawn: Vec<(Marks, Vec<Contender>)> =
            choices.iter().map(|&marks| (marks, Vec::new())).collect();
        let mut nearby: HashMap<Offset, Vec<(Offset, Vec<u8>)>> = HashMap::new();
        for &(icon, (cx, cy)) in candidates {
            let patches = nearby.entry((cx, cy)).or_insert_with(|| {
                let around: Vec<Offset> =
                    (-1..=1).flat_map(|a| (-1..=1).map(move |b| (cx + a, cy + b))).collect();
                self.patches(at, group.shape, FINE, &around)
            });
            for (marks, contenders) in &mut drawn {
                // รูปผอมถูกส่งมาหลายระยะเลื่อน: แม่แบบเดิมใช้ต่อได้
                if let Some(known) = contenders.iter_mut().find(|known| known.icon == icon) {
                    if let Some((score, offset)) = best_offset(&known.stencil, patches)
                        && score > known.score
                    {
                        (known.score, known.offset) = (score, offset);
                    }
                    continue;
                }
                let picture = group.icons[icon].scaled(FINE);
                let Some(stencil) = Stencil::new(picture, FINE, *marks, tint) else { continue };
                let Some((score, offset)) = best_offset(&stencil, patches) else { continue };
                contenders.push(Contender { icon, score, stencil, offset });
            }
        }
        drawn
    }

    /// ตัวที่ชนะ ถ้ามั่นใจพอ + ตัวรองที่แยกไม่ออก.
    fn decide(
        &self,
        at: (i32, i32),
        group: &IconGroup,
        choices: &[Marks],
        marks: Marks,
        mut contenders: Vec<Contender>,
    ) -> Option<Best> {
        debug_assert!(choices.contains(&marks));
        contenders.sort_by(|a, b| b.score.total_cmp(&a.score));
        let (winner, others) = contenders.split_first()?;
        let kind = self.kind;
        // ตัวเลขบังไปมาก รูปที่ไม่ใช่ก็ได้คะแนนสูงได้ ต้องถึง sure เท่านั้น
        let crowded = matches!(kind.numbers, NumberPlace::OverPicture)
            && choices[0].area() as f64 > (CELL * CELL) as f64 * CROWDED;
        let lead = winner.score - others.first().map_or(0.0, |second| second.score);
        let clear_lead = winner.score >= kind.clear && lead >= kind.gap && !crowded;
        if winner.score < kind.sure && !clear_lead {
            return None;
        }
        // รูปเล็กมาก (เช่น splinter) บังเอิญเข้ากับอะไรก็ได้
        let scant = (winner.stencil.count() as f64) < (FINE * FINE * 3) as f64 * SCANT;
        if winner.score < SCANT_SCORE && scant {
            return None;
        }
        let seen = self.patches(at, group.shape, FINE, &[winner.offset]).pop()?.1;
        if kind.faded.is_some_and(|faded| winner.stencil.strength(&seen) < faded) {
            return None;
        }
        let rivals = others
            .iter()
            .take_while(|other| other.score >= winner.score - TIE_MARGIN)
            .filter(|other| !winner.stencil.clearly_beats(&other.stencil, &seen));
        let icons = std::iter::once(winner).chain(rivals).map(|contender| contender.icon).collect();
        Some(Best { score: winner.score, icons, offset: winner.offset })
    }

    /// ภาพย่อที่แต่ละระยะเลื่อน เฉพาะระยะที่ไม่เลยขอบภาพ.
    fn patches(
        &self,
        (x, y): (i32, i32),
        shape: Shape,
        cell: usize,
        offsets: &[Offset],
    ) -> Vec<(Offset, Vec<u8>)> {
        let size = (shape.cols * CELL, shape.rows * CELL);
        offsets
            .iter()
            .filter_map(|&(dx, dy)| Some(((dx, dy), patch(self.image, x + dx, y + dy, size, cell)?)))
            .collect()
    }

    /// ส่วนที่ตัวเลขอาจทับของช่องนี้ (ลองทุกแบบ).
    fn number_choices(&self, x: i32, y: i32) -> Vec<Marks> {
        match self.kind.numbers {
            NumberPlace::Corner(marks) => {
                // ไม่ลองแบบที่กว้างกว่าตัวเลขที่เห็น เพราะบังส่วนที่ใช้แยกรูปคล้ายกัน (เช่นฝาขวดของ bloodvial)
                let is_digit =
                    |px: &usize| (1..12).filter(|&py| self.whiteness(x, y, *px, py) >= 170).count() >= 3;
                let right = (0..CELL).rev().find(is_digit).unwrap_or(0);
                let fits = |marks: &&Marks| marks.0[0].is_some_and(|cover| usize::from(cover.right) <= right);
                let count = marks.iter().filter(fits).count() + 1;
                marks[..count.min(marks.len())].to_vec()
            }
            NumberPlace::OverPicture => match self.digits(x, y) {
                // แสงขาวในรูปอาจปนกับตัวเลข หรือเลขอาจจางไปจนไม่เห็น จึงลองแบบเลขหลักเดียวด้วยเสมอ
                digits if digits == ONE_DIGIT => vec![ONE_DIGIT],
                digits => vec![digits, ONE_DIGIT],
            },
        }
    }

    /// ส่วนของช่องที่มีตัวเลขทับ (ขาวล้วน ตัดขอบดำ).
    fn digits(&self, x: i32, y: i32) -> Marks {
        const ROWS: std::ops::Range<usize> = 3..26;
        let is_white = |px: usize, py: usize| self.whiteness(x, y, px, py) >= 205;
        let count: [usize; CELL] = std::array::from_fn(|px| ROWS.filter(|&py| is_white(px, py)).count());
        // คอลัมน์ขาวสูง ๆ = เส้นของตัวเลข; คอลัมน์ขาวเตี้ย ๆ นับเฉพาะที่ติดกัน (ที่เหลือคือแสงในรูปไอเทม)
        let is_stroke = |k: &usize| {
            count[*k] >= 2 && count[k.saturating_sub(3)..(k + 4).min(CELL)].iter().any(|&tall| tall >= 5)
        };
        let columns: Vec<usize> = (0..CELL).filter(is_stroke).collect();
        let mut rows = ROWS.filter(|&py| columns.iter().any(|&px| is_white(px, py)));
        let (Some(&left), Some(&right), Some(top)) = (columns.first(), columns.last(), rows.next()) else {
            return Marks::NONE;
        };
        let bottom = rows.next_back().unwrap_or(top);
        // เผื่อขอบดำรอบตัวเลข แล้วปัดเป็นเลขคู่ให้ลงพิกเซลของชั้นละเอียด
        let even = |edge: usize| (edge.min(CELL) & !1) as u8;
        let cover = Cover::new(
            even(left.saturating_sub(4)),
            even(top.saturating_sub(2)),
            even(right + 6),
            even(bottom + 5),
        );
        Marks([Some(cover), None])
    }

    /// ช่องสีที่มืดที่สุดของพิกเซลในช่อง; สูง = ขาว. นอกภาพ = 0.
    fn whiteness(&self, x: i32, y: i32, px: usize, py: usize) -> u8 {
        let at = |origin: i32, offset: usize, limit: usize| {
            usize::try_from(origin).ok().map(|origin| origin + offset).filter(|&at| at < limit)
        };
        match (at(x, px, self.image.width()), at(y, py, self.image.height())) {
            (Some(x), Some(y)) => {
                let [blue, green, red] = self.image.bgr(x, y);
                blue.min(green).min(red)
            }
            _ => 0,
        }
    }
}

/// ชิ้นที่เข้ากันที่สุดโดยมีช่องนี้เป็นมุมซ้ายบน: ไล่ทุกขนาดที่วางได้ โดย `compare` ให้ผลของแต่ละขนาด.
fn largest_fit<'a>(
    library: &'a IconLibrary,
    layout: &Layout,
    board: &Board,
    col: usize,
    row: usize,
    mut compare: impl FnMut(&'a IconGroup, [u8; 3]) -> Option<Best>,
) -> Option<Found<'a>> {
    let mut best: Option<Found> = None;
    for group in library.groups() {
        // ช่องที่ไม่ติดกันไม่มีทางมีของชิ้นใหญ่
        if group.shape != Shape::SINGLE && matches!(layout, Layout::Slots(_)) {
            continue;
        }
        let Some(tint) = board.room_for(col, row, group.shape) else { continue };
        if let Some(found) = compare(group, tint)
            && best.as_ref().is_none_or(|best| found.score > best.best.score)
        {
            let certain = found.score >= CERTAIN;
            best = Some(Found { group, best: found });
            if certain {
                break;
            }
        }
    }
    best
}

/// (คะแนน, ระยะเลื่อน) ที่เข้ากันที่สุด; เท่ากัน = ระยะแรก.
fn best_offset(stencil: &Stencil, patches: &[(Offset, Vec<u8>)]) -> Option<(f64, Offset)> {
    let mut best: Option<(f64, Offset)> = None;
    for (offset, patch) in patches {
        let score = stencil.score(patch);
        if best.is_none_or(|(top, _)| score > top) {
            best = Some((score, *offset));
        }
    }
    best
}

/// ทุกตัวต้องเทียบโดยเว้นส่วนเดียวกัน ไม่งั้นตัวที่ถูกบังมากกว่าได้เปรียบ:
/// ใช้แบบที่บังน้อยสุดซึ่งยังเข้ากันดีพอ ๆ กับแบบที่ดีที่สุด.
fn fairest(drawn: Vec<(Marks, Vec<Contender>)>) -> Option<(Marks, Vec<Contender>)> {
    let peak =
        |contenders: &[Contender]| contenders.iter().map(|c| c.score).fold(f64::NEG_INFINITY, f64::max);
    let peak_or_zero = |contenders: &[Contender]| if contenders.is_empty() { 0.0 } else { peak(contenders) };
    let top = drawn.iter().map(|(_, contenders)| peak_or_zero(contenders)).fold(f64::NEG_INFINITY, f64::max);
    drawn
        .into_iter()
        .filter(|(_, contenders)| peak_or_zero(contenders) >= top - SAME_FIT)
        .min_by_key(|(marks, _)| marks.area())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covered_should_list_every_cell_of_a_large_item() {
        let cells: Vec<_> = Board::covered(1, 2, Shape { cols: 2, rows: 2 }).collect();
        assert_eq!(cells, [(1, 2), (1, 3), (2, 2), (2, 3)]);
    }

    #[test]
    fn fairest_should_return_none_when_nothing_was_drawn() {
        assert!(fairest(Vec::new()).is_none());
    }
}
