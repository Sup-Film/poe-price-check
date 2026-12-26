---
name: thai-ocr
description: วัดความแม่นของตัวอ่านชื่อไอเทมภาษาไทย (F9) และสร้างตารางชื่อไทยใหม่. Use after changing src/text_reader.rs, src/thai_names.rs, src/win/thai_ocr.rs, src/win/neural.rs or models/thai-ocr, when GGG adds items or a new league starts, or when a user reports a wrong or missing price from F9 or Ctrl+C in the Thai client.
---

# ตัวอ่านชื่อไทย

F9 ในเกมภาษาไทย: ภาพจอ -> `text_reader.rs` (หาบรรทัด, เตรียมภาพ, แปลผล) -> `win/thai_ocr.rs` (รันโมเดล) ->
`thai_names.rs` (ชื่อไทย -> price key)

## ข้อสอบ

```
py .omp/skills/thai-ocr/exam.py --quick          # ระหว่างแก้: ทุกชื่อ ฟอนต์เดียว ราว 7 วินาทีหลัง build
py .omp/skills/thai-ocr/exam.py                  # ก่อน commit: พื้นหลังเรียบ ครบทุกฟอนต์
py .omp/skills/thai-ocr/exam.py <ภาพจอ 1920x1080>  # ยากขึ้น: ตัวหนังสือในภาพชนกับป้าย
```

- ผ่าน = "ผิด" และ "จำนวนผิด" เป็น 0 ทุกฟอนต์. "ไม่ตอบ" กับ "ขึ้น ?x" ยอมได้ เพราะไม่มั่นใจต้องเว้นว่าง
- เป็นภาพจำลอง ฟอนต์ไม่ใช่ตัวเดียวกับในเกม ตัวเลขนี้จึงไม่ใช่ความแม่นในเกมจริง
- ดูภาพจริงทีละภาพ: `cargo run --release --example read_text -- <ภาพ>`
- ภาพจอของผู้ใช้ห้ามเข้า repo

## อัปเดตชื่อ

`py .omp/skills/thai-ocr/names.py` แล้ว `cargo test thai`

ตารางนี้ใช้ทั้ง F9 และ Ctrl+C. สองอย่างนี้สคริปต์ไม่ได้ทำให้ ต้องแก้เอง:

- ฐานของยูนีคที่เกมเขียนเป็นไทย (tablet, relic): `UNIQUE_BASES` ใน `src/thai_names.rs`
- หัวข้อในข้อความ Ctrl+C (`ชนิดไอเทม:`, `ขนาดกอง:`…): `WORDINGS` ใน `src/item_text.rs`

## ข้อควรรู้

- โมเดลมาจาก OpenThai2.2-OCR-Text (Apache-2.0). ที่มาและสิ่งที่แก้อยู่ใน `models/thai-ocr/LICENSE.txt`
- ONNX runtime ของ Windows รับ IR version ไม่เกิน 9 โมเดลใหม่ที่เป็น 10 ต้องแก้เลขนี้ก่อน
- เลขซ้ำอาจอ่านหลุด ("11" เป็น "1") บรรทัดที่มีเลขจึงอ่านซ้ำจากภาพที่ยืดแล้ว ถ้าเลขไม่ตรงกันจะไม่ตอบ
- ข้อสอบใช้ชื่อเต็มเสมอ ไม่มีชื่อที่โดนบังหรือล้นขอบ กรณีพวกนั้นดูที่เทสต์ใน `src/thai_names.rs`
