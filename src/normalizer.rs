//! ปรับชื่อให้เป็นมาตรฐาน ใช้ตัวเดียวกันทั้งชื่อจาก API และจาก OCR จึงได้ key หน้าตาเหมือนกัน:
//! ตัวพิมพ์เล็ก, ทุกตัวที่ไม่ใช่ตัวอักษร/ตัวเลข/`_` เป็นช่องว่าง, ยุบช่องว่างซ้ำ แล้วตัดหัวท้าย.

pub fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut gap = false;
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() || c == '_' {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    out
}
