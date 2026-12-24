# ข่าวลือ Expedition

ผู้เล่นเปิดหน้าต่างข่าวลือ (Island Rumours) แล้วกด F9 เพื่อดูว่าแต่ละข่าวลือไปแมพไหน คุ้มแค่ไหน

## Sub-features

- `rumours-table`: ตาราง Rumour / Map / Mods / Rating ข้างหน้าต่างข่าวลือ

## How to get to it (user POV)

- เอาเมาส์ชี้ Expedition Logbook ให้ข่าวลือโชว์ แล้วกด F9

## Driving it with drive.py

`py drive.py run rumours` ใช้ `docs/rumours.png` ซึ่งมีข่าวลือ 3 ข้อ

- **โชว์.** `d.press("scan")` ตารางขึ้น
- **หลักฐาน.** `NN-rumours.png`: ครบ 3 แถว (B, A, F) และหัวตาราง Rating อยู่ในกรอบ
- Bleak and Awful ต้องไป Bleached Shoals (ตารางในภาพ `docs/rumours.png` เป็นของรุ่นเก่า แมพยังสลับอยู่)

## Gotchas

- ถ้าไม่มีบรรทัด "Island Rumours" หรือ "ข่าวลือจากเกาะ" บนจอ จะไม่มีตาราง ไม่ใช่บั๊ก
