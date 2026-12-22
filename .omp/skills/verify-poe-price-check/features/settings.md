# หน้า Settings

ผู้เล่นเปลี่ยนลีก, ปุ่ม, เวลาที่ราคาหายเอง และค่าอื่นได้จากหน้าต่างเดียว

## Sub-features

- `settings-open`: เปิดด้วยปุ่ม
- `settings-save`: ค่าใหม่ใช้ทันทีและอยู่ในไฟล์
- `settings-rebind`: ปุ่มใหม่ใช้ได้
- `settings-autohide`: ราคาหายตามเวลาที่ตั้ง
- `settings-relaunch`: เปิดโปรแกรมซ้ำแล้วตัวเดิมเปิดหน้านี้ให้

## How to get to it (user POV)

- กด F8
- เปิดโปรแกรมซ้ำ หรือเปิดไฟล์ Settings ในโฟลเดอร์โปรแกรม (ชุด `.exe`)

## Driving it with drive.py

`py drive.py run settings`

- **เปิด.** `d.press("settings_key")` มีปุ่มในหน้าต่างให้กด
- **บันทึก.** ตั้ง `ปุ่มแสดง/ซ่อน` = `F10`, `ราคาหายเอง` = `10 วินาที` แล้ว `d.click("บันทึก (Save)")`
  หน้าต่างปิด และ `config.json` มี `"toggle_key": "F10"`, `"auto_hide": 10`
- **ปุ่มใหม่.** `d.press("toggle_key")` ราคาขึ้น สถานะบอก `หายเองใน 10 วิ`
- **หายเอง.** ป้ายหายภายใน 12 วินาที
- **เปิดซ้ำ.** โปรเซสที่สองออก 0 เอง และหน้า Settings ของตัวแรกเปิดขึ้น
- **หลักฐาน.** `run.log`, `NN-settings-new-key.png`

## Gotchas

- PNG เก็บเฉพาะ overlay ไม่ได้เก็บหน้าตาของหน้าต่าง Settings ถ้าแก้การจัดวาง ต้องเปิด `py run.py --settings` ดูเอง
- ข้อความบนป้ายและปุ่มคือตัวอ้าง เปลี่ยนข้อความใน `poe_price/settings.py` แล้วต้องแก้ `drive.py` ด้วย
- ไฟล์ Settings แยก (`.exe`) ดูจากชื่อไฟล์ ลองได้เฉพาะหลัง build
