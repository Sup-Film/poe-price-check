"""Data models สำหรับเก็บราคา."""

from __future__ import annotations

from dataclasses import dataclass, field


@dataclass(frozen=True, slots=True)
class PriceEntry:
    """ราคาของไอเทมหนึ่งชิ้น.

    poe.ninja ตั้งราคาในสกุล "primary" ของลีกนั้น ๆ (softcore = divine,
    hardcore = exalted) เราจึงเก็บค่าทั้งสองสกุลไว้เลย เพื่อให้ฝั่งแสดงผล
    เลือกได้ว่าจะโชว์เป็น divine หรือ exalted (เวลาค่าน้อยกว่า 1 divine).

    เก็บราคาเป็น 3 สกุล (divine/exalted/chaos) เพื่อให้ผู้ใช้เลือกหน่วยแสดงผลได้ —
    คำนวณจาก primaryValue × อัตราใน core.rates ตอน parse.

    ค่าที่เก็บไม่ปัดเศษ (ปัดเฉพาะตอนแสดงผล) ไม่งั้นของราคาต่ำ x จำนวนมากจะเพี้ยน.
    None = response นั้นไม่มีอัตราของสกุลนี้ จึงแปลงไม่ได้.

    has_market_data = False หมายถึงไอเทมนี้ poe.ninja รู้จัก แต่ยังไม่มีข้อมูล
    การซื้อขาย — overlay จะได้โชว์ว่า "ไม่มีข้อมูล" แทนที่จะมองไม่เห็นไอเทม.
    """

    divine_value: float | None
    exalted_value: float | None
    chaos_value: float | None = None
    has_market_data: bool = True
    icon: str | None = None  # ลิงก์รูปไอคอน (ใช้กับโหมดจำรูป) — แค่เก็บลิงก์ ไม่ได้โหลด

    def value(self, unit: str) -> float | None:
        """ราคาต่อชิ้นในหน่วยที่เลือก ('divine' | 'exalted' | 'chaos').
        None = ไม่มีข้อมูลซื้อขาย หรือไม่มีอัตราของหน่วยนี้."""
        if not self.has_market_data:
            return None
        if unit == "exalted":
            return self.exalted_value
        if unit == "chaos":
            return self.chaos_value
        return self.divine_value


@dataclass(frozen=True, slots=True)
class PriceSnapshot:
    """ภาพ snapshot ของราคาทั้งหมด ณ เวลาหนึ่ง.

    prices และ keys_by_length ถูกเผยแพร่พร้อมกันแบบ atomic เพื่อให้ผู้อ่าน
    (เช่น loop ของ OCR ในอนาคต) ไม่มีทางเห็น prices ใหม่คู่กับ index เก่า
    ระหว่างที่ background refresh กำลังทำงาน.

    - prices:         key (ชื่อ normalize แล้ว) -> PriceEntry
    - keys_by_length: ความยาวของ key -> รายชื่อ key ที่ยาวเท่านั้น
                      (เตรียมไว้ให้ fuzzy matcher ตอนทำ OCR ใช้ค้นเร็ว ๆ)
    - fetched_at:     epoch seconds ที่ดึงสำเร็จ (None = ยังไม่เคยดึง)
    - variants:       ราคายูนีคแยกตามฐาน + corrupted, key = variant_key(ชื่อ, ฐาน, corrupted) —
                      ใช้กับโหมด Ctrl+C ที่รู้ฐานของชิ้นจริง (OCR ไม่รู้ฐาน จึงใช้ prices แทน)
    - league:         ลีกของราคาชุดนี้ (ราคาทั้งชุดมาจากลีกเดียวเสมอ)
    - failed:         หมวดที่ดึงรอบล่าสุดไม่ได้ (หมวดที่เคยดึงได้ยังใช้ราคารอบก่อนอยู่)
    """

    prices: dict[str, PriceEntry]
    keys_by_length: dict[int, list[str]]
    fetched_at: float | None = None
    variants: dict[str, PriceEntry] = field(default_factory=dict)
    league: str | None = None
    failed: tuple[str, ...] = ()

    @property
    def item_count(self) -> int:
        return len(self.prices)
