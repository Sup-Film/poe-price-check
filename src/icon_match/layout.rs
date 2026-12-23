//! หาตารางช่องและช่องเดี่ยวในภาพ.

use std::collections::BTreeSet;

use super::CELL;
use crate::image::Image;

/// เส้นตารางต้องสว่างกว่าพิกเซลข้าง ๆ เท่านี้ (รวมสองข้าง).
const LINE_CONTRAST: i32 = 20;
/// สูงสุดคือ stash แบบช่องเล็ก.
const MAX_ROWS: usize = 24;
/// เล็กกว่านี้ถือว่าเป็นลายพื้นหลัง ไม่ใช่ตารางจริง.
const MIN_GRID_CELLS: usize = 12;
/// สุ่มทุกกี่แถวตอนหาเส้น.
const SAMPLE: usize = 2;
/// จำนวนแถวที่สุ่มต่อหนึ่งช่อง และต้องเห็นเส้นกี่แถวจึงนับเป็นขอบ (60%).
const SAMPLES_PER_CELL: usize = CELL / SAMPLE;
const EDGE_SAMPLES: u32 = 10;
/// ลองจุดเริ่มของตารางกี่แบบต่อแกน.
const MAX_PHASES: usize = 6;

const PITCH: f64 = CELL as f64;

/// ตาราง: มุมซ้ายบน + จำนวนช่อง + ระยะห่างช่องที่วัดได้จริง (ใกล้ [`CELL`] แต่ไม่เป๊ะ
/// ถ้าไม่วัด ความคลาดเคลื่อนจะสะสมจนช่องท้าย ๆ เหลื่อมไปหลายพิกเซล).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub x: f64,
    pub y: f64,
    pub cols: usize,
    pub rows: usize,
    pub pitch_x: f64,
    pub pitch_y: f64,
}

impl Grid {
    pub fn new(x: f64, y: f64, cols: usize, rows: usize) -> Self {
        Grid { x, y, cols, rows, pitch_x: PITCH, pitch_y: PITCH }
    }

    pub fn right(&self) -> f64 {
        self.x + self.cols as f64 * self.pitch_x
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.rows as f64 * self.pitch_y
    }

    /// ตารางเดียวกันในภาพที่ย่อด้วยอัตราอื่น.
    pub fn scaled(&self, factor: f64) -> Grid {
        Grid {
            x: self.x * factor,
            y: self.y * factor,
            pitch_x: self.pitch_x * factor,
            pitch_y: self.pitch_y * factor,
            ..*self
        }
    }

    fn overlaps(&self, other: &Grid) -> bool {
        self.x < other.right() && other.x < self.right() && self.y < other.bottom() && other.y < self.bottom()
    }

    /// เลื่อนตารางตามระยะเหลื่อมที่วัดได้จากช่องต่าง ๆ (ลากเส้นตรงผ่านทุกจุด).
    pub(super) fn settled(&self, shifts: &[CellShift]) -> Grid {
        let along_x: Vec<_> =
            shifts.iter().map(|s| (s.col, s.col as f64 * self.pitch_x + f64::from(s.dx))).collect();
        let along_y: Vec<_> =
            shifts.iter().map(|s| (s.row, s.row as f64 * self.pitch_y + f64::from(s.dy))).collect();
        let (x, pitch_x) = fit_line(&along_x, self.pitch_x);
        let (y, pitch_y) = fit_line(&along_y, self.pitch_y);
        Grid { x: self.x + x, y: self.y + y, pitch_x, pitch_y, ..*self }
    }
}

/// รูปในช่องหนึ่งเหลื่อมจากเส้นตารางเท่าไร.
#[derive(Clone, Copy, Debug)]
pub(super) struct CellShift {
    pub col: usize,
    pub row: usize,
    pub dx: i32,
    pub dy: i32,
}

/// ช่องทั้งหมดที่เจอเป็นกลุ่มเดียวกัน.
#[derive(Clone, Debug, PartialEq)]
pub enum Layout {
    Grid(Grid),
    /// ช่องเดี่ยวที่วางกระจาย (แท็บเงิน ฯลฯ): มุมซ้ายบนของแต่ละช่อง ไม่มีทางว่าง.
    Slots(Vec<(i32, i32)>),
}

