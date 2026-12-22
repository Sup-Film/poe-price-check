"""ตรวจโมเดล LeaguePrices.tla ด้วย TLC + เช็คว่าโค้ดที่โมเดลอธิบายยังเหมือนตอนยืนยันล่าสุดไหม.

    py check.py            ตรวจทั้งหมด (ออก 0 = ทุกข้อเป็นไปตามคาด)
    py check.py --sync     บันทึกว่าโมเดลตรงกับโค้ดที่ HEAD แล้ว — ใช้หลังอ่านเทียบเองเท่านั้น

ต้องมี Java 11+ . TLC ถูกโหลดครั้งแรกครั้งเดียว ตรึงเวอร์ชันและ SHA256 ไว้ข้างล่าง.
"""

from __future__ import annotations

import argparse
import ast
import hashlib
import io
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import tokenize
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
SKILL = HERE / "SKILL.md"
MODEL = HERE / "LeaguePrices.tla"
REPO = Path(subprocess.run(["git", "rev-parse", "--show-toplevel"], cwd=HERE, check=True,
                           capture_output=True, text=True).stdout.strip())

TLC_URL = "https://github.com/tlaplus/tlaplus/releases/download/v1.7.4/tla2tools.jar"
TLC_SHA256 = "936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88"
TLC_JAR = Path(os.environ.get("LOCALAPPDATA") or Path.home() / ".cache") / "poe-price-check-verify" / "tla2tools-1.7.4.jar"

ONE_LEAGUE, SETTINGS = "PricesFromOneLeague", "LeagueMatchesSettings"
SHOWN, NEWEST = "ShownPricesMatchSettings", "NewestFetchWins"
CHOICE = "UserChoiceKept"
ALL = (ONE_LEAGUE, SETTINGS, CHOICE, SHOWN, NEWEST)

# (ชื่อ, Mutant, properties, property ที่ต้องพัง หรือ None = ต้องผ่าน, saves, extra, shows)
RUNS = [
    ("โค้ดปัจจุบัน: ผู้ใช้เปลี่ยนลีกสองครั้ง", "none", ALL, None, 2, 0, 1),
    ("โค้ดปัจจุบัน: มีการดึงซ้ำแทรก", "none", ALL, None, 1, 1, 1),
    ("จงใจพัง: thread ดึงราคาย้ายลีกเอง", "worker_switches", (SETTINGS,), SETTINGS, 1, 1, 1),
    ("จงใจพัง: ย้ายลีกทับที่ผู้ใช้เลือก", "overwrite_choice", (CHOICE,), CHOICE, 1, 1, 1),
    ("จงใจพัง: ย้ายลีกแล้วไม่ซ่อนราคาเดิม", "keep_labels", (SHOWN,), SHOWN, 1, 1, 1),
    ("จงใจพัง: โชว์ผลสแกนที่ตกรอบแล้ว", "ignore_token", (SHOWN,), SHOWN, 1, 1, 1),
    ("จงใจพัง: เปลี่ยนลีกแล้วไม่ล้างราคา", "keep_prices", (ONE_LEAGUE,), ONE_LEAGUE, 1, 1, 1),
    ("จงใจพัง: รับผลดึงของลีกเก่า", "accept_old_league", (ONE_LEAGUE,), ONE_LEAGUE, 1, 1, 1),
    ("จงใจพัง: ผลดึงที่มาช้าทับของใหม่", "accept_late_fetch", (NEWEST,), NEWEST, 1, 1, 1),
]

STEPS = {
    "SyncRead": "thread ดึงราคา: _sync_leagues อ่าน repo.league แล้วเช็คว่าลีกจบหรือยัง",
    "SyncNotify": 'thread ดึงราคา: queue.put("league_switched") แล้วจบ',
    "FetchBegin": "thread ดึงราคา: fetch() จำลีกและรับเลขลำดับ",
    "FetchEnd": "thread ดึงราคา: fetch() ได้คำตอบแล้วเผยแพร่ (หรือทิ้งผล)",
    "ExtraFetch": "auto-refresh หรือปุ่มดึงราคาใหม่ เริ่มดึงอีกรอบ",
    "PressSettings": "ผู้ใช้กดปุ่ม Settings",
    "SaveLeague": "Tk: ผู้ใช้เปลี่ยนลีกแล้วบันทึก (_apply_settings)",
    "PressScan": "Tk: กด F9 (_toggle)",
    "CopyItem": "Tk: กด Ctrl+C บนไอเทม (_on_clipboard)",
    "ScanLine": "thread สแกน: จับคู่ราคาหนึ่งบรรทัด (repo.match)",
    "ScanPut": 'thread สแกน: queue.put("show")',
    "HandleMessage": "Tk: _poll หยิบข้อความแรกใน queue",
}

# state ที่โมเดลอธิบาย — ใครเขียนนอกฟังก์ชันในตาราง = โมเดลยังไม่รู้จัก
SHARED = {"league", "_league", "_snapshot", "_last_good", "_started", "_published", "_view", "_action"}

