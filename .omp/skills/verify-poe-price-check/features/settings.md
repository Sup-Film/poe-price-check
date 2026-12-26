# หน้า Settings

ผู้เล่นเปลี่ยนลีก, ปุ่ม, เวลาที่ราคาหายเอง และค่าอื่นได้จากหน้าต่างเดียว

## Sub-features

- `settings-open`: เปิดด้วยปุ่ม และเปิดหน้าวิธีใช้งานจากข้างใน
- `settings-save`: ค่าใหม่ใช้ทันทีและอยู่ในไฟล์
- `settings-autohide`: ราคาหายตามเวลาที่ตั้ง
- `settings-relaunch`: เปิดโปรแกรมซ้ำแล้วตัวเดิมเปิดหน้านี้ให้

## How to get to it (user POV)

- กด F8
- เปิดโปรแกรมซ้ำ หรือเปิดไฟล์ `Settings - PoE Price Check.exe`

## Driving it with drive.py

`py drive.py run settings relaunch`

- **เปิด.** `d.press("settings")` มีปุ่ม `บันทึก` ในหน้าต่าง
- **บันทึก.** เลือก `10 วินาที` กับ `Chaos` แล้ว `d.click("บันทึก")`
  หน้าต่างปิด และ `config.json` มี `"currency": "chaos"`, `"auto_hide": 10`
- **หายเอง.** `d.press("scan")` แล้วป้ายหายภายใน 12 วินาที
- **เปิดซ้ำ.** `relaunch` ใช้ไฟล์ตัวแจกจริง: ตัวที่สองออก 0 เอง ตัวแรกเปิดหน้า Settings
  และไฟล์ที่ชื่อขึ้นต้นด้วย `Settings` เปิดหน้านี้เอง
- **หลักฐาน.** `NN-settings.png`, `NN-help.png`, `NN-settings-edited.png`

## Gotchas

- `docs/setting.png` ใน README เป็นภาพของหน้านี้ หน้าตาเปลี่ยนแล้วต้องเปลี่ยนภาพด้วย
- ข้อความบนปุ่มคือตัวอ้าง เปลี่ยนข้อความใน `src/win/settings.rs` แล้วต้องแก้ `drive.py` ด้วย
- `--selftest` บนเดสก์ท็อปซ่อนจับภาพไม่ได้ ผล `SELFTEST FAIL` ที่นี่จึงไม่ใช่บั๊ก
- การเปลี่ยนปุ่มลัดไม่อยู่ในรอบนี้ ให้ลองเองในหน้าจริง
