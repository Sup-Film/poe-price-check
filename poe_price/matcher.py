"""Fuzzy matching: จับคู่ชื่อไอเทม (ที่อาจอ่านเพี้ยนจาก OCR) เข้ากับ price key.

ลำดับการ resolve (ตรงกับต้นฉบับ C# ScanEngine):
  1. Uncut gem  — ปักหมุดด้วย "ชนิด + เลเวล" แบบเป๊ะ ไม่ใช้ fuzzy เด็ดขาด
                  (เจมต่างเลเวลราคาต่างกันหลายเท่า อ่านเลขเพี้ยนตัวเดียวก็พังได้)
  2. exact      — ชื่อ normalize แล้วตรงกับ key เป๊ะ
  3. prefix     — ชื่อยาว ≥ 10 ตัว และขึ้นต้น key อยู่ key เดียว (หลาย key จะไม่เลือกเอง)
  4. fuzzy      — ชื่อยาว ≥ 7 ตัว, ใช้ Levenshtein หา key ที่คล้ายสุดเหนือ threshold
                  คำระดับ/ฝั่ง (lesser/greater/...) ต้องตรง และผลที่สูสีกันจะไม่จับ
ถ้าข้อ 3 เจอหลาย key แล้วข้อ 4 ก็ตัดสินไม่ได้ = "ambiguous"

ทุกอย่างเป็นฟังก์ชันบริสุทธิ์ ทดสอบได้แบบ offline ไม่ต้องมี snapshot จริง.
"""

from __future__ import annotations

import re
from dataclasses import dataclass

from .models import PriceEntry, PriceSnapshot
from .normalizer import normalize

# ความคล้าย (1 - editDistance/maxLen) ต้อง "มากกว่า" ค่านี้ถึงนับเป็น fuzzy match.
# 0.84 = ผิดได้ 1 ตัวเมื่อชื่อยาว 7 ตัวขึ้นไป, 2 ตัวเมื่อยาว 13 ตัวขึ้นไป.
FUZZY_THRESHOLD = 0.84
# คะแนน ≥ ค่านี้ เชื่อถือได้เท่า exact (lock ทันทีไม่ต้องอ่านซ้ำ).
HIGH_CONFIDENCE_THRESHOLD = 0.92

_MIN_PREFIX_LEN = 10
_MIN_FUZZY_LEN = 7

# คำที่แยกเป็นไอเทมคนละตัว (ระดับ/ฝั่ง) — fuzzy ห้ามสลับหรือเติม/ตัดทิ้ง
_DISTINCT_WORDS = ("lesser", "greater", "perfect", "sinistral", "dextral")

# เจมตีราคาด้วยชนิด+เลเวลเท่านั้น key กลุ่มนี้จึงห้ามเข้า fuzzy
# (prefix ไม่ต้องกัน: ชื่อที่ขึ้นต้น "uncut" ถูกจับเป็นเจมไปก่อนแล้ว)
_GEM_KEY_PREFIX = "uncut "
_GEM_TYPES = ("skill", "spirit", "support")
_GEM_LEVEL = re.compile(r"\blevel\s+(\d+)\b")


@dataclass(frozen=True, slots=True)
class MatchResult:
    """ผลการจับคู่ชื่อ -> ราคา.

    - matched()  : เจอราคาไหม
    - key        : price key ที่จับได้ (ใช้ key นี้เก็บแทน OCR ที่ noisy เพื่อให้ lock นิ่ง)
    - entry      : ราคา (None ถ้าไม่เจอ)
    - exact      : เชื่อถือได้เท่า exact หรือไม่ (fuzzy คะแนนสูงก็ True)
    - is_gem     : ถูกระบุว่าเป็น uncut gem
    - method     : "gem" | "exact" | "prefix" | "fuzzy" | "gem-unknown" | "ambiguous" | "miss"
                   ("ambiguous" = ข้อความขึ้นต้นหลายไอเทม ไม่รู้ว่าชิ้นไหน ควรโชว์ '?')
    - score      : คะแนนความคล้าย (เฉพาะ fuzzy), ไม่งั้น None
    """

    key: str | None
    entry: PriceEntry | None
    exact: bool = False
    is_gem: bool = False
    method: str = "miss"
    score: float | None = None

    def matched(self) -> bool:
        return self.entry is not None