impl Layout {
    pub fn cols(&self) -> usize {
        match self {
            Layout::Grid(grid) => grid.cols,
            Layout::Slots(corners) => corners.len(),
        }
    }

    pub fn rows(&self) -> usize {
        match self {
            Layout::Grid(grid) => grid.rows,
            Layout::Slots(_) => 1,
        }
    }

    /// มุมซ้ายบนของทั้งกลุ่ม.
    pub fn origin(&self) -> (f64, f64) {
        match self {
            Layout::Grid(grid) => (grid.x, grid.y),
            Layout::Slots(corners) => {
                let least = |of: fn(&(i32, i32)) -> i32| f64::from(corners.iter().map(of).min().unwrap_or(0));
                (least(|c| c.0), least(|c| c.1))
            }
        }
    }

    /// มุมซ้ายบนของช่อง.
    pub fn cell(&self, col: usize, row: usize) -> (i32, i32) {
        match self {
            Layout::Grid(grid) => (
                (grid.x + col as f64 * grid.pitch_x).round_ties_even() as i32,
                (grid.y + row as f64 * grid.pitch_y).round_ties_even() as i32,
            ),
            Layout::Slots(corners) => corners[col],
        }
    }
}

/// (จุดเริ่ม, ระยะช่อง) ของเส้นตรงที่ผ่าน (ลำดับช่อง, ตำแหน่ง). จุดกระจุกกันเกินไป = ใช้ `pitch` เดิม.
fn fit_line(points: &[(usize, f64)], pitch: f64) -> (f64, f64) {
    let offset = |&(k, at): &(usize, f64)| at - k as f64 * pitch;
    let mut offsets: Vec<f64> = points.iter().map(offset).collect();
    offsets.sort_by(f64::total_cmp);
    let middle = offsets[offsets.len() / 2];
    let points: Vec<(f64, f64, f64)> = points
        .iter()
        .filter(|point| (offset(point) - middle).abs() <= 2.0)
        .map(|&(k, at)| (k as f64, at, 1.0))
        .collect();
    let line = WeightedLine::through(&points);
    let first = points.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let last = points.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    let pitch = if last - first >= 4.0 && points.len() >= 4 { line.slope } else { pitch };
    (line.mean_at - line.mean_k * pitch, pitch)
}

/// เส้นตรงที่ใกล้จุด (k, ตำแหน่ง, น้ำหนัก) ที่สุด.
struct WeightedLine {
    mean_k: f64,
    mean_at: f64,
    slope: f64,
}

impl WeightedLine {
    fn through(points: &[(f64, f64, f64)]) -> Self {
        let weight: f64 = points.iter().map(|p| p.2).sum();
        let mean_k = points.iter().map(|(k, _, w)| k * w).sum::<f64>() / weight;
        let mean_at = points.iter().map(|(_, at, w)| at * w).sum::<f64>() / weight;
        let spread: f64 = points.iter().map(|(k, _, w)| w * (k - mean_k).powi(2)).sum();
        let slope = points.iter().map(|(k, at, w)| w * (k - mean_k) * (at - mean_at)).sum::<f64>() / spread;
        WeightedLine { mean_k, mean_at, slope }
    }
}

/// เส้นสว่างบาง ๆ ตามแกนหนึ่ง: ที่ตำแหน่งไหน แถวที่สุ่มแถวไหนเห็นเส้น (คลาดได้ 1 พิกเซล).
struct LineMap {
    words: usize,
    bits: Vec<u64>,
}

impl LineMap {
    /// `length` = จำนวนตำแหน่ง, `samples` = จำนวนแถวที่สุ่ม, `value(ตำแหน่ง, แถว)` = ความสว่าง.
    fn new(length: usize, samples: usize, value: impl Fn(usize, usize) -> u8) -> Self {
        // เผื่อหนึ่งคำท้าย ให้ `count` อ่านคร่อมคำได้เสมอ
        let words = samples / 64 + 2;
        let mut bits = vec![0; words * length];
        for sample in 0..samples {
            for at in 2..length.saturating_sub(2) {
                let [before, centre, after] = [at - 2, at, at + 2].map(|x| i32::from(value(x, sample)));
                if 2 * centre - before - after > LINE_CONTRAST {
                    for near in at - 1..=at + 1 {
                        bits[near * words + sample / 64] |= 1 << (sample % 64);
                    }
                }
            }
        }
        LineMap { words, bits }
    }