ROW = re.compile(r"^\| `(poe_price/\w+\.py)::([\w.]+)` \| (.*?) \| `(\w*)` \|$", re.M)
SYNC = re.compile(r"^(Sync commit: )`(\w+)`$", re.M)


# ---- โค้ดยังตรงกับตอนยืนยันล่าสุดไหม -------------------------------------------

def functions(source: str) -> dict[str, list[ast.AST]]:
    """ชื่อเต็ม (Class.method, function.inner) -> def ทุกตัวที่ใช้ชื่อนั้น (property มี getter + setter)."""
    found: dict[str, list[ast.AST]] = {}

    def walk(node: ast.AST, prefix: str) -> None:
        for child in ast.iter_child_nodes(node):
            if isinstance(child, (ast.FunctionDef, ast.ClassDef)):
                found.setdefault(prefix + child.name, []).append(child)
                walk(child, f"{prefix}{child.name}.")

    walk(ast.parse(source), "")
    return found


def fingerprint(source: str, nodes: list[ast.AST]) -> str:
    """hash ของ token ในฟังก์ชัน — แก้ comment, docstring หรือการเว้นบรรทัดไม่นับ."""
    skip = {tokenize.COMMENT, tokenize.NL, tokenize.NEWLINE, tokenize.INDENT, tokenize.DEDENT}
    lines = source.splitlines(keepends=True)
    digest = hashlib.sha256()
    for node in nodes:
        first = node.body[0]
        doc = range(0)
        if isinstance(first, ast.Expr) and isinstance(getattr(first.value, "value", None), str):
            doc = range(first.lineno, first.end_lineno + 1)
        start = min([node.lineno] + [d.lineno for d in node.decorator_list])
        text = "if 1:\n" + "".join(lines[start - 1:node.end_lineno])
        if not lines[start - 1][:1].isspace():
            text = "".join(lines[start - 1:node.end_lineno])
        offset = start - (2 if text.startswith("if 1:\n") else 1)
        for token in tokenize.generate_tokens(io.StringIO(text).readline):
            if token.type not in skip and token.start[0] + offset not in doc:
                digest.update(token.string.encode() + b"\0")
    return digest.hexdigest()[:12]


def check_code() -> tuple[list[str], dict[tuple[str, str], str]]:
    """คืน (สิ่งที่ต้องกลับไปดู, hash ปัจจุบันของทุกแถว)."""
    problems, now, covered = [], {}, {}
    for path, name, _, saved in ROW.findall(SKILL.read_text(encoding="utf-8")):
        source = (REPO / path).read_text(encoding="utf-8")
        nodes = functions(source).get(name)
        if not nodes:
            problems.append(f"หาไม่เจอ: {path}::{name} (เปลี่ยนชื่อหรือลบไปแล้ว?)")
            continue
        now[path, name] = fingerprint(source, nodes)
        covered.setdefault(path, []).extend((n.lineno, n.end_lineno) for n in nodes)
        if now[path, name] != saved:
            problems.append(f"เปลี่ยนไปจากตอนยืนยัน: {path}:{nodes[0].lineno} {name}")
    if not now:
        problems.append("อ่านตารางใน SKILL.md ไม่ได้")

    for file in sorted((REPO / "poe_price").rglob("*.py")):
        path = file.relative_to(REPO).as_posix()
        tree = ast.parse(file.read_text(encoding="utf-8"))
        inits = [(n.lineno, n.end_lineno) for n in ast.walk(tree)
                 if isinstance(n, ast.FunctionDef) and n.name == "__init__"]
        for node in ast.walk(tree):
            if isinstance(node, ast.Attribute) and isinstance(node.ctx, ast.Store) and node.attr in SHARED \
                    and not any(a <= node.lineno <= b for a, b in inits + covered.get(path, [])):
                problems.append(f"มีคนเขียน .{node.attr} นอกฟังก์ชันที่โมเดลรู้จัก: {path}:{node.lineno}")
    return problems, now


def sync(now: dict[tuple[str, str], str]) -> int:
    files = sorted({path for path, _ in now})
    git = lambda *a: subprocess.run(["git", *a], cwd=REPO, check=True, capture_output=True, text=True).stdout.strip()
    if git("status", "--porcelain", "--", *files):
        print("commit โค้ดก่อน: ไฟล์ที่โมเดลอธิบายยังมีการแก้ที่ไม่ได้ commit")
        return 1
    text = SKILL.read_text(encoding="utf-8")
    text = ROW.sub(lambda m: f"| `{m[1]}::{m[2]}` | {m[3]} | `{now[m[1], m[2]]}` |", text)
    text = SYNC.sub(lambda m: f"{m[1]}`{git('rev-parse', 'HEAD')}`", text)
    SKILL.write_text(text, encoding="utf-8", newline="\n")
    print("บันทึก sync commit และ hash ใหม่ลง SKILL.md แล้ว")
    return 0


# ---- TLC --------------------------------------------------------------------