def levenshtein(a: str, b: str) -> int:
    """edit distance แบบสองแถว (ประหยัดหน่วยความจำ) — ตรงกับต้นฉบับ."""
    prev = list(range(len(b) + 1))
    curr = [0] * (len(b) + 1)
    for i in range(1, len(a) + 1):
        curr[0] = i
        ai = a[i - 1]
        for j in range(1, len(b) + 1):
            cost = 0 if ai == b[j - 1] else 1
            curr[j] = min(curr[j - 1] + 1, prev[j] + 1, prev[j - 1] + cost)
        prev, curr = curr, prev
    return prev[len(b)]


def _distinct_marks(name: str) -> list[tuple[str, str]]:
    """คำในชื่อ OCR ที่เป็นคำระดับ/ฝั่ง -> [(คำที่อ่านได้, คำจริง)]. ยอมให้อ่านเพี้ยน 2 ตัว."""
    tokens = name.split()
    marks: list[tuple[str, str]] = []
    for token in tokens:
        for word in _DISTINCT_WORDS:
            if word in token or (abs(len(token) - len(word)) <= 2 and levenshtein(token, word) <= 2):
                marks.append((token, word))
                break
    # OCR ตัดคำกลางคัน ("le ser") — ต่อคำติดกันแล้วเทียบแบบเข้มกว่า (เพี้ยนได้ 1 ตัว)
    for first, second in zip(tokens, tokens[1:]):
        joined = first + second
        for word in _DISTINCT_WORDS:
            if abs(len(joined) - len(word)) <= 1 and levenshtein(joined, word) <= 1:
                marks.append((joined, word))
                break
    return marks


def _words_agree(marks: list[tuple[str, str]], key: str) -> bool:
    """คำระดับ/ฝั่งของชื่อ OCR กับของ key ต้องตรงกันทั้งสองทาง."""
    key_words = key.split()
    for word in _DISTINCT_WORDS:
        if word in key_words and all(w != word for _, w in marks):
            return False
    # คำธรรมดาที่หน้าตาคล้ายคำระดับ ("vessel", "essence" ที่อ่านขาด) ผ่านได้
    # ถ้า key มีคำที่ใกล้มันไม่น้อยกว่าคำระดับ หรือเป็นท่อนต้นของคำใน key (ถูกตัดกลางคัน)
    return all(
        word in key_words
        or any(
            k.startswith(token) or levenshtein(token, k) <= min(2, levenshtein(token, word))
            for k in key_words
        )
        for token, word in marks
    )


def best_fuzzy(
    keys_by_length: dict[int, list[str]],
    name: str,
    threshold: float = FUZZY_THRESHOLD,
) -> tuple[str, float] | None:
    """หา key ที่คล้าย name สุดด้วย Levenshtein, คืน (key, score) หรือ None.

    เช็คเฉพาะ key ที่ความยาวต่างจาก name ไม่เกิน ±3 (โดยใช้ index ตามความยาว)
    — ถูกกว่ามากเพราะไม่ต้องวนทุก key และความยาวต่างมากยังไงก็ไม่ใกล้.
    ต้องได้คะแนน "มากกว่า" threshold จริง ๆ ถึงชนะ, คำระดับ/ฝั่งต้องตรง,
    ไม่รวม key ของเจม. คืน None ด้วยถ้ามี key อื่นที่ใกล้เท่า ๆ กัน (ไม่เดา).
    """
    size = len(name)
    lengths = range(max(0, size - 3), size + 4)
    counts = [(char, name.count(char)) for char in set(name)]
    marks = _distinct_marks(name)

    def lower_bound(key: str) -> int:
        # ระยะจริงไม่มีทางน้อยกว่าจำนวนตัวอักษรที่จับคู่กันไม่ได้ — ถูกกว่า levenshtein มาก
        common = 0
        for char, n in counts:
            m = key.count(char)
            common += n if n < m else m
        return max(size, len(key)) - common

    best: str | None = None
    best_score = threshold
    best_dist = 0
    for length in lengths:
        longest = max(size, length)
        for key in keys_by_length.get(length, ()):
            if 1.0 - lower_bound(key) / longest <= best_score:
                continue
            dist = levenshtein(name, key)
            score = 1.0 - dist / longest
            if score > best_score and not key.startswith(_GEM_KEY_PREFIX) and _words_agree(marks, key):
                best, best_score, best_dist = key, score, dist
    if best is None:
        return None

    # คู่แข่งที่ระยะเท่ากัน หรือห่างกว่าแค่ 1 ทั้งที่สอง key ต่างกันเกิน 1 ตัว
    # = ตัวอักษรที่ใช้แยกสองชื่อนี้อ่านเสียไป -> ตัดสินไม่ได้
    limit = best_dist + 1
    for length in lengths:
        for key in keys_by_length.get(length, ()):
            if key == best or lower_bound(key) > limit:
                continue
            dist = levenshtein(name, key)
            if dist > limit or (dist == limit and levenshtein(best, key) <= 1):
                continue
            if not key.startswith(_GEM_KEY_PREFIX) and _words_agree(marks, key):
                return None
    return best, best_score