    fn len(&self) -> usize {
        self.bits.len() / self.words
    }

    fn line(&self, at: usize) -> &[u64] {
        &self.bits[at * self.words..(at + 1) * self.words]
    }

    /// ตำแหน่งนี้เห็นเป็นเส้นยาวตลอดหนึ่งช่องนับจากพิกเซล `start` ไหม.
    fn is_edge(&self, at: usize, start: usize) -> bool {
        let line = self.line(at);
        let sample = start / SAMPLE;
        let (word, shift) = (sample / 64, sample % 64);
        let Some(&low) = line.get(word) else { return false };
        let high = line.get(word + 1).copied().unwrap_or(0);
        let window = (low >> shift) | high.checked_shl(64 - shift as u32).unwrap_or(0);
        (window & ((1 << SAMPLES_PER_CELL) - 1)).count_ones() >= EDGE_SAMPLES
    }

    /// จุดเริ่มของช่อง (0..CELL) ที่มีเส้นห่างกันหนึ่งช่องพอดีมากที่สุด.
    fn phases(&self) -> Vec<usize> {
        let mut votes = [0_u32; CELL];
        for at in 0..self.len().saturating_sub(CELL) {
            let pairs = self.line(at).iter().zip(self.line(at + CELL));
            votes[at % CELL] += pairs.map(|(a, b)| (a & b).count_ones()).sum::<u32>();
        }
        let mut order: Vec<usize> = (0..CELL).collect();
        order.sort_by_key(|&phase| std::cmp::Reverse(votes[phase]));
        let mut phases: Vec<usize> = Vec::new();
        for phase in order {
            let distance = |other: usize| phase.abs_diff(other).min(CELL - phase.abs_diff(other));
            if phases.len() < MAX_PHASES && phases.iter().all(|&other| distance(other) > 2) {
                phases.push(phase);
            }
        }
        phases
    }
}

/// เส้นตารางทั้งสองแกนของภาพ.
struct GridLines<'a> {
    image: &'a Image,
    vertical: LineMap,
    horizontal: LineMap,
}

/// ด้านที่ตารางขยายออกไปได้. ถ้าสองด้านดีเท่ากัน ตัวที่อยู่ท้ายสุดชนะ.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Side {
    Down,
    Left,
    Right,
    Up,
}

/// ตารางที่ยังไม่ได้วัดระยะละเอียด: มุมซ้ายบนเป็นพิกเซลเต็ม ทุกช่องห่างกัน [`CELL`] พอดี.
#[derive(Clone, Copy, Debug)]
struct RoughGrid {
    x: i32,
    y: i32,
    cols: usize,
    rows: usize,
}

impl RoughGrid {
    fn grid(self) -> Grid {
        Grid::new(f64::from(self.x), f64::from(self.y), self.cols, self.rows)
    }

    /// ช่องที่จะเพิ่มเข้ามาถ้าขยายไปด้านนี้.
    fn beyond(self, side: Side) -> Vec<(i32, i32)> {
        let cell = CELL as i32;
        let along = |count: usize, start: i32| (0..count as i32).map(move |k| start + k * cell);
        match side {
            Side::Up => along(self.cols, self.x).map(|x| (x, self.y - cell)).collect(),
            Side::Down => along(self.cols, self.x).map(|x| (x, self.y + self.rows as i32 * cell)).collect(),
            Side::Left => along(self.rows, self.y).map(|y| (self.x - cell, y)).collect(),
            Side::Right => along(self.rows, self.y).map(|y| (self.x + self.cols as i32 * cell, y)).collect(),
        }
    }

    fn extended(self, side: Side) -> Self {
        let cell = CELL as i32;
        match side {
            Side::Up => RoughGrid { y: self.y - cell, rows: self.rows + 1, ..self },
            Side::Down => RoughGrid { rows: self.rows + 1, ..self },
            Side::Left => RoughGrid { x: self.x - cell, cols: self.cols + 1, ..self },
            Side::Right => RoughGrid { cols: self.cols + 1, ..self },
        }
    }
}

