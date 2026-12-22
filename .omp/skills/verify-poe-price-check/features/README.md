# แผนที่ฟีเจอร์ PoE Price Check

## Baseline preconditions

- `py drive.py doctor` ออก 0
- ทุกรอบเริ่มจาก data dir ว่าง: ปุ่มเริ่มต้น F9/F6/F7/F8, หน่วย divine, ราคาหายเอง 30 วินาที
- ราคามาจาก poe.ninja สด ตัวเลขเปลี่ยนทุกวัน ห้ามตรวจเลขตายตัว

## Driving conventions

- สั่งจากโฟลเดอร์ skill: `py drive.py run <ชื่อฟีเจอร์>`
- รันหลายฟีเจอร์ในรอบเดียวได้ แต่ค่าที่เปลี่ยน (เช่นหน่วยเงิน) ติดไปถึงฟีเจอร์ถัดไป
- อ้างปุ่มด้วยชื่อ field ใน config และอ้างช่องใน Settings ด้วยข้อความบนป้าย

## Proof and skip reporting

- แนบ `run.log` และ PNG ของฟีเจอร์ที่แก้ แล้วเปิดดู PNG เอง
- ฟีเจอร์ไหนไม่ได้รัน ให้บอกชื่อและเหตุผล อย่านับว่าผ่าน
- ถ้าภาพใน `docs/` ไม่มีสิ่งที่ต้องลอง ให้ถือว่าไม่ผ่านและเขียนไว้ใน Gotchas อย่าลดเงื่อนไข

## Feature entry contract

แต่ละไฟล์มีสี่หัวข้อ: `Sub-features`, `How to get to it (user POV)`, `Driving it with drive.py`, `Gotchas`
เขียนเฉพาะสิ่งที่ผู้เล่นเห็น คำสั่ง และผลที่พิสูจน์ได้

## Features

- [สแกนจอ](./scan.md): F9 โชว์ราคาข้างชื่อไอเทม, F6 สลับหน่วยเงิน
- [ราคาจาก Ctrl+C](./copy.md): ป้ายราคาข้างเมาส์
- [จำรูปในช่อง](./icons.md): F7 โชว์ราคาในกระเป๋า/stash/Ritual
- [หน้า Settings](./settings.md): เปลี่ยนปุ่ม, ราคาหายเอง, เปิดโปรแกรมซ้ำ

ยังไม่มีในแผนที่: Expedition/Rumours บน overlay, ราคาเทรดจาก pathofexile.com (ปิดไว้เป็นค่าเริ่มต้น), ย้ายลีกอัตโนมัติ
