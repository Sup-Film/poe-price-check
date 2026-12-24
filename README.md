# PoE Price Check

ตัวช่วยเช็คราคา currency / รางวัล / alloy ของ **Path of Exile 2** — อ่านรายการของบนหน้าจอ
ด้วย OCR แล้วโชว์ราคาจาก poe.ninja ทับไว้ข้าง ๆ ของแต่ละชิ้น

- เขียนด้วย **Rust** เป็น .exe ไฟล์เดียว ไม่ต้องลงอะไรเพิ่ม
- **อ่านหน้าจอ**: ใช้ **Windows OCR ที่มากับ Windows**, ตัวอ่านภาษาไทย **OpenThai OCR** ที่ฝังมาในโปรแกรม
  และการเทียบรูปไอคอน ทั้งหมดทำในเครื่อง
- **overlay**: โปร่งแสง คลิกทะลุ มี hotkey + หน้า Settings

> 🔒 ปลอดภัยทั้งต่อเครื่องและต่อบัญชีเกม — อ่าน [SECURITY.md](SECURITY.md)
> (อ่านหน้าจออย่างเดียว ไม่ยุ่งกับหน่วยความจำ/ไฟล์/เครือข่ายของเกม)

[![Support on YouTube](https://img.shields.io/badge/❤_Support-Join_Nokranger_on_YouTube-red?logo=youtube&logoColor=white)](https://www.youtube.com/c/NokrangerChannel/join)

ของฟรี 100% — ถ้าชอบและอยากสนับสนุนการพัฒนา **สมัครสมาชิกช่อง [Nokranger บน YouTube](https://www.youtube.com/c/NokrangerChannel/join)** ได้ (ไม่บังคับ ทุกฟีเจอร์ใช้ได้ฟรีเสมอ) 🙏

---

## ภาพตัวอย่าง (Screenshots)

ราคาโผล่ข้างของแต่ละชิ้น — กด **F6** สลับหน่วยเงินได้สด ๆ:

| divine | exalted | chaos |
|:---:|:---:|:---:|
| ![divine](docs/divine.png) | ![exalted](docs/exalt.png) | ![chaos](docs/chaos.png) |

ใช้ได้กับหลาย panel — Runeshape Combinations, ช่องเก็บของ, Currency Exchange ฯลฯ
(ขอแค่ OCR อ่านชื่อไอเทมออก + ไอเทมอยู่ในหมวดที่ดึง ก็ตีราคาได้):

| Expedition | ช่องเก็บของ | Currency Exchange |
|:---:|:---:|:---:|
| ![expedition](docs/expedition.png) | ![bag](docs/bag.png) | ![exchange](docs/exchange.png) |

หน้าตั้งค่า (กด F8) — เลือกลีก / หน่วยเงิน / ปุ่มลัด / ความทึบ / ปิดโปรแกรม:

![settings](docs/setting.png)

**ใหม่ (v0.1.6) — เช็คข่าวลือ Expedition (Island Rumours):** เอาเมาส์ชี้ **Expedition Logbook**
ให้ข่าวลือโชว์ → กด **F9** → ตารางบอกว่าแต่ละข่าวลือไป **แมพไหน / มอดเด่นอะไร / เทียร์ความคุ้ม**
(สีตามเทียร์ S–F) รองรับครบทั้ง 19 ข่าวลือ:

![expedition rumours](docs/rumours.png)

---

# วิธีใช้งาน — เลือกได้ 2 แบบ

> ⚠️ **ก่อนใช้ทุกแบบ:** ตั้งเกมเป็นโหมด **Windowed** หรือ **Borderless** (ห้าม Exclusive Fullscreen)
> ไม่งั้นจับภาพหน้าจอไม่ได้ (ได้จอดำ) และ overlay จะไม่ขึ้น

### ⚡ วิธีใช้แบบเร็ว (4 ขั้นตอน)
1. ตั้งเกมเป็น **Windowed / Borderless**
2. เปิดโปรแกรม รอมุมซ้ายบนขึ้น **"พร้อม! ได้ราคา…"**
3. ในเกมเปิดกระเป๋า / stash / Ritual แล้วเลื่อนเมาส์ออกจากของ
4. กด **F7** → ราคาขึ้นบนแต่ละช่อง (กดอีกครั้ง = ซ่อน) · **F6** สลับหน่วยเงิน · **F8** ตั้งค่า

ใช้ได้อีก 2 แบบ: กด **F9** ตอนมีชื่อของขึ้นบนจอ (เกมภาษาอังกฤษหรือไทย) หรือชี้ของแล้วกด **Ctrl+C**
(แม่นที่สุด แต่เกมภาษาอังกฤษเท่านั้น)

> 🇹🇭 **เล่นเกมภาษาไทย:** โปรแกรมดูภาษาจากชื่อของที่อ่านเจอให้เอง หรือกด **F8** ตั้ง **"ภาษาในเกม"** เป็น **ไทย**
> ถ้าราคาขึ้นแต่ของชื่ออังกฤษ (ทดสอบบน Windows 11 เท่านั้น Windows 10 อาจอ่านภาษาไทยไม่ได้)

> 💡 ในโปรแกรมมีปุ่ม **"📖 วิธีใช้งาน"** (กด F8 → ปุ่มบนสุด) อธิบายเป็นภาษาไทยให้ในตัว

## แบบที่ 1 — ไฟล์ .exe (ง่ายสุด สำหรับผู้ใช้ทั่วไป)

เหมาะกับคนที่อยากใช้เลย ไม่ต้องลงอะไร

1. โหลด **zip** จากหน้า [Releases](https://github.com/Sup-Film/poe-price-check/releases/latest) → แตก zip → เปิด `PoE Price Check.exe` ข้างใน
   - ไฟล์ใน Releases build บนเครื่องส่วนตัวของผู้พัฒนาด้วย `build.bat` — ถ้าอยากชัวร์ว่าตรงกับซอร์ส ให้ build เอง
2. **ดับเบิลคลิก** เปิดได้เลย — ไม่ต้องลงอะไรเพิ่ม, ไม่มีหน้าต่าง cmd
   - ครั้งแรก Windows SmartScreen อาจเตือน "Unknown publisher" → กด **More info → Run anyway**
   - แอนตี้ไวรัสบางตัวอาจเตือน (false positive ของไฟล์ที่ไม่ได้เซ็น) → อนุญาตได้
3. เข้าเกม เปิดหน้าต่างของ/ค่าเงิน แล้วกด **F9** ราคาจะโผล่ข้างของแต่ละชิ้น

## แบบที่ 2 — รันจาก source (สำหรับสายเทค / อยากตรวจสอบโค้ดเอง)

เหมาะกับคนที่อยากอ่าน/แก้โค้ด หรือไม่อยากเชื่อใจไฟล์ .exe ของคนอื่น

**สิ่งที่ต้องมี:** Windows 10/11, [Rust](https://rustup.rs) และ Visual Studio Build Tools แบบ
"Desktop development with C++" (ตัวติดตั้ง Rust แนะนำให้เอง)

```bash
# 1. โหลดโค้ด (git clone หรือ Download ZIP จาก GitHub)
git clone <repo-url>
cd poe-price-check

# 2. เปิดโปรแกรมเต็ม (overlay)
cargo run --release
```

มี **เครื่องมือ terminal เพิ่ม** ที่ชุดแจกไม่มี:

```bash
# เช็คราคาในเทอร์มินัลล้วน (ไม่ต้องเปิด overlay)
cargo run --release --example price -- "Conquerors of Wraeclast" -s "Divine Orb"
cargo run --release --example price -- "Conquerors of Wraeclast" --top 20    # 20 อันดับแพงสุด

# จับภาพหน้าจอครั้งเดียว -> อ่านราคา แสดงใน terminal
cargo run --release --example price -- "Conquerors of Wraeclast" --screen

# ทดสอบว่าจับภาพกับ OCR ใช้ได้ ผลอยู่ใน %LOCALAPPDATA%\PoePriceHelper\selftest.txt
cargo run --release -- --selftest
```

### build ชุดแจกเอง

**ดับเบิลคลิก [`build.bat`](build.bat)** ได้ `dist\PoE-Price-Check.zip` กับ SHA256
ข้างในมี .exe สองไฟล์ที่เป็นโปรแกรมเดียวกัน ต่างแค่ชื่อ

**โดน antivirus เตือน?** เป็น false positive ของไฟล์ใหม่ที่ไม่ได้เซ็น รายงานได้ที่
microsoft.com/wdsi/filesubmission หรือเซ็นโค้ดฟรีผ่าน SignPath (OSS)

---

# ปุ่มลัด & การตั้งค่า

| ปุ่ม | ทำอะไร |
|------|--------|
| **F9** | แสดง/ซ่อนราคาข้างชื่อของ — เกมภาษาอังกฤษหรือไทย ตามที่ตั้งใน F8 (อ่านครั้งเดียว ค้างไว้ ไม่กะพริบ — เลื่อน/เปลี่ยนของแล้วกด F9 ใหม่) |
| **Ctrl+C** (ปุ่มของเกม) | ชี้ไอเทมแล้วกด Ctrl+C → ราคาของชิ้นนั้นขึ้นข้างเมาส์ (ดู "โหมด Ctrl+C" ข้างล่าง) |
| **F7** | จำรูปไอเทมในช่อง (Ritual / กระเป๋า / stash) → ราคาขึ้นในแต่ละช่อง (ดู "โหมดจำรูป" ข้างล่าง) |
| **F6** | สลับหน่วยเงิน: divine → exalted → chaos |
| **F8** | เปิดหน้า **ตั้งค่า** (ลีก / หน่วยเงิน / ภาษาในเกม / ปุ่มลัด / ความทึบ / ดึงราคาใหม่) |
| **Ctrl+Alt+Q** | ออก |

> ราคาจาก F9/F7 **หายเองใน 30 วินาที** (กดปุ่มเดิมซ้ำ = ซ่อนทันที) — ปรับเป็น 10/20/60 วินาที หรือไม่หายเองได้ใน F8
>
> **กด F8 แล้วเกมถ่ายภาพหน้าจอ / หน้าตั้งค่าไม่ขึ้น?** F8 เป็นปุ่มถ่ายภาพของเกมด้วย — เปิดไฟล์
> **`Settings - PoE Price Check.exe`** ในโฟลเดอร์เดียวกัน (หรือเปิดโปรแกรมซ้ำ) หน้าตั้งค่าจะขึ้นมาเอง แล้วเปลี่ยนปุ่มได้ที่ "ปุ่มเปิดหน้านี้"
>
> F9/F7/F6/F8 เปลี่ยนได้ในหน้า Settings. F9/F7 สแกน **ทั้งจอที่หน้าต่างเกมอยู่** ไม่ต้องเลือกพื้นที่
> (การรองรับหลายจอเพิ่งเพิ่มเข้ามา ยังไม่ได้ทดสอบกับเครื่องหลายจอจริง)

## โหมดจำรูป F7 (หน้าต่างที่ไม่มีชื่อ — ตั้งแต่ v0.1.12)

หน้าต่าง Ritual / กระเป๋า / stash มีแต่ไอคอน ไม่มีชื่อให้ OCR อ่าน → เลื่อนเมาส์ออกจากไอเทม แล้วกด
**F7** โปรแกรมจะเทียบรูปในแต่ละช่องกับไอคอนของ poe.ninja แล้วขึ้นราคา **ต่อ 1 ชิ้น** ในช่องนั้น
(กดอีกครั้ง = ซ่อน). ครั้งแรกโหลดรูปไอคอนก่อน ~12 MB ครั้งเดียว

- ไอคอนหน้าตัวเลข = หน่วยเงินที่ใช้อยู่ → กด **F6** เปลี่ยนเป็น divine / exalted / chaos ได้ทันที
- ลงท้าย `+` = รูปนี้เป็นได้หลายอย่าง (Greater/Perfect, เจมหลาย level, ยูนีคหลายฐาน)
  ราคาอย่างน้อยเท่านี้ → กด Ctrl+C ดูตัวจริง
- ขึ้น `?` = จำได้ว่าเป็นอะไร แต่ poe.ninja ไม่มีราคาให้ เช่น waystone
- ช่องที่ไม่มั่นใจจะเว้นไว้ ไม่เดา · rare/magic ตีราคาไม่ได้
- stash ใช้ได้ทั้งแบบช่องใหญ่ ช่องเล็ก (quad tab) และแท็บพิเศษ (เงิน, essence, rune)
- ของที่เลขจำนวนบังรูปเกือบมิดในช่องเล็ก จะไม่ขึ้นราคา — โปรแกรมเว้นว่างดีกว่าบอกราคาผิด

## โหมด Ctrl+C (แม่นกว่า F9 — ตั้งแต่ v0.1.11)

เอาเมาส์ชี้ไอเทมในเกมแล้วกด **Ctrl+C** (ฟีเจอร์ของเกมเองที่ก๊อปข้อความไอเทม) → ราคาขึ้น
ข้างเมาส์ทันที หายเองใน 15 วินาที (หรือกด F9 ซ่อน). โปรแกรมแค่ **อ่าน** ข้อความที่เกมก๊อปให้
ไม่ได้กดปุ่มแทน — ได้ชื่อ + ฐานเป๊ะ ไม่ต้องพึ่ง OCR.

> ⚠️ โหมดนี้ต้องได้ชื่อไอเทมเป็นภาษาอังกฤษ = **ใช้เกมตัวภาษาอังกฤษ** — ข้อความที่ก๊อปจากเกม
> ภาษาอื่นยังไม่รองรับ
>
> อ่าน clipboard เฉพาะตอน **หน้าต่างเกมอยู่หน้าสุด** — ก๊อปข้อความจากโปรแกรมอื่นจะไม่ถูกอ่าน
> และไม่ขึ้นราคา (เล่นผ่าน GeForce NOW จึงใช้โหมดนี้ไม่ได้)

- **ยูนีค** ได้ราคาตาม **ฐานและสถานะ corrupted ของชิ้นนั้น** เมื่อ poe.ninja มีข้อมูล
  (เช่น Runemastered ราคาต่างจากฐานปกติมาก) ถ้าไม่มีจะใช้ราคาอื่นพร้อมหมายเหตุบอกบนป้าย ·
  บอกถ้ายังไม่ identify
- **currency / เจม** คูณจำนวนกองให้ (เช่น 20x Divine Orb)
- rare / magic ตีราคาตาม mod ไม่ได้ (ไม่มีข้อมูลใน poe.ninja)

**ราคาเทรดจริงจาก GGG (เลือกเปิดเอง):** ติ๊ก F8 → "ถามราคาเทรดจริงจาก pathofexile.com"
→ กด Ctrl+C บนยูนีค จะขึ้นอีกบรรทัดเป็นราคาจากเว็บเทรด = **ค่ากลางของ 10 ชิ้นที่ซื้อได้ทันที
ถูกสุด** + จำนวนที่ขายอยู่. แม่นกว่า poe.ninja สำหรับยูนีคที่คนขายน้อย. **ปิดไว้เป็นค่าเริ่มต้น**
เพราะต่อเน็ตเพิ่มอีกที่ — ไม่ใช้บัญชี/cookie ของคุณ, ถามเฉพาะตอนกด, จำผล 10 นาที (ดู SECURITY.md).
ถ้าถามถี่เกิน GGG จะให้พักสักครู่ — โปรแกรมบอกบนป้ายว่าต้องรอกี่วินาที

**ราคา (cache):** ดึงอัตโนมัติตั้งแต่ **เปิดโปรแกรม** — รอ status มุมซ้ายบนขึ้น
**"พร้อม! ได้ราคา N รายการ"** สักครู่ (ครั้งแรกใช้เวลานิดนึง) จากนั้นรีเฟรชเองทุก 30 นาที
→ **ปกติไม่ต้องกด refresh เอง**
ถ้ารอบไหนดึงบางหมวดไม่ได้ หมวดนั้นจะใช้ราคาเดิมต่อ และ status บอกชื่อหมวดให้

ต้องกด refresh เองเฉพาะตอน: status ขึ้น **"ดึงราคาไม่ได้"** (เน็ตมีปัญหาตอนเปิด) หรืออยาก
ได้ราคาล่าสุดทันทีไม่รอ 30 นาที → กด **F8 → "ดึงราคาใหม่ตอนนี้"** → กด F9 อ่านใหม่

**ลีก: เปลี่ยนให้เองอัตโนมัติ** — ตอนเปิดโปรแกรม (และตอนกด "ดึงราคาใหม่ตอนนี้") ถ้าลีกที่ตั้งไว้
จบไปแล้ว โปรแกรมจะย้ายไปลีกปัจจุบันให้เอง **softcore ไป softcore, HC ไป HC** และบอกบนจอว่าย้ายจากไหนไปไหน
→ **ลีกใหม่มาไม่ต้องโหลดโปรแกรมใหม่**. Standard / Hardcore / ชื่อที่พิมพ์เองจะไม่ถูกเปลี่ยน.
อยากเลือกเองก็ได้ในหน้า Settings (F8) — รายชื่อในดรอปดาวน์ดึงจาก poe.ninja
เปลี่ยนลีกแล้วราคาของลีกเก่าถูกล้างทันที รอดึงราคาลีกใหม่สักครู่

**ไอเทมใหม่:** ชื่อไอเทมดึงจาก poe.ninja ทุกรอบ — ไอเทมใหม่ในหมวดข้างล่างตีราคาได้เอง
ไม่ต้องอัปเดตโปรแกรม. ต้องอัปเดตเฉพาะตอน poe.ninja เพิ่ม "หมวด" ใหม่ทั้งหมวด
(เช่นลีก Conquerors เพิ่มหมวด Forgemarks & Bloodmarks — รองรับแล้วตั้งแต่ v0.1.9)

## หมวดที่เช็คราคาได้

Currency · Fragments · Uncut Gems · Lineage Support Gems · Essences · Soul Cores ·
Idols · Runes · Expedition · **Verisium** (รวม Alloy) · **Omens** · **Abyssal Bones** ·
**Breach Catalysts** · **Liquid Emotions** · **Forgemarks & Bloodmarks** (Sanguar / Iron / Hide / Gold / Bloodvial)

**ยูนีค (ตั้งแต่ v0.1.10):** Weapons · Armours · Accessories · Flasks · Charms · Jewels ·
Relics · Unique Tablets

> ของในหมวดพวกนี้ ถ้า OCR อ่านชื่อออก = เช็คราคาได้
>
> **ราคายูนีคเป็นราคาคร่าว ๆ** — คือราคาเฉลี่ยจาก poe.ninja ไม่ได้ดู roll / socket ของชิ้นที่
> ถืออยู่จริง. อ่านด้วย F9 เห็นแค่ชื่อ: ถ้าชื่อเดียวมีหลายแบบ (เช่นฐานปกติกับ Runemastered)
> จะใช้ราคาของแบบที่ขายกันเยอะสุด (เลือกแบบไม่ corrupted ก่อน) — อยากได้ราคาตามฐาน/corrupted
> ของชิ้นจริงให้ใช้ Ctrl+C. ยูนีคที่ยังไม่ identify (เห็นแค่ชื่อฐาน) ตีราคาไม่ได้
>
> **ยังไม่รองรับ:** Precursor Tablets, Atziri's Temple, เจมตัด (Gems)

---

# สำหรับนักพัฒนา

## โครงสร้าง

```
src/
  main.rs         จุดเริ่ม: กันเปิดซ้อน, log, --selftest
  app.rs          ตัวโปรแกรมหลัก: รับปุ่ม สั่งงานเบื้องหลัง โชว์ผล
  view.rs         ผล -> ข้อความและตำแหน่งบนจอ
  messages.rs     ข้อความในบรรทัดสถานะ
  config.rs       ค่าตั้งค่า (JSON ที่ %LOCALAPPDATA%\PoePriceHelper)

  ninja.rs        หมวดราคาของ poe.ninja + แปลง JSON เป็นราคา
  client.rs       ดึงราคาและรายชื่อลีกจาก poe.ninja
  leagues.rs      รายชื่อลีก + ย้ายลีกอัตโนมัติเมื่อลีกที่ตั้งไว้จบแล้ว
  repository.rs   ราคาในหน่วยความจำ + ดึงใหม่ทุก 30 นาที
  trade.rs        ราคาเทรดจริงจาก GGG (เลือกเปิดเอง, rate limit + cache)

  matcher.rs      จับคู่ชื่อ: gem -> exact -> prefix -> fuzzy (Levenshtein)
  scan.rs         F9: บรรทัดจาก OCR -> จำนวน + ราคา
  text_reader.rs  F9 ภาษาไทย: ภาพ <-> โมเดลอ่านหนังสือ (คำนวณล้วน)
  thai_names.rs   F9 ภาษาไทย: ชื่อไทย -> ชื่ออังกฤษที่มีราคา (ตารางใน thai_names.tsv)
  expedition.rs   ตารางข่าวลือ Expedition Logbook (แมพ / มอด / เทียร์)
  specials.rs     ของพิเศษ: ชื่อไอเทมกว้าง ๆ ที่โชว์ไอคอนแทนราคา
  item_text.rs    Ctrl+C: แยกข้อความไอเทมที่เกมก๊อปให้
  clip_price.rs   Ctrl+C: ตีราคาไอเทม (exact + ราคายูนีคแยกตามฐาน)

  icon_match/     F7: หาตารางช่อง + เทียบไอคอน (คำนวณล้วน)
  icon_scan.rs    F7: ภาพจอ -> ของในแต่ละช่อง -> ราคา
  unpriced.tsv    F7: ของที่ poe.ninja ไม่มีราคา (ขึ้น `?`) กับที่อยู่รูป
  icon_store.rs   F7: โหลดและเก็บรูปไอคอน

  win/            ที่เดียวที่เรียก Windows: จับภาพ, OCR, เน็ต, ปุ่มลัด, overlay, หน้าตั้งค่า
examples/
  price.rs        เช็คราคาในเทอร์มินัล
  read_text.rs    อ่านตัวหนังสือไทยจากไฟล์ภาพ
  on_picture.rs   เปิดโปรแกรมจริงโดยใช้ไฟล์ภาพแทนจอ
  icon_exam/      ข้อสอบความแม่นของ F7
models/thai-ocr/  โมเดลอ่านภาษาไทย (OpenThai OCR, Apache-2.0)
tests/            เทสต์ offline (ไม่ยิงเน็ต ไม่แตะหน้าจอ)
```

โค้ดนอก `src/win/` ไม่มี `unsafe` และไม่เปิดหน้าต่าง ใช้ library แค่สองตัว: `windows` ของ Microsoft
กับ `serde_json`

## รันเทสต์

```bash
cargo fmt --check
cargo clippy --all-targets
cargo test
```

## API & การจับคู่ราคา

`GET https://poe.ninja/poe2/api/economy/exchange/current/overview?league=<ลีก>&type=<หมวด>`

ดึง 15 หมวด (type ภายในบางตัวไม่ตรง slug): `Currency`, `Fragments`, `UncutGems`,
`LineageSupportGems`, `Essences`, `SoulCores`, `Idols`, `Runes`, `Expedition`,
`Verisium`, `Ritual`, `Abyss`, `Breach`, `Delirium`, `Forgemarks`.

ยูนีค: `GET https://poe.ninja/poe2/api/economy/stash/current/item/overview?league=<ลีก>&type=<หมวด>`
— `UniqueWeapons`, `UniqueArmours`, `UniqueAccessories`, `UniqueFlasks`, `UniqueCharms`,
`UniqueJewels`, `UniqueSanctumRelics`, `UniqueTablets` (ชื่อซ้ำเลือก non-corrupted ที่ listing
เยอะสุด; ชื่อชนกับ exchange ให้ exchange ชนะ). ราคาแปลงเป็น divine /
exalted / chaos ผ่าน `core.rates`. การจับคู่ชื่อ: gem (ปักหมุดชนิด+เลเวล) → exact →
prefix (≥10 ตัว) → fuzzy Levenshtein (>0.84) + แก้ OCR อ่านเลขเพี้ยน (1↔l/I) ใน `split_quantity`

---

# เครดิต & ข้อมูลราคา (Credits)

ตัวอ่านภาษาไทยใช้โมเดล **[OpenThai OCR](https://huggingface.co/iapp/OpenThai2.2-OCR-Text-20261127)** ของ
iApp Technology (Apache-2.0, ดู [LICENSE](models/thai-ocr/LICENSE.txt))

ข้อมูลราคาทั้งหมดมาจาก **[poe.ninja](https://poe.ninja/poe2)** — ขอบคุณที่ทำข้อมูลเศรษฐกิจ
PoE2 ให้ชุมชนใช้ฟรี 🙏 โปรแกรมนี้ดึงข้อมูลแบบ **เบามือ** (cache + รีเฟรชทุก 30 นาที,
อ่านอย่างเดียว ไม่ redistribute) โปรแกรมนี้ไม่ได้สังกัด poe.ninja หรือ Grinding Gear Games

ราคาเทรดจริง (ถ้าเปิดเอง) มาจาก Trade API ของ [pathofexile.com](https://www.pathofexile.com/trade2) —
ถามทีละชิ้นตามที่ผู้เล่นกด และทำตาม rate limit ที่ GGG กำหนด

# สนับสนุน (Support)

โปรแกรมนี้ฟรีและโอเพนซอร์สเต็มตัว ไม่มีล็อกฟีเจอร์ ไม่มีโฆษณา
ถ้าอยากสนับสนุนให้พัฒนาต่อ → **สมัครสมาชิกช่อง [Nokranger (YouTube)](https://www.youtube.com/c/NokrangerChannel/join)** 🙏
(หรือกดได้จากในแอป: หน้า Settings → ปุ่ม F8)

# License

[MIT License](LICENSE) © Nokranger

โอเพนซอร์ส ใช้/แก้/แจกต่อได้อย่างอิสระ