/// หาตารางช่องของทั้งหมดในภาพ (ใหญ่สุดก่อน, ไม่ทับกัน).
pub fn find_grids(image: &Image, max_cols: usize) -> Vec<Grid> {
    let lines = GridLines::new(image);
    let mut found: Vec<(usize, Grid)> = Vec::new();
    let horizontal_phases = lines.horizontal.phases();
    for left in lines.vertical.phases() {
        for &top in &horizontal_phases {
            for cells in connected_groups(lines.empty_cells(left, top)) {
                if let Some(rough) = trimmed(&cells, left, top) {
                    found.push((cells.len(), lines.grown(rough, max_cols).grid()));
                }
            }
        }
    }
    found.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
    let mut grids: Vec<Grid> = Vec::new();
    for (_, grid) in found {
        if !grids.iter().any(|known| known.overlaps(&grid)) {
            grids.push(grid);
        }
    }
    grids.iter().map(|grid| refined(grid, image)).collect()
}

impl<'a> GridLines<'a> {
    fn new(image: &'a Image) -> Self {
        let (width, height) = (image.width(), image.height());
        GridLines {
            image,
            vertical: LineMap::new(width, height.div_ceil(SAMPLE), |x, sample| {
                image.green(x, sample * SAMPLE)
            }),
            horizontal: LineMap::new(height, width.div_ceil(SAMPLE), |y, sample| {
                image.green(sample * SAMPLE, y)
            }),
        }
    }

    /// จำนวนด้านของช่องที่เห็นเส้นตาราง (0-4).
    fn edges(&self, x: usize, y: usize) -> usize {
        [
            self.vertical.is_edge(x, y),
            self.vertical.is_edge(x + CELL, y),
            self.horizontal.is_edge(y, x),
            self.horizontal.is_edge(y + CELL, x),
        ]
        .into_iter()
        .filter(|&seen| seen)
        .count()
    }

    /// ช่องที่เห็นเส้นครบสี่ด้าน และกลางช่องไม่มีเส้น (ไม่งั้นคือลายรก ๆ ที่มีเส้นเต็มไปหมด).
    fn empty_cells(&self, left: usize, top: usize) -> BTreeSet<(usize, usize)> {
        let columns = || (left..self.image.width().saturating_sub(CELL)).step_by(CELL).enumerate();
        let rows = (top..self.image.height().saturating_sub(CELL)).step_by(CELL).enumerate();
        rows.flat_map(|(j, y)| columns().map(move |(i, x)| ((i, x), (j, y))))
            .filter(|&((_, x), (_, y))| {
                self.edges(x, y) == 4
                    && !self.vertical.is_edge(x + CELL / 2, y)
                    && !self.horizontal.is_edge(y + CELL / 2, x)
            })
            .map(|((i, _), (j, _))| (i, j))
            .collect()
    }

    /// ขยายตารางให้ครบ. ช่องที่มีของเส้นจะจางจนหลุดไปตอนแรก จึงต่อออกไปทีละแถว/คอลัมน์
    /// ตราบที่ครึ่งหนึ่งยังดูเป็นช่อง.
    fn grown(&self, mut grid: RoughGrid, max_cols: usize) -> RoughGrid {
        loop {
            let vertical = [Side::Up, Side::Down].into_iter().filter(|_| grid.rows < MAX_ROWS);
            let horizontal = [Side::Left, Side::Right].into_iter().filter(|_| grid.cols < max_cols);
            let best = vertical
                .chain(horizontal)
                .map(|side| (self.likeness(&grid.beyond(side)), side))
                .max_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            match best {
                Some((likeness, side)) if likeness >= 0.5 => grid = grid.extended(side),
                _ => return grid,
            }
        }
    }

    /// สัดส่วนที่ดูเป็นช่องของตาราง; มีช่องเลยขอบภาพ = 0.
    fn likeness(&self, cells: &[(i32, i32)]) -> f64 {
        let inside = |&(x, y): &(i32, i32)| {
            let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
            (x + CELL < self.image.width() && y + CELL < self.image.height()).then_some((x, y))
        };
        let Some(cells) = cells.iter().map(inside).collect::<Option<Vec<_>>>() else { return 0.0 };
        let is_cell =
            |&&(x, y): &&(usize, usize)| self.edges(x, y) >= 2 || background(self.image, x, y).is_some();
        cells.iter().filter(is_cell).count() as f64 / cells.len() as f64
    }
}

