---
name: verify-league-prices
description: "พิสูจน์ว่าราคาที่โชว์เป็นของลีกที่ผู้ใช้ตั้งไว้ ไม่ว่า thread จะทำงานสลับกันแบบไหน (TLA+/TLC). Use before and after changing league switching, price fetching, or what the overlay shows: poe_price/repository.py, leagues.successor, and _sync_leagues, _apply_settings, _switch_league, _handle, _toggle, _action, _view in poe_price/app.py. Also use when a user reports prices from the wrong league or old prices coming back."
---

# ราคาบนจอต้องเป็นของลีกที่ตั้งไว้

**กฎ:** ราคาทุกตัวที่โชว์เป็นของลีกที่หน้า Settings แสดง และผลดึงเก่าไม่ทับผลใหม่
**ถ้าพัง:** ผู้เล่นขายของตามราคาของลีกอื่น โดยไม่มีอะไรบนจอบอก

ลีกถูกแก้ได้จากสองทาง คือผู้ใช้ใน Settings กับโปรแกรมเองตอนลีกจบ ส่วนราคามาจากหลาย thread
test ลองได้ทีละลำดับ แต่โมเดลใน `LeaguePrices.tla` ลองทุกลำดับในขอบเขตข้างล่าง

## รัน

```bash
cd "$(realpath skill://verify-league-prices)"
py check.py        # ราว 30 วินาที, ต้องมี Java 11+; ครั้งแรกโหลด TLC 1.7.4 (2 MB, ตรึง SHA256)
```

ถ้า `realpath` ไม่รู้จัก `skill://` ให้ใช้โฟลเดอร์ `.omp/skills/verify-league-prices` ใน repo

`check.py` ออก 0 = โค้ดยังตรงกับตอนยืนยันโมเดล และทุกบรรทัดเป็นไปตามคาด
บรรทัด "จงใจพัง" ต้องพัง ถ้าผ่านแปลว่ากฎข้อนั้นจับอะไรไม่ได้แล้ว

## การแก้ของฉันเกี่ยวไหม

เกี่ยว ถ้าแตะฟังก์ชันในตาราง หรือเพิ่มโค้ดที่เขียน `repo.league`, `config.league`, `_view`, `_action`
หรือ state ใน `PriceRepository` ไม่ต้องจำเอง: `check.py` ขึ้น `DRIFT` พร้อมชื่อฟังก์ชันให้
(แก้แค่ comment หรือ docstring ไม่นับ)

## เมื่อขึ้น DRIFT

TLC ตรวจโมเดล ไม่ได้อ่าน Python บรรทัด `ok` ของ TLC จึงยังพูดถึงโค้ดเก่าจนกว่าจะทำครบนี้:

1. `git diff <sync commit> -- poe_price` แล้วเทียบกับ action ในตาราง ถามสามข้อ
   - ลำดับการอ่าน/เขียนเปลี่ยนไหม
   - สิ่งที่เคยอยู่ใน lock ช่วงเดียว หรืองาน Tk ชิ้นเดียว ถูกแยกออกไหม
   - เงื่อนไขที่เช็คก่อนเขียน หายหรือเพิ่มไหม
2. แก้ `LeaguePrices.tla` ให้ทำแบบโค้ดใหม่ แม้คิดว่าโค้ดใหม่ผิด อย่าแก้กฎเพื่อให้ผ่าน
3. รัน `py check.py`
   - บรรทัดที่ควรผ่านกลับพัง: อ่านลำดับขั้นที่พิมพ์ออกมา แล้วเปิดโค้ดตามทีละขั้น
     - ทุกขั้นเกิดได้ในโค้ดจริง = บั๊กจริง แก้โค้ด (หรือรายงาน)
     - มีขั้นที่โค้ดทำไม่ได้ เช่น lock หรือ `_poll` กันไว้ = โมเดลผิด แก้โมเดลให้ตรงโค้ด
   - ไม่พัง = ไปต่อ
4. ถ้าเพิ่มเงื่อนไขป้องกันใหม่ ให้เพิ่ม `Mutant` ที่ถอดเงื่อนไขนั้นออก และแถวใน `RUNS` ที่คาดว่าพัง
5. commit โค้ด แล้วค่อยรัน `py check.py --sync` และ commit `SKILL.md`
   ทำขั้นนี้เฉพาะเมื่ออ่านเทียบแล้วว่าโมเดลอธิบายโค้ดที่ commit นั้นจริง ห้ามใช้เพื่อปิดเสียง DRIFT

## ปัญหาที่เคยเจอ

