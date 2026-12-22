---
name: verify-poe-price-check
description: "เปิด PoE Price Check จริงบนเดสก์ท็อปซ่อนของ Windows แล้วใช้งานแบบผู้เล่น (F9 สแกน, Ctrl+C, F7 จำรูป, Settings) พร้อมเก็บภาพหลักฐาน. Use to prove UI behavior of the overlay, hotkeys, OCR prices, icon mode, auto-hide, Settings, or relaunch after changing poe_price/, before saying a user-visible change works."
---

# ลองโปรแกรมจริง

ผู้ใช้แตะโปรแกรมนี้ผ่านปุ่มลัด, Ctrl+C ในเกม, ราคาที่วาดทับจอ และหน้าต่าง Settings
`drive.py` เรียก `poe_price.app.main()` ตัวจริงแล้วทำสิ่งเหล่านั้นให้
ใช้คู่กับ `py -m unittest discover -s tests` ซึ่งใช้จอปลอม ไม่ใช่แทนกัน

ต้องเป็น Windows, มี `py`, ลง `requirements.txt` แล้ว และต่อ poe.ninja ได้

## Launch

```bash
cd "$(realpath skill://verify-poe-price-check)"
py drive.py run              # ทุกฟีเจอร์ ราว 45 วินาที (ครั้งแรกโหลดไอคอน ~12 MB เพิ่ม)
py drive.py run scan copy    # เฉพาะที่เลือก: scan, copy, icons, settings
```

ถ้า `realpath` ไม่รู้จัก `skill://` ให้ใช้โฟลเดอร์ `.omp/skills/verify-poe-price-check` ใน repo

หนึ่งคำสั่งเปิด ลอง เก็บหลักฐาน และปิดในรอบเดียว ไม่มีตัวที่เปิดค้างให้ต่อเข้าไป
พร้อมใช้ = บรรทัด `ok เปิดแล้วดึงราคาจาก poe.ninja เสร็จ` เริ่มจาก data dir ว่างทุกครั้ง

ไม่กวนผู้ใช้: หน้าต่างทั้งหมดอยู่บนเดสก์ท็อปซ่อน, config/log อยู่ในโฟลเดอร์ชั่วคราว,
ชื่อ mutex เป็นคนละชื่อ, ไม่แตะ clipboard จริง ใช้ได้แม้ผู้ใช้เล่นเกมอยู่
แต่ตอนนั้นจะไม่จองปุ่มลัดกับ Windows (log บอกทุกครั้งที่กด)

## Doctor

```bash
py drive.py doctor           # อ่านอย่างเดียว; ออก 0 = พร้อม, 2 = ไม่พร้อมพร้อมเหตุผล
```

เช็คเวอร์ชัน, OCR, poe.ninja, ผู้ใช้เปิด PoE Price Check อยู่ไหม, เกมเปิดอยู่ไหม
`run` เรียกให้ก่อนเสมอ ถ้าผู้ใช้เปิดโปรแกรมอยู่จะไม่รัน เพราะปุ่มลัดชนกัน: ขอให้ผู้ใช้ปิด อย่าปิดให้เอง

## Drive

แผนที่ฟีเจอร์อยู่ใน `features/README.md` จะเพิ่มฟีเจอร์ ให้เขียน generator ใน `drive.py`
แล้วใส่ใน `FEATURES` แต่ละ `yield` คือ (รออะไร, เงื่อนไข, รอนานสุดกี่วินาที)

| คำสั่งใน `drive.py` | ทำอะไร |
|---|---|
| `d.look_at("divine.png")` | ให้โปรแกรมเห็นภาพใน `docs/` เป็นหน้าจอ; `screen=(w, h)` ถ้าภาพถูกครอป |
| `d.press("toggle_key")` | กดปุ่มตาม field ใน config (`currency_key`, `icon_key`, `settings_key`) หรือ `"quit"` |
| `d.copy(text)` | ก๊อปข้อความไอเทมแบบที่เกมให้ |
| `d.field("ปุ่มแสดง/ซ่อน").set("F10")` | เลือกค่าในช่องของ Settings ตามป้าย |
| `d.click("บันทึก (Save)")` | กดปุ่มใน Settings ตามข้อความ |
| `d.texts()`, `d.status` | ข้อความที่อยู่บน overlay ตอนนี้ และบรรทัดสถานะ |
| `d.check(...)`, `d.shot(...)`, `d.keep(...)` | ตรวจ, เก็บภาพ, เก็บไฟล์ที่โปรแกรมเขียน |

## Evidence

อยู่ใน `%LOCALAPPDATA%\Temp\poe-price-check-evidence\<วันเวลา>` (พิมพ์ไว้บรรทัดสุดท้าย)

- `run.log`: ทุกปุ่มที่กดและผลที่เห็น
- `NN-<ขั้น>.png`: ภาพที่โปรแกรมอ่าน + overlay จริงที่วาดทับ
- `last_scan.txt`, `last_icons.txt`: ไฟล์ที่โปรแกรมเขียนเอง บอกว่าจับคู่อะไรได้

ข้อพิสูจน์ที่ใช้ได้ = กดปุ่มแบบผู้เล่น, เห็นผลบน overlay และเช็คผลข้างเคียง (เช่น `config.json` บนดิสก์)
เปิดดู PNG ด้วย เพราะข้อความครบแต่วางผิดที่ได้ อย่าใช้การเรียก method ของ `App` ตรง ๆ เป็นหลักฐาน

ของแทนมีแค่ขอบ Windows: ภาพหน้าจอ, "เกมอยู่หน้าสุด", clipboard, ตำแหน่งเมาส์
จึง **ไม่ได้พิสูจน์**: การจับภาพจอจริง (`py run.py --selftest`), ปุ่มจากคีย์บอร์ดจริง,
clipboard จริงของเกม, หลายจอ, ความทึบและคลิกทะลุบนจอจริง และไฟล์ `.exe` บอกผู้ใช้ให้ลองส่วนนี้เอง

## Cleanup

`run` ปิดโปรแกรมด้วย Ctrl+Alt+Q และลบโฟลเดอร์ชั่วคราวเองทุกครั้ง แม้มีข้อที่ไม่ผ่าน
ค้างเกิน 5 นาทีจะปิดตัวเอง (ออก 2) หลักฐานไม่ถูกลบ
ไอคอนที่โหลดแล้วเก็บไว้ใน `%LOCALAPPDATA%\poe-price-check-verify\icons` เพื่อไม่โหลดซ้ำ ลบได้ถ้าจะลองการโหลดครั้งแรก
อย่าสั่งปิดโปรเซสตามชื่อ (`python`, `PoE Price Check`): อาจเป็นของผู้ใช้

## อ่านผล

ออก 0 = ผ่านหมด, 1 = มีข้อที่ไม่ผ่าน (ดูบรรทัด `ไม่ผ่าน` กับภาพ `*-failed.png`), 2 = เครื่องไม่พร้อมหรือค้าง
