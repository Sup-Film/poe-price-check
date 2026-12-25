---
name: verify-league-prices
description: "พิสูจน์ว่าราคาที่โชว์เป็นของลีกที่ผู้ใช้ตั้งไว้ ไม่ว่า thread จะทำงานสลับกันแบบไหน (TLA+/TLC). Use before and after changing league switching, price fetching, or what the overlay shows: src/repository.rs, LeagueIndex::successor, and check_leagues, apply_settings, leave_ended_league, handle, toggle_scan, ticket, view in src/app.rs. Also use when a user reports prices from the wrong league or old prices coming back."
---

# ราคาบนจอต้องเป็นของลีกที่ตั้งไว้

**กฎ:** ราคาทุกตัวที่โชว์เป็นของลีกที่หน้า Settings แสดง และผลดึงเก่าไม่ทับผลใหม่
**ถ้าพัง:** ผู้เล่นขายของตามราคาของลีกอื่น โดยไม่มีอะไรบนจอบอก

ลีกถูกแก้ได้จากสองทาง คือผู้ใช้ใน Settings กับโปรแกรมเองตอนลีกจบ ส่วนราคามาจากหลาย thread
test ลองได้ทีละลำดับ แต่โมเดลใน `LeaguePrices.tla` ลองทุกลำดับในขอบเขตข้างล่าง

## รัน

```bash
cd "$(realpath skill://verify-league-prices)"
py check.py        # ราว 4 นาที, ต้องมี Java 11+; ครั้งแรกโหลด TLC 1.7.4 (2 MB, ตรึง SHA256)
```

ถ้าโมเดลกับ `check.py` ไม่เปลี่ยนจากรอบที่ผ่านครบ จะไม่รัน TLC ซ้ำ และบอกวันเวลาของรอบนั้น
(โค้ด Rust ไม่เคยเข้า TLC ผลจึงเหมือนเดิมเสมอ ส่วน `DRIFT` ยังตรวจทุกครั้ง) สั่ง `--force` เพื่อรันใหม่

ถ้า `realpath` ไม่รู้จัก `skill://` ให้ใช้โฟลเดอร์ `.omp/skills/verify-league-prices` ใน repo

`check.py` ออก 0 = โค้ดยังตรงกับตอนยืนยันโมเดล และทุกบรรทัดเป็นไปตามคาด
บรรทัด "จงใจพัง" ต้องพัง ถ้าผ่านแปลว่ากฎข้อนั้นจับอะไรไม่ได้แล้ว

## การแก้ของฉันเกี่ยวไหม

เกี่ยว ถ้าแตะฟังก์ชันในตาราง หรือเพิ่มโค้ดที่เขียน ลีกของ repo, `config.league`, `view`, `ticket`
หรือ state ใน `PriceRepository` ไม่ต้องจำเอง: `check.py` ขึ้น `DRIFT` พร้อมชื่อฟังก์ชันให้
(แก้แค่คอมเมนต์หรือการจัดบรรทัดไม่นับ)

## เมื่อขึ้น DRIFT

TLC ตรวจโมเดล ไม่ได้อ่าน Rust บรรทัด `ok` ของ TLC จึงยังพูดถึงโค้ดเก่าจนกว่าจะทำครบนี้:

1. `git diff <sync commit> -- src` แล้วเทียบกับ action ในตาราง ถามสามข้อ
   - ลำดับการอ่าน/เขียนเปลี่ยนไหม
   - สิ่งที่เคยอยู่ใน lock ช่วงเดียว หรืองานชิ้นเดียวบน thread หลัก ถูกแยกออกไหม
   - เงื่อนไขที่เช็คก่อนเขียน หายหรือเพิ่มไหม
2. แก้ `LeaguePrices.tla` ให้ทำแบบโค้ดใหม่ แม้คิดว่าโค้ดใหม่ผิด อย่าแก้กฎเพื่อให้ผ่าน
3. รัน `py check.py`
   - บรรทัดที่ควรผ่านกลับพัง: อ่านลำดับขั้นที่พิมพ์ออกมา แล้วเปิดโค้ดตามทีละขั้น
     - ทุกขั้นเกิดได้ในโค้ดจริง = บั๊กจริง แก้โค้ด (หรือรายงาน)
     - มีขั้นที่โค้ดทำไม่ได้ เช่น lock หรือคิวกันไว้ = โมเดลผิด แก้โมเดลให้ตรงโค้ด
   - ไม่พัง = ไปต่อ
4. ถ้าเพิ่มเงื่อนไขป้องกันใหม่ ให้เพิ่ม `Mutant` ที่ถอดเงื่อนไขนั้นออก และแถวใน `RUNS` ที่คาดว่าพัง
5. commit โค้ด แล้วค่อยรัน `py check.py --sync` และ commit `SKILL.md`
   ทำขั้นนี้เฉพาะเมื่ออ่านเทียบแล้วว่าโมเดลอธิบายโค้ดที่ commit นั้นจริง ห้ามใช้เพื่อปิดเสียง DRIFT

## ปัญหาที่เคยเจอ

**F1 (แก้แล้ว):** เดิม thread ดึงราคาเขียนลีกของ repo เอง ถ้าผู้ใช้บันทึกลีกอื่น
หลังมันอ่านแต่ก่อนมันเขียน ลีกที่ผู้ใช้เลือกถูกทับ หน้า Settings แสดงลีกหนึ่งแต่ราคาเป็นของอีกลีก
ตอนนี้ thread แค่ส่ง `LeagueEnded` แล้วจบ ส่วน `leave_ended_league` บน thread หลักเป็นที่เดียวที่ย้ายลีกอัตโนมัติ
และย้ายเฉพาะเมื่อ repo ยังอยู่ลีกเดิม แถว `worker_switches` คือการย้อนกลับไปแบบเก่า
ส่วนของ repo บนโค้ดจริงมีเทสต์อยู่ใน `tests/refresh.rs`