def tlc_jar() -> Path:
    if not TLC_JAR.exists():
        print(f"โหลด TLC 1.7.4 -> {TLC_JAR}")
        TLC_JAR.parent.mkdir(parents=True, exist_ok=True)
        with urllib.request.urlopen(TLC_URL, timeout=60) as response:
            data = response.read()
        if hashlib.sha256(data).hexdigest() == TLC_SHA256:
            TLC_JAR.write_bytes(data)
    if not TLC_JAR.exists() or hashlib.sha256(TLC_JAR.read_bytes()).hexdigest() != TLC_SHA256:
        sys.exit(f"SHA256 ของ TLC ไม่ตรงกับที่ตรึงไว้ — ไม่รัน (ลบ {TLC_JAR} แล้วลองใหม่)")
    return TLC_JAR


def run_tlc(jar: Path, work: Path, mutant: str, properties, saves, extra, shows) -> str:
    workers = ", ".join(str(i + 1) for i in range(1 + saves + extra))  # พอให้ทุกการดึงมี thread ของตัวเอง
    config = ["SPECIFICATION Spec", "CHECK_DEADLOCK FALSE", "CONSTANTS", "  None = None",
              '  Ended = "Ended"', '  Current = "Current"', '  Other = "Other"',
              '  Types = {"Currency", "Runes"}', f"  Workers = {{{workers}}}",
              f"  MaxSaves = {saves}", f"  MaxExtra = {extra}", f"  MaxShows = {shows}",
              f'  Mutant = "{mutant}"']
    config += [("PROPERTY " if p == NEWEST else "INVARIANT ") + p for p in properties]
    (work / "run.cfg").write_text("\n".join(config) + "\n", encoding="utf-8")
    shutil.copy(MODEL, work)
    # worker เดียวเมื่อคาดว่าจะพัง: ได้ลำดับที่สั้นที่สุด และเหมือนเดิมทุกครั้ง
    threads = "auto" if mutant == "none" else "1"
    result = subprocess.run(
        ["java", "-XX:+UseParallelGC", "-Dfile.encoding=UTF-8", "-jar", str(jar), "-workers", threads,
         "-config", "run.cfg", MODEL.name],
        cwd=work, capture_output=True, text=True, encoding="utf-8", errors="replace")
    return result.stdout + result.stderr


def verdict(output: str) -> str | None:
    """None = ผ่านครบทุก state, ชื่อ property = พังข้อนั้น, อื่น ๆ = โมเดลรันไม่ได้."""
    broken = re.search(r"(?:Invariant|Action property) (\w+) is violated", output)
    if broken:
        return broken[1]
    if "Model checking completed. No error has been found." in output:
        return None
    return "โมเดลรันไม่ได้"


def tell(output: str) -> None:
    """เล่า counterexample เป็นขั้นตอนในคำของโค้ด."""
    for number, step, state in re.findall(r"^State (\d+): <(\w+)[^\n]*\n(.*?)(?=^State |^\d+ states|\Z)",
                                          output, re.M | re.S):
        value = lambda name: (re.search(rf"^/\\ {name} = (.*)$", state, re.M) or ["", "?"])[1]
        print(f"      {number}. {STEPS.get(step, 'เริ่มโปรแกรม ลีกที่ตั้งไว้จบไปแล้ว')}"
              f"  [repo={value('repoLeague')} Settings={value('cfgLeague')} จอ={value('view')}]")


def main() -> int:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--sync", action="store_true", help="โมเดลตรงกับโค้ดที่ HEAD แล้ว (อ่านเทียบเองก่อน)")
    args = parser.parse_args()

    problems, now = check_code()
    if args.sync:
        return sync(now)
    if problems:
        print("DRIFT: โค้ดเปลี่ยนไปหลังยืนยันโมเดล — ผล TLC ข้างล่างอาจไม่ใช่เรื่องของโค้ดนี้แล้ว")
        print(*(f"  - {p}" for p in problems), sep="\n")
    else:
        print("ok    โค้ดตรงกับตอนยืนยันโมเดล")

    if shutil.which("java") is None:
        sys.exit("ไม่มี Java ใน PATH (ต้องใช้ 11 ขึ้นไป) — ยังไม่ได้ตรวจโมเดล")
    jar, failed = tlc_jar(), False
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        for title, mutant, properties, expected, *bounds in RUNS:
            began = time.monotonic()
            output = run_tlc(jar, Path(temp), mutant, properties, *bounds)
            got = verdict(output)
            states = re.findall(r"([\d,]+) distinct states found", output)
            result = "ผ่าน" if got is None else f"พัง {got}"
            print(f"{'ok   ' if got == expected else 'FAIL '} {title}: {result}"
                  f"  ({states[-1] if states else '?'} states, {time.monotonic() - began:.0f}s)")
            if got != expected:
                failed = True
                print(f"      คาดว่า: {'ผ่าน' if expected is None else 'พัง ' + expected}")
                if got == "โมเดลรันไม่ได้":
                    print(output[-2000:])
            if got not in (None, "โมเดลรันไม่ได้") and mutant == "none":
                tell(output)
    return 1 if problems or failed else 0


if __name__ == "__main__":
    sys.exit(main())
