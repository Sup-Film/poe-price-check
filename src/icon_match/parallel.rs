//! แบ่งงานคำนวณให้หลาย core โดยผลยังออกมาตามลำดับเดิม.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

/// เกมเล่นอยู่บนเครื่องเดียวกัน จึงใช้ไม่เกินเท่านี้ (มากกว่านี้เร็วขึ้นอีกไม่มาก).
const MOST_THREADS: usize = 6;

/// จำนวน thread ที่ใช้คำนวณ: ครึ่งหนึ่งของเครื่อง เหลือที่ให้เกม (เครื่อง 1-2 core = ทำทีละอย่าง).
pub(crate) fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |cores| (cores.get() / 2).clamp(1, MOST_THREADS))
}

/// ทำ `job` ของข้อ `0..count` แล้วส่งผลให้ `take` ตามลำดับข้อ จนกว่า `take` จะตอบ `true` (พอแล้ว).
/// thread เดียว = ทำทีละข้อเหมือนวนลูปธรรมดา; หลาย thread = ข้อหลังจุดที่พออาจถูกทำเกินแล้วทิ้ง.
/// `state` สร้างของใช้ประจำ thread.
pub(crate) fn in_order<S, R: Send>(
    count: usize,
    state: impl Fn() -> S + Sync,
    job: impl Fn(&mut S, usize) -> R + Sync,
    take: impl FnMut(R) -> bool + Send,
) {
    let next = AtomicUsize::new(0);
    let enough = AtomicBool::new(false);
    // (ผลที่ยังรอข้อก่อนหน้า, ข้อถัดไปที่จะส่ง, ผู้รับ)
    let queue = Mutex::new((BTreeMap::new(), 0, take));
    let work = || {
        let mut state = state();
        while !enough.load(Relaxed) {
            let at = next.fetch_add(1, Relaxed);
            if at >= count {
                break;
            }
            let result = job(&mut state, at);
            let mut queue = queue.lock().unwrap_or_else(PoisonError::into_inner);
            let (waiting, due, take) = &mut *queue;
            waiting.insert(at, result);
            while !enough.load(Relaxed)
                && let Some(result) = waiting.remove(due)
            {
                *due += 1;
                enough.store(take(result), Relaxed);
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..threads().min(count) {
            scope.spawn(work);
        }
        work();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_order_should_hand_over_results_in_order_until_enough() {
        let mut seen = Vec::new();
        in_order(
            1000,
            || (),
            |(), at| at,
            |at| {
                seen.push(at);
                seen.len() == 500
            },
        );
        assert_eq!(seen, (0..500).collect::<Vec<_>>());
    }
}