## ขอบเขต

ตรวจทุกลำดับภายใน: 3 ลีก (จบแล้ว, ลีกถัดไป, ลีกอื่น), 2 หมวดราคา, ผู้ใช้เปลี่ยนลีก 1-2 ครั้ง,
ดึงซ้ำ 0-1 ครั้ง, thread เบื้องหลังลองใหม่ 0-2 รอบ, กด F9 หรือ Ctrl+C 1 ครั้ง, แต่ละหมวดดึงสำเร็จหรือพลาดก็ได้
(ตัวเลขต่อแถวอยู่ใน `RUNS`) ผ่าน = ผ่านในขอบเขตนี้ ไม่ใช่ทั้งโปรแกรม

ไฟล์ราคาบนดิสก์ถูกมองว่าเป็นของลีกไหนก็ได้ (`Restore`); แถว `restore_any_league` ถอดการเช็คลีกออก

สมมติไว้:
- ลีกใน config กับ repo ตรงกันตอนเปิด (`--league` ตั้งใจให้ต่างกัน จึงอยู่นอกโมเดล)

ไม่ได้ตรวจ: ราคาเทรด GGG และเรตที่ใช้แปลง, F7 (ใช้ `ticket` และอ่าน snapshot ครั้งเดียวแบบเดียวกับ F9),
การจับคู่ชื่อ, OCR, ความถูกของราคาจาก poe.ninja, การบันทึก config ลงไฟล์

## โค้ดที่โมเดลอธิบาย

Sync commit: `f89e5cb1811e15b38217f9b26544dffe6773936c`

| โค้ด | ในโมเดล | hash |
|---|---|---|
| `src/repository.rs::PriceRepository::set_league` | `SetRepoLeague` | `601e9b59a3b8` |
| `src/repository.rs::PriceRepository::snapshot` | อ่าน `prices` | `06124a40d2d2` |
| `src/repository.rs::PriceRepository::league` | อ่าน `repoLeague` | `e151d5f4efa8` |
| `src/repository.rs::PriceRepository::fetch` | `FetchBegin`, `FetchEnd` | `ecfccba8f684` |
| `src/repository.rs::PriceRepository::retry` | `RetryBegin`, `RetryEnd` | `73ba6046c688` |
| `src/repository.rs::State::publish` | `FetchEnd`, `RetryEnd`: `prices` ใช้แทนทั้ง `last_good` และ `snapshot` | `b45b7e7584a7` |
| `src/repository.rs::State::rebuild` | `prices'` ของ `FetchEnd`, `RetryEnd` และ `Restore` | `70fbb1b28706` |
| `src/repository.rs::PriceRepository::publish_and_save` | `FetchEnd`, `RetryEnd`: เผยแพร่ใน lock เดียว | `39aa2981c850` |
| `src/repository.rs::PriceRepository::restore` | `Restore` | `f72e74ef8243` |
| `src/repository.rs::State::merged` | `LeaguesIn` | `6472a5589925` |
| `src/repository.rs::PriceRepository::start_auto_refresh` | `ExtraFetch` แบบไม่เช็คลีก, `RetryStart` | `67d6442ee1e8` |
| `src/app.rs::start_background` | `RetryStart`, `Recheck` | `ce940bf50922` |
| `src/leagues.rs::LeagueIndex::successor` | `Successor` | `beb927392373` |
| `src/config.rs::AppConfig::apply` | ใช้เฉพาะค่าที่ต่างจากตอนเปิด | `ba6eb7922ce1` |
| `src/win/settings.rs::Form::save` | `SaveLeague` | `433e0b505602` |
| `src/win/message_loop.rs::Mailbox::send` | `Append(queue, ...)` | `2a1099cde80d` |
| `src/app.rs::App::new` | `Init` | `295c2f09c218` |
| `src/app.rs::App::run` | `HandleMessage` ทีละข้อความตามลำดับ, `Relaunch` | `d84e9b2f7552` |
| `src/app.rs::App::handle` | `HandleMessage` | `5013a389cb05` |
| `src/app.rs::App::spawn` | งานพลาดกลางทางก็ส่งข้อความเสมอ | `c7f975f77300` |
| `src/app.rs::App::fetch` | ลำดับ sync แล้ว fetch, `SyncNotify` | `b78a93551ef0` |
| `src/app.rs::App::refetch` | `StartWorker("sync")` | `ad881b71bbb0` |
| `src/app.rs::check_leagues` | `SyncRead` | `ff1cc5501e8c` |
| `src/app.rs::App::leave_ended_league` | `HandleMessage` ข้อความ `switched` | `2db08d79d0f1` |
| `src/app.rs::App::next_ticket` | `action + 1` | `95a1e2760759` |
| `src/app.rs::App::show` | `view'` | `718d58e937b9` |
| `src/app.rs::App::hide` | `view' = None`, `action + 1` | `60c5140ab4db` |
| `src/app.rs::App::toggle_scan` | `PressScan`, `ScanRead`, `ScanPut` | `3eb576c25b93` |
| `src/app.rs::App::show_scan` | `HandleMessage` ข้อความ `show` | `d4c0bc879cbb` |
| `src/app.rs::App::open_settings` | `form' = cfgLeague` | `a739a23cdcaa` |
| `src/app.rs::App::apply_settings` | `HandleMessage` ข้อความ `saved` | `0c6a40cee5fc` |
| `src/app.rs::App::price_copied` | `CopyItem` | `9e62dc5094c4` |
