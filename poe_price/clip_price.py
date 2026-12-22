"""ตีราคาไอเทมจากข้อความ Ctrl+C (ParsedItem) ด้วยราคา poe.ninja ใน snapshot.

ฟังก์ชันบริสุทธิ์ (ไม่แตะเน็ต/หน้าจอ) — ทดสอบ offline ได้.
ข้อความจากเกมเป็นชื่อเป๊ะ จึงจับคู่แบบ exact (+ เจมแบบปักเลเวล) เท่านั้น ไม่ใช้ fuzzy
(fuzzy มีไว้ทนชื่อเพี้ยนจาก OCR — ที่นี่ไม่มีอะไรเพี้ยน ใช้แล้วมีแต่เสี่ยงได้ราคาผิดชิ้น).
"""

from __future__ import annotations

from dataclasses import dataclass
from decimal import Decimal

from .client import VARIANT_SEP, variant_key
from .item_text import ParsedItem
from .matcher import try_resolve_gem_key
from .models import PriceEntry, PriceSnapshot
from .normalizer import normalize

NO_PRICE = "ไม่มีราคาใน poe.ninja"
NO_TRADE_DATA = "poe.ninja ยังไม่มีข้อมูลซื้อขาย"


@dataclass(frozen=True, slots=True)
class ClipQuote:
    """ผลตีราคาไอเทมที่ก๊อปมา.

    - title:   ข้อความหัวป้าย (เช่น "Mageblood" / "20x Divine Orb")
    - entry:   ราคาต่อชิ้นจาก poe.ninja (None = ไม่มีราคา -> ดู note)
    - quantity: จำนวนกอง
    - note:    เหตุที่ไม่มีราคา หรือข้อควรระวังของราคาที่โชว์ (เช่น เป็นราคาของฐานอื่น)
    - trade:   ถามราคาเทรดจริงของ GGG ได้ไหม (เฉพาะยูนีคที่ identify แล้ว)
    """

    title: str
    entry: PriceEntry | None
    quantity: int = 1
    note: str | None = None
    trade: bool = False

    def total(self, unit: str) -> float | None:
        value = None if self.entry is None else self.entry.value(unit)
        return None if value is None else value * self.quantity


def fmt_price(value: float) -> str:
    """ตัวเลขราคาบนป้าย: ค่าน้อยคง 4 หลักสำคัญ (0.0031 / 25.3), ค่ามากใส่คอมมา (134,054)
    ไม่ออกเป็นเลขยกกำลัง (6.667e-05) ที่คนอ่านไม่ออก."""
    if abs(value) >= 999.95:  # ตั้งแต่ค่านี้ .4g ปัดขึ้นเป็น 1000
        return f"{value:,.0f}"
    return format(Decimal(f"{value:.4g}"), "f")


def divine_to(unit: str, divine: float, snapshot: PriceSnapshot) -> float | None:
    """แปลงมูลค่าหน่วย divine เป็นหน่วยที่ผู้ใช้เลือก ด้วยอัตราของ Divine Orb ใน snapshot.
    None = ไม่มีอัตราของหน่วยนั้น."""
    if unit == "divine":
        return divine
    orb = snapshot.prices.get("divine orb")
    rate = None if orb is None else orb.value(unit)
    return None if rate is None else divine * rate


def _unique_price(snapshot: PriceSnapshot, item: ParsedItem) -> tuple[PriceEntry | None, str | None]:
    """(ราคา, ข้อควรระวัง): ฐาน+corrupted ตรง -> ฐานเดียวกันอีกสถานะ -> ราคาตามชื่อ."""
    # รู้ฐาน -> ใช้ราคาของฐานนั้นก่อน (เช่น Runemastered แพงกว่าฐานปกติหลายเท่า)
    entry = snapshot.variants.get(variant_key(item.name, item.base_type, item.corrupted))
    if entry is not None:
        return entry, None
    entry = snapshot.variants.get(variant_key(item.name, item.base_type, not item.corrupted))
    if entry is not None:
        return entry, "ราคาของชิ้นที่ไม่ corrupted" if item.corrupted else "ราคาของชิ้นที่ corrupted"
    name = normalize(item.name)
    entry = snapshot.prices.get(name)
    if entry is None:
        return None, NO_PRICE
    prefix = name + VARIANT_SEP
    other_base = any(key.startswith(prefix) for key in snapshot.variants)
    return entry, "ราคาของฐานอื่น" if other_base else None


def quote_item(snapshot: PriceSnapshot, item: ParsedItem) -> ClipQuote:
    rarity = item.rarity

    if item.unidentified:
        return ClipQuote(item.base_type, None, note="ยังไม่ identify — ตีราคาไม่ได้")

    if rarity == "Unique":
        entry, note = _unique_price(snapshot, item)
        if entry is not None and not entry.has_market_data:
            note = NO_TRADE_DATA
        title = f"{item.name} (corrupted)" if item.corrupted else item.name
        return ClipQuote(title, entry, note=note, trade=True)

    if rarity in ("Rare", "Magic"):
        return ClipQuote(item.name, None, note="ของ rare/magic ตีราคาตาม mod ไม่ได้")

    # currency / normal / gem — ชื่อบรรทัดเดียว. เจมเติมเลเวลให้ตรง key ของ poe.ninja
    lookup = item.name
    if item.gem_level is not None and "level" not in lookup.lower():
        lookup = f"{lookup} Level {item.gem_level}"
    key = normalize(lookup)
    is_gem, gem_key = try_resolve_gem_key(key)
    entry = snapshot.prices.get(gem_key if is_gem else key)
    title = f"{item.stack}x {item.name}" if item.stack > 1 else item.name
    if entry is None:
        note = NO_PRICE
    else:
        note = None if entry.has_market_data else NO_TRADE_DATA
    return ClipQuote(title, entry, quantity=item.stack, note=note)