**F1 (แก้แล้ว):** เดิม `_sync_leagues` บน thread ดึงราคาเขียน `repo.league` เอง ถ้าผู้ใช้บันทึกลีกอื่น
หลังมันอ่านแต่ก่อนมันเขียน ลีกที่ผู้ใช้เลือกถูกทับ หน้า Settings แสดงลีกหนึ่งแต่ราคาเป็นของอีกลีก
ตอนนี้ thread แค่ส่ง `league_switched` แล้วจบ ส่วน `_switch_league` บน Tk thread เป็นที่เดียวที่ย้ายลีกอัตโนมัติ
และย้ายเฉพาะเมื่อ `repo.league` ยังเป็นลีกเดิม แถว `worker_switches` คือการย้อนกลับไปแบบเก่า
ลำดับเดียวกันบนโค้ดจริงอยู่ใน `tests/test_app.py`: `test_league_the_user_picks_while_the_old_one_ends_is_kept`

## ขอบเขต

ตรวจทุกลำดับภายใน: 3 ลีก (จบแล้ว, ลีกถัดไป, ลีกอื่น), 2 หมวดราคา, ผู้ใช้เปลี่ยนลีก 1-2 ครั้ง,
ดึงซ้ำ 0-1 ครั้ง, กด F9 หรือ Ctrl+C 1 ครั้ง, สแกน 2 บรรทัด, แต่ละหมวดดึงสำเร็จหรือพลาดก็ได้
(ตัวเลขต่อแถวอยู่ใน `RUNS`) ผ่าน = ผ่านในขอบเขตนี้ ไม่ใช่ทั้งโปรแกรม

สมมติไว้:
- ลีกใน config กับ repo ตรงกันตอนเปิด (`--league` ตั้งใจให้ต่างกัน จึงอยู่นอกโมเดล มี test แยก)

ไม่ได้ตรวจ: ราคาเทรด GGG และเรตที่ใช้แปลง, F7 (ใช้ `_action` แบบเดียวกับ F9 แต่อ่าน snapshot ครั้งเดียว),
การจับคู่ชื่อ, OCR, ความถูกของราคาจาก poe.ninja, การบันทึก config ลงไฟล์

## โค้ดที่โมเดลอธิบาย

Sync commit: `f0ec4573e1e889b48b598dfc6605ce0021d74c83`

| โค้ด | ในโมเดล | hash |
|---|---|---|
| `poe_price/repository.py::PriceRepository.league` | `SetRepoLeague` | `6abfcc8de8a7` |
| `poe_price/repository.py::PriceRepository.snapshot` | อ่าน `prices` | `991f7bef5c00` |
| `poe_price/repository.py::PriceRepository.fetch` | `FetchBegin`, `FetchEnd` | `de77b4a18f83` |
| `poe_price/repository.py::PriceRepository._merge` | `prices` ใช้แทนทั้ง `_last_good` และ `_snapshot` | `90e282efdb29` |
| `poe_price/repository.py::PriceRepository.match` | `ScanLine` อ่านใหม่ทุกบรรทัด | `40b52f59c15b` |
| `poe_price/repository.py::PriceRepository.start_auto_refresh` | thread แรก | `0fa7b9ca4919` |
| `poe_price/repository.py::PriceRepository._tick` | `ExtraFetch` แบบไม่เช็คลีก | `eea2b164ec15` |
| `poe_price/leagues.py::LeagueIndex.successor` | `Successor` | `6f8b066033ae` |
| `poe_price/scan.py::scan_lines` | `ScanLine` | `83273c9bb3c6` |
| `poe_price/settings.py::open_settings.save` | `SaveLeague`: ส่งเฉพาะค่าที่ต่างจากตอนเปิด | `3e223efb5cba` |
| `poe_price/app.py::App._fetch_prices` | ลำดับ sync แล้ว fetch, `SyncNotify` | `4e2d72eb0ba2` |
| `poe_price/app.py::App._refetch` | `ExtraFetch`, thread หลังบันทึก | `75a8c326df87` |
| `poe_price/app.py::App._sync_leagues` | `SyncRead` | `a0f3a5ac240f` |
| `poe_price/app.py::App._poll` | `HandleMessage` ทีละข้อความตามลำดับ | `982010c47db6` |
| `poe_price/app.py::App._handle` | `HandleMessage` | `6a739c2d1212` |
| `poe_price/app.py::App._switch_league` | `HandleMessage` ข้อความ `switched` | `5a3c549e0492` |
| `poe_price/app.py::App._next_action` | `action + 1` | `e8b7c58a38e6` |
| `poe_price/app.py::App._show` | `view'` | `752b3920078c` |
| `poe_price/app.py::App._hide` | `view' = None`, `action + 1` | `afa5b6fef22c` |
| `poe_price/app.py::App._toggle` | `PressScan` | `896946eee603` |
| `poe_price/app.py::App._open_settings` | `form' = cfgLeague` | `e72f5aca2f18` |
| `poe_price/app.py::App._apply_settings` | `SaveLeague` | `9a9370da106b` |
| `poe_price/app.py::App._refresh_now` | `StartWorker("sync")` | `ac19791b6d02` |
| `poe_price/app.py::App._on_clipboard` | `CopyItem` | `ef6514fcc419` |
| `poe_price/app.py::App._scan_once` | `ScanLine`, `ScanPut` | `765fbfd08c1c` |
