"""ตั้งค่าโปรแกรม (league, ปุ่มลัด ฯลฯ) — เก็บเป็น JSON ด้วย stdlib ล้วน.

เก็บไว้ที่ %LOCALAPPDATA%\\PoePriceHelper\\config.json (ถ้าไม่มีก็ใช้โฮมไดเรกทอรี)
เพื่อให้ค่าอยู่รอดข้ามการอัปเดตเวอร์ชัน.
"""

from __future__ import annotations

import json
import os
from dataclasses import asdict, dataclass, fields

from .leagues import DEFAULT_LEAGUE

APP_NAME = "PoePriceHelper"
AUTO_HIDE_CHOICES = (0, 10, 20, 30, 60)  # วินาที; 0 = ไม่หายเอง


def data_dir() -> str:
    base = os.environ.get("LOCALAPPDATA") or os.path.expanduser("~")
    path = os.path.join(base, APP_NAME)
    os.makedirs(path, exist_ok=True)
    return path


def config_path() -> str:
    return os.path.join(data_dir(), "config.json")


@dataclass
class AppConfig:
    league: str = DEFAULT_LEAGUE  # ลีกจบเมื่อไหร่ app ย้ายให้เองตอนเปิด (ดู leagues.py)
    currency: str = "divine"            # หน่วยที่จะแสดง: "divine" | "exalted" | "chaos"
    # เขียนบรรทัด OCR ที่ไม่ใช่ไอเทมลง last_scan.txt ด้วยไหม (debug; อาจติดแชตบนจอ — แก้ใน JSON เอง)
    show_unmatched: bool = False
    window_alpha: int = 190             # ความโปร่งแสงของ overlay (0-255; มาก=ทึบ)
    # ปุ่มลัด (ชื่อปุ่ม เช่น "F9") — ตั้งได้ผ่านหน้า Settings.
    # default เลี่ยง F5 (มักชนปุ่มในเกม) ใช้ F9/F6
    toggle_key: str = "F9"
    currency_key: str = "F6"
    icon_key: str = "F7"                # จำรูปไอคอนในตาราง (Ritual / กระเป๋า / stash)
    settings_key: str = "F8"            # เปิดหน้าตั้งค่า (F8 ชนปุ่มถ่ายภาพหน้าจอของเกม -> ให้เปลี่ยนได้)
    auto_hide: int = 30                 # ราคาจาก F9/F7 หายเองกี่วินาที (0 = ค้างจนกดปุ่มซ้ำ)
    # โหมด Ctrl+C: ผู้เล่นกด Ctrl+C บนไอเทมเอง -> ขึ้นราคาข้างเมาส์ (อ่าน clipboard อย่างเดียว)
    clipboard_mode: bool = True
    # ถามราคาเทรดจริงจาก pathofexile.com (ยูนีค, โหมด Ctrl+C) — ต่อเน็ตเพิ่มอีกที่ จึงปิดไว้ก่อน
    trade_enabled: bool = False

    def save(self, path: str | None = None) -> None:
        # เขียนไฟล์ชั่วคราวให้เสร็จก่อนค่อยสลับ — ดิสก์เต็ม/ไฟดับกลางทาง ไฟล์เดิมยังอยู่ครบ
        path = path or config_path()
        temp = path + ".tmp"
        with open(temp, "w", encoding="utf-8") as f:
            json.dump(asdict(self), f, ensure_ascii=False, indent=2)
        os.replace(temp, path)

    @classmethod
    def load(cls, path: str | None = None) -> "AppConfig":
        path = path or config_path()
        if not os.path.exists(path):
            return cls()
        try:
            with open(path, encoding="utf-8") as f:
                data = json.load(f)
            if not isinstance(data, dict):
                raise ValueError("ไม่ใช่ JSON object")
        except OSError as exc:
            print(f"[config] อ่านไม่ได้ ใช้ค่าเริ่มต้น: {exc!r}")
            return cls()
        except ValueError as exc:  # JSON เสีย หรือไม่ใช่ UTF-8 — เก็บไฟล์ไว้ให้กู้เอง
            print(f"[config] ไฟล์เสีย ย้ายไป {path}.bad แล้วใช้ค่าเริ่มต้น: {exc!r}")
            try:
                os.replace(path, path + ".bad")
            except OSError:
                pass
            return cls()
        cfg = cls()
        for field in fields(cls):
            # ชนิดผิด (แก้ไฟล์เอง) -> ใช้ค่าเริ่มต้นเฉพาะช่องนั้น. เทียบ type ตรง ๆ เพราะ bool เป็น int ด้วย
            value = data.get(field.name)
            if type(value) is type(getattr(cfg, field.name)) and value != "":
                setattr(cfg, field.name, value)
        cfg.auto_hide = max(0, cfg.auto_hide)
        # ผู้ใช้เดิมอาจตั้ง F7 เป็นปุ่มอื่นไว้ก่อนมีโหมดจำรูป -> ย้ายปุ่มจำรูปไปปุ่มที่ว่าง
        used = (cfg.toggle_key, cfg.currency_key, cfg.settings_key)
        if cfg.icon_key in used:
            cfg.icon_key = next(k for k in ("F7", "F10", "F11", "F12") if k not in used)
        return cfg