/// แยกช่องเป็นกลุ่มที่ติดกัน.
fn connected_groups(mut cells: BTreeSet<(usize, usize)>) -> Vec<BTreeSet<(usize, usize)>> {
    let mut groups = Vec::new();
    while let Some(first) = cells.pop_first() {
        let mut group = BTreeSet::from([first]);
        let mut stack = vec![first];
        while let Some((i, j)) = stack.pop() {
            for near in [(i + 1, j), (i.wrapping_sub(1), j), (i, j + 1), (i, j.wrapping_sub(1))] {
                if cells.remove(&near) {
                    group.insert(near);
                    stack.push(near);
                }
            }
        }
        groups.push(group);
    }
    groups
}

/// กลุ่มช่อง -> ตารางสี่เหลี่ยม: ตัดแถว/คอลัมน์ริมที่เต็มไม่ถึงครึ่งทิ้ง (ฉากหลังที่บังเอิญมีเส้นต่อออกไป).
/// `None` = เหลือเล็กเกินจะเป็นตาราง.
fn trimmed(cells: &BTreeSet<(usize, usize)>, left: usize, top: usize) -> Option<RoughGrid> {
    let (mut i0, mut i1) = (cells.iter().map(|c| c.0).min()?, cells.iter().map(|c| c.0).max()?);
    let (mut j0, mut j1) = (cells.iter().map(|c| c.1).min()?, cells.iter().map(|c| c.1).max()?);
    loop {
        let (cols, rows) = (i1 - i0 + 1, j1 - j0 + 1);
        if cols * rows < MIN_GRID_CELLS || cols < 2 || rows < 2 {
            return None;
        }
        let sparse_column = |i: usize| (j0..=j1).filter(|&j| cells.contains(&(i, j))).count() * 2 < rows;
        let sparse_row = |j: usize| (i0..=i1).filter(|&i| cells.contains(&(i, j))).count() * 2 < cols;
        if sparse_column(i0) {
            i0 += 1;
        } else if sparse_column(i1) {
            i1 -= 1;
        } else if sparse_row(j0) {
            j0 += 1;
        } else if sparse_row(j1) {
            j1 -= 1;
        } else {
            return Some(RoughGrid { x: (left + i0 * CELL) as i32, y: (top + j0 * CELL) as i32, cols, rows });
        }
    }
}

/// วัดตำแหน่งเส้นละเอียดระดับเศษพิกเซล. การเทียบรูปไวต่อการเหลื่อม 2-3 พิกเซลมาก.
fn refined(grid: &Grid, image: &Image) -> Grid {
    let (left, top) = (grid.x as usize, grid.y as usize);
    let right = (left + grid.cols * CELL).min(image.width());
    let bottom = (top + grid.rows * CELL).min(image.height());
    let column = |x: usize| (top..bottom).step_by(SAMPLE).map(|y| image.green(x, y)).collect();
    let row = |y: usize| (left..right).step_by(SAMPLE).map(|x| image.green(x, y)).collect();
    let (x, pitch_x) = refined_axis(left, grid.cols, image.width(), column);
    let (y, pitch_y) = refined_axis(top, grid.rows, image.height(), row);
    Grid { x, y, pitch_x, pitch_y, ..*grid }
}

