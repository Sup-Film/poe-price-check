//! บันทึกผลครั้งล่าสุดลงไฟล์ (เขียนทับทุกครั้ง) ไว้ดูเวลาราคาบางตัวไม่ขึ้น.

use crate::format::significant;
use crate::icon_scan::IconScan;
use crate::matcher::Match;
use crate::models::Currency;
use crate::scan::ScanRow;

/// OCR อ่านอะไรและจับคู่กับอะไร. บรรทัดที่ไม่ใช่ไอเทมอาจเป็นแชตบนจอ
/// จึงเขียนเฉพาะเมื่อผู้ใช้ตั้ง `show_unmatched` เอง.
pub fn scan_report(rows: &[ScanRow], show_unmatched: bool) -> String {
    let mut lines = Vec::new();
    let mut hidden = 0;
    for row in rows {
        let outcome = match &row.result {
            Match::Found { key, entry, .. } => {
                let exalted = entry.value(Currency::Exalted);
                let value = exalted.map_or("no-market".to_owned(), |value| significant(value, 4) + "ex");
                format!("{key} [{}] {value}", row.result.method_name())
            }
            Match::GemUnknown => "gem unknown (?)".to_owned(),
            _ if show_unmatched => "MISS".to_owned(),
            _ => {
                hidden += 1;
                continue;
            }
        };
        lines.push(format!("{:?}  -> {outcome}", row.line.text));
    }
    if hidden > 0 {
        lines.push(format!(
            "(อีก {hidden} บรรทัดไม่ใช่ไอเทม — ตั้ง \"show_unmatched\": true ใน config.json เพื่อเขียนด้วย)"
        ));
    }
    format!("OCR อ่านได้ {} บรรทัด:\n\n{}\n", rows.len(), lines.join("\n"))
}

/// ช่องไหนจำเป็นอะไร.
pub fn icon_report(scan: &IconScan) -> String {
    let lines: Vec<String> = scan
        .rows
        .iter()
        .map(|row| {
            let names: Vec<&str> = row.candidates.iter().map(|(name, _)| &**name).collect();
            format!("({:.0},{:.0})  {:.3}  {}", row.bounds.x, row.bounds.y, row.score, names.join(" / "))
        })
        .collect();
    format!("เจอ {} ตาราง จำได้ {} ชิ้น:\n\n{}\n", scan.layouts, scan.rows.len(), lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;
    use crate::scan::{OcrLine, Quantity};

    #[test]
    fn scan_report_should_leave_out_chat_unless_asked() {
        let line = OcrLine { text: "secret chat".into(), bounds: Rect::default() };
        let rows = [ScanRow { line, quantity: Quantity::Unstated, result: Match::Miss }];
        assert!(!scan_report(&rows, false).contains("secret"));
        assert!(scan_report(&rows, true).contains("secret"));
    }
}