def try_resolve_gem_key(normalized_name: str) -> tuple[bool, str | None]:
    """ตรวจว่าเป็น uncut gem ไหม + ปักหมุด key.

    คืน (is_gem, key):
      - is_gem=True, key="uncut <type> gem level <n>"  เมื่ออ่านชนิดและเลเวลได้ครบ
      - is_gem=True, key=None                          เป็นเจมแต่อ่านชนิด/เลเวลไม่ได้ -> โชว์ '?'
      - is_gem=False, key=None                         ไม่ใช่เจม

    เกณฑ์: ต้องมีคำแบบ "uncut" (ทนเพี้ยน 1 ตัว เช่น "uncot") บวกคำชนิดหรือ "gem".
    มอดบนเกียร์ ("... Skill Gems") จึงไม่ถูกนับ. คำชนิดทนเพี้ยนได้ 2 ตัว ("5kill",
    "spirlt") แต่เลขเลเวลต้องอ่านได้เป็นตัวเลขตรง ๆ เท่านั้น.
    """
    words = normalized_name.split()
    if not any("uncut" in w or levenshtein(w, "uncut") <= 1 for w in words):
        return False, None
    (dist, gem_type), (runner_up, _) = sorted(
        (min(levenshtein(w, t) for w in words), t) for t in _GEM_TYPES
    )[:2]
    type_ok = dist <= 2 and runner_up > dist
    if not type_ok and "gem" not in normalized_name:
        return False, None
    level_match = _GEM_LEVEL.search(normalized_name)
    if type_ok and level_match:
        return True, f"uncut {gem_type} gem level {level_match.group(1)}"
    return True, None


def resolve(snapshot: PriceSnapshot, raw_name: str) -> MatchResult:
    """จับคู่ชื่อดิบ (จะ normalize ให้เอง) เข้ากับราคาใน snapshot ตามลำดับ
    gem -> exact -> prefix -> fuzzy. คืน MatchResult เสมอ (miss ก็มี result)."""
    name = normalize(raw_name)
    prices = snapshot.prices

    # 1) uncut gem — ปักหมุดเป๊ะ ไม่ fuzzy
    is_gem, gem_key = try_resolve_gem_key(name)
    if is_gem:
        if gem_key is not None and gem_key in prices:
            return MatchResult(gem_key, prices[gem_key], exact=True, is_gem=True, method="gem")
        # เป็นเจมแต่ปักราคาไม่ได้ -> '?' ไม่ตกไป fuzzy
        return MatchResult(None, None, exact=False, is_gem=True, method="gem-unknown")

    # 2) exact
    entry = prices.get(name)
    if entry is not None:
        return MatchResult(name, entry, exact=True, method="exact")

    # 3) prefix (เฉพาะชื่อยาวพอ และชี้ไปไอเทมเดียว)
    ambiguous = False
    if len(name) >= _MIN_PREFIX_LEN:
        candidates = [k for k in prices if k.startswith(name)]
        if len(candidates) == 1:
            prefix_key = candidates[0]
            return MatchResult(prefix_key, prices[prefix_key], exact=False, method="prefix")
        ambiguous = len(candidates) > 1

    # 4) fuzzy (เฉพาะชื่อยาวพอ)
    if len(name) >= _MIN_FUZZY_LEN:
        found = best_fuzzy(snapshot.keys_by_length, name)
        if found is not None:
            fuzzy_key, score = found
            return MatchResult(
                fuzzy_key,
                prices[fuzzy_key],
                exact=score >= HIGH_CONFIDENCE_THRESHOLD,
                method="fuzzy",
                score=score,
            )

    return MatchResult(None, None, method="ambiguous" if ambiguous else "miss")