/// (จุดเริ่ม, ระยะช่อง) ของแกนหนึ่ง. `lane(ตำแหน่ง)` = ความสว่างตลอดแนวเส้นที่ตำแหน่งนั้น.
fn refined_axis(start: usize, count: usize, length: usize, lane: impl Fn(usize) -> Vec<u8>) -> (f64, f64) {
    /// มองรอบเส้นข้างละเท่านี้ และวัดความแรงได้ข้างละ REACH - 2.
    const REACH: usize = 6;
    const SPAN: usize = 2 * (REACH - 2) + 1;
    let unmeasured = (start as f64, PITCH);

    let lines: Vec<(usize, [i32; SPAN])> = (0..=count)
        .map(|k| (k, start + k * CELL))
        .filter(|&(_, at)| at >= REACH && at + REACH < length)
        .map(|(k, at)| {
            let lanes: Vec<Vec<u8>> = (at - REACH..=at + REACH).map(&lane).collect();
            (k, std::array::from_fn(|d| line_power(&lanes[d], &lanes[d + 2], &lanes[d + 4])))
        })
        .collect();
    if lines.len() < 3 {
        return unmeasured;
    }
    // ทุกเส้นต้องเหลื่อมไปทางเดียวกัน จึงหาระยะเหลื่อมร่วมก่อน กันไปจับกรอบหน้าต่างแทนเส้นตาราง
    let shared: [i32; SPAN] = std::array::from_fn(|d| lines.iter().map(|(_, power)| power[d]).sum());
    let common = first_peak(&shared, 0..SPAN);
    let around = |d: usize, reach: usize| d.saturating_sub(reach)..(d + reach + 1).min(SPAN);
    let points: Vec<(f64, f64, f64)> = lines
        .iter()
        .filter_map(|(k, power)| {
            let near = around(first_peak(power, around(common, 2)), 1);
            let total: i32 = power[near.clone()].iter().sum();
            let centre = near.map(|d| d as f64 * f64::from(power[d])).sum::<f64>() / f64::from(total);
            let origin = (start + k * CELL) as f64 - (REACH - 2) as f64;
            (total > 0).then_some((*k as f64, origin + centre, f64::from(total)))
        })
        .collect();
    if points.len() < 3 {
        return unmeasured;
    }
    let line = WeightedLine::through(&points);
    if (line.slope - PITCH).abs() > 0.7 {
        return unmeasured;
    }
    (line.mean_at - line.mean_k * line.slope, line.slope)
}

fn line_power(before: &[u8], centre: &[u8], after: &[u8]) -> i32 {
    let contrast = |((&b, &a), &c): ((&u8, &u8), &u8)| 2 * i32::from(a) - i32::from(b) - i32::from(c);
    before.iter().zip(centre).zip(after).map(|lanes| contrast(lanes).clamp(0, 40)).sum()
}

/// ตำแหน่งแรกที่ค่าสูงสุดในช่วง.
fn first_peak(values: &[i32], range: std::ops::Range<usize>) -> usize {
    let start = range.start;
    range.fold(start, |best, at| if values[at] > values[best] { at } else { best })
}

/// พื้นน้ำเงินด้านในช่องเดี่ยวกว้างเท่านี้.
const SLOT_INNER: usize = CELL - 2;
/// ขอบในทั้งสี่ด้าน (120 พิกเซล) ต้องเห็นพื้นน้ำเงินกี่พิกเซล.
const SLOT_EDGE_PIXELS: usize = 66;
/// เส้นขอบน้ำเงินที่ต่อเนื่องกันยาวเท่านี้จึงน่าจะเป็นขอบช่อง.
const SLOT_RUN: std::ops::RangeInclusive<usize> = 20..=36;

/// พื้นน้ำเงินของช่องที่มีของ.
struct NavyMap {
    width: usize,
    height: usize,
    navy: Vec<bool>,
}

impl NavyMap {
    fn new(image: &Image) -> Self {
        let is_navy = |pixel: &[u8]| (22..=75).contains(&pixel[0]) && pixel[1] <= 30 && pixel[2] <= 30;
        let navy = image.pixels().chunks_exact(crate::image::CHANNELS).map(is_navy).collect();
        NavyMap { width: image.width(), height: image.height(), navy }
    }

    /// เส้นน้ำเงินแนวนอน: (x, y, ความยาว). เส้นยาวเกินถูกหั่นเป็นท่อน.
    fn runs(&self) -> Vec<(usize, usize, usize)> {
        let mut runs = Vec::new();
        let mut start = 0;
        while start < self.navy.len() {
            let length = self.navy[start..].iter().take(*SLOT_RUN.end()).take_while(|&&navy| navy).count();
            if SLOT_RUN.contains(&length) {
                runs.push((start % self.width, start / self.width, length));
            }
            start += length.max(1);
        }
        runs
    }

    /// จำนวนพิกเซลน้ำเงินบนขอบในทั้งสี่ด้านของช่องที่ขอบในเริ่มจาก (x, y); `None` = ชิดขอบภาพเกินไป.
    fn edge_pixels(&self, x: i32, y: i32) -> Option<usize> {
        let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
        if x == 0 || y == 0 || x + CELL >= self.width || y + CELL >= self.height {
            return None;
        }
        let last = SLOT_INNER - 1;
        let sides = (0..SLOT_INNER).flat_map(|k| [(k, 0), (k, last), (0, k), (last, k)]);
        Some(sides.filter(|(dx, dy)| self.navy[(y + dy) * self.width + x + dx]).count())
    }
}

