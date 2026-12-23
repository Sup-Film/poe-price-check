//! ตัวเลขราคาที่คนอ่าน.

/// ปัดให้เหลือ `digits` หลักสำคัญ ตัดศูนย์ท้าย และไม่ออกเป็นเลขยกกำลัง (0.00006667 ไม่ใช่ 6.667e-05).
pub fn significant(value: f64, digits: usize) -> String {
    let scientific = format!("{value:.*e}", digits.saturating_sub(1));
    let parsed = scientific
        .split_once('e')
        .and_then(|(_, exponent)| Some((scientific.parse::<f64>().ok()?, exponent.parse::<i32>().ok()?)));
    let Some((rounded, exponent)) = parsed else { return scientific };
    let decimals = usize::try_from(digits as i32 - 1 - exponent).unwrap_or(0);
    let text = format!("{rounded:.decimals$}");
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_owned() } else { text }
}

/// ราคาบนป้าย: ค่าน้อยคง 4 หลักสำคัญ ค่ามากใส่คอมมา (134,054).
pub fn price(value: f64) -> String {
    // ตั้งแต่ค่านี้ 4 หลักสำคัญปัดขึ้นเป็น 1000
    if value.abs() >= 999.95 { grouped(value) } else { significant(value, 4) }
}

/// ราคาแบบสั้น ให้พอดีช่องเดียวในตาราง.
pub fn compact_price(value: f64) -> String {
    match value {
        v if v >= 10_000.0 => format!("{:.0}k", v / 1000.0),
        v if v >= 100.0 => format!("{v:.0}"),
        v if v >= 1.0 => significant(v, 3),
        v if v >= 0.01 => significant(v, 2),
        _ => "<.01".to_owned(),
    }
}

fn grouped(value: f64) -> String {
    let digits = format!("{:.0}", value.abs());
    let mut out = String::from(if value < 0.0 { "-" } else { "" });
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn price_should_keep_four_significant_digits_without_exponent() {
        let shown = [0.0, 0.000_066_67, 0.0031, 25.3, 25.0, 999.94, 999.96, 134_054.0].map(price);
        assert_eq!(shown, ["0", "0.00006667", "0.0031", "25.3", "25", "999.9", "1,000", "134,054"]);
    }

    #[test]
    fn compact_price_should_fit_one_cell() {
        let shown = [0.004, 0.0123, 0.999, 1.234, 99.96, 123.4, 12_345.0].map(compact_price);
        assert_eq!(shown, ["<.01", "0.012", "1", "1.23", "100", "123", "12k"]);
    }
}
