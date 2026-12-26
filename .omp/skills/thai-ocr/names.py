"""สร้าง src/thai_names.tsv ใหม่จากรายการไอเทมของเว็บเทรด GGG (ภาษาอังกฤษคู่กับไทย). ใช้แค่ stdlib."""
import json
import urllib.request
from pathlib import Path

TABLE = Path(__file__).resolve().parents[3] / "src" / "thai_names.tsv"
AGENT = {"User-Agent": "poe-price-check (github.com/Sup-Film/poe-price-check)"}


def items(host: str) -> dict[str, str]:
    request = urllib.request.Request(f"https://{host}.pathofexile.com/api/trade2/data/static", headers=AGENT)
    with urllib.request.urlopen(request, timeout=30) as response:
        groups = json.load(response)["result"]
    return {entry["id"]: " ".join(entry["text"].split()) for group in groups for entry in group["entries"] if "text" in entry}


def key(name: str) -> str:
    """เหมือน normalize ใน src/normalizer.rs."""
    return " ".join("".join(c if c.isalnum() or c == "_" else " " for c in name.lower()).split())


english, thai = items("www"), items("th")
rows = {key(english[i]): thai[i] for i in english if any("ก" <= c <= "๎" for c in thai.get(i, ""))}
TABLE.write_text("".join(f"{k}\t{rows[k]}\n" for k in sorted(rows)), encoding="utf-8", newline="\n")
print(f"{len(rows)} ชื่อ -> {TABLE}")