/// หาช่องเดี่ยวที่มีของ (พื้นน้ำเงิน ขอบครบ) นอกตารางที่เจอแล้ว. ช่องว่างไม่มีพื้นน้ำเงิน จึงไม่ถูกนับ
/// ถึงเกมจะวาดรูปจาง ๆ ของสิ่งที่ควรอยู่ช่องนั้นไว้ก็ตาม.
pub fn find_slots(image: &Image, grids: &[Grid]) -> Vec<(i32, i32)> {
    let map = NavyMap::new(image);
    let inner = SLOT_INNER as i32;
    let mut found: BTreeSet<(usize, i32, i32)> = BTreeSet::new();
    for (x, y, length) in map.runs() {
        let (x, y) = (x as i32, y as i32);
        // เส้นอาจเป็นขอบบนหรือล่าง และโดนรูปบังจนขาดซ้ายหรือขวาได้: ลองทุกแบบ เอาแบบที่ขอบครบสุด
        for left in [x, x + length as i32 - inner] {
            for top in [y - 1, y, y - inner, y - inner + 1, y - inner + 2] {
                if let Some(pixels) = map.edge_pixels(left, top).filter(|&n| n >= SLOT_EDGE_PIXELS) {
                    found.insert((pixels, left - 1, top - 1));
                }
            }
        }
    }
    let cell = CELL as i32;
    let mut corners: Vec<(i32, i32)> = Vec::new();
    for &(_, x, y) in found.iter().rev() {
        let taken = corners.iter().any(|&(a, b)| (x - a).abs() < cell && (y - b).abs() < cell);
        if !taken && !grids.iter().any(|grid| touches(grid, x, y)) {
            corners.push((x, y));
        }
    }
    // ช่องจริงเรียงแถวหรือคอลัมน์เดียวกับช่องอื่นเสมอ ส่วนฉากในเกมที่บังเอิญเป็นสีน้ำเงินจะอยู่โดด ๆ
    let lined_up = |&(x, y): &(i32, i32)| {
        corners.iter().any(|&(a, b)| (a, b) != (x, y) && ((a - x).abs() <= 2 || (b - y).abs() <= 2))
    };
    corners.iter().copied().filter(lined_up).collect()
}

fn touches(grid: &Grid, x: i32, y: i32) -> bool {
    let (x, y) = (f64::from(x), f64::from(y));
    grid.x - PITCH < x && x < grid.right() && grid.y - PITCH < y && y < grid.bottom()
}

/// สีพื้นหลังของช่องที่มีของ (น้ำเงิน/เขียว/แดง); `None` = ช่องว่าง.
///
/// วัดจากขอบในของช่องซึ่งไอคอนมักไม่บัง. สีพื้นหลังจริงมีช่องสีเด่นช่องเดียว
/// กรอบทองของชิ้นที่จองไว้ใน Ritual (แดง + เขียว) จึงไม่ถูกนับ.
pub(super) fn background(image: &Image, x: usize, y: usize) -> Option<[u8; 3]> {
    let mut ring = 0;
    let mut tinted: [Vec<u8>; 3] = Default::default();
    for inset in [3, 5] {
        let far = CELL - 1 - inset;
        for k in (inset..CELL - 2).step_by(3) {
            for (px, py) in [(k, inset), (k, far), (inset, k), (far, k)] {
                ring += 1;
                let colour = image.bgr(x + px, y + py);
                if is_tint(colour) {
                    tinted.iter_mut().zip(colour).for_each(|(channel, value)| channel.push(value));
                }
            }
        }
    }
    // ไอคอนใหญ่บังพื้นหลังได้เกือบหมด
    if (tinted[0].len() as f64) < f64::from(ring) * 0.15 {
        return None;
    }
    Some(tinted.map(|mut channel| {
        channel.sort_unstable();
        channel[channel.len() / 2]
    }))
}

fn is_tint(mut colour: [u8; 3]) -> bool {
    colour.sort_unstable();
    let [low, middle, top] = colour;
    top - middle >= 14 && middle - low <= 12 && top < 110
}
