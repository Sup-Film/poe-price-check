"""ตรวจโมเดล LeaguePrices.tla ด้วย TLC + เช็คว่าโค้ดที่โมเดลอธิบายยังเหมือนตอนยืนยันล่าสุดไหม.

    py check.py            ตรวจทั้งหมด (ออก 0 = ทุกข้อเป็นไปตามคาด)
    py check.py --force    รัน TLC ใหม่ แม้โมเดลกับสคริปต์ไม่เปลี่ยนจากรอบที่ผ่านแล้ว
    py check.py --sync     บันทึกว่าโมเดลตรงกับโค้ดที่ HEAD แล้ว — ใช้หลังอ่านเทียบเองเท่านั้น

ต้องมี Java 11+ . TLC ถูกโหลดครั้งแรกครั้งเดียว ตรึงเวอร์ชันและ SHA256 ไว้ข้างล่าง.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
SKILL = HERE / "SKILL.md"
MODEL = HERE / "LeaguePrices.tla"
REPO = Path(subprocess.run(["git", "rev-parse", "--show-toplevel"], cwd=HERE, check=True,
                           capture_output=True, text=True).stdout.strip())

TLC_URL = "https://github.com/tlaplus/tlaplus/releases/download/v1.7.4/tla2tools.jar"
TLC_SHA256 = "936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88"
TLC_JAR = Path(os.environ.get("LOCALAPPDATA") or Path.home() / ".cache") / "poe-price-check-verify" / "tla2tools-1.7.4.jar"
PASSED = TLC_JAR.with_name("league-prices-passed.txt")  # บรรทัดละรอบที่ผ่านครบ: input_hash วันเวลา

ONE_LEAGUE, SETTINGS = "PricesFromOneLeague", "LeagueMatchesSettings"
SHOWN, NEWEST = "ShownPricesMatchSettings", "NewestFetchWins"
CHOICE = "UserChoiceKept"
ALL = (ONE_LEAGUE, SETTINGS, CHOICE, SHOWN, NEWEST)

# (ชื่อ, Mutant, properties, property ที่ต้องพัง หรือ None = ต้องผ่าน, saves, extra, shows)
RUNS = [
    ("โค้ดปัจจุบัน: ผู้ใช้เปลี่ยนลีกสองครั้ง", "none", ALL, None, 2, 0, 1),
    ("โค้ดปัจจุบัน: มีการดึงซ้ำแทรก", "none", ALL, None, 1, 1, 1),
    ("โค้ดปัจจุบัน: thread เบื้องหลังลองใหม่แทรก", "none", ALL, None, 1, 0, 1, 2),
    ("จงใจพัง: ลองใหม่แล้วรับราคาลีกเก่า", "retry_old_league", (ONE_LEAGUE,), ONE_LEAGUE, 1, 0, 1, 1),
    ("จงใจพัง: ลองใหม่ทับการดึงที่ใหม่กว่า", "retry_over_newer", (NEWEST,), NEWEST, 1, 1, 1, 1),
    ("จงใจพัง: thread ดึงราคาย้ายลีกเอง", "worker_switches", (SETTINGS,), SETTINGS, 1, 1, 1),
    ("จงใจพัง: ย้ายลีกทับที่ผู้ใช้เลือก", "overwrite_choice", (CHOICE,), CHOICE, 1, 1, 1),
    ("จงใจพัง: ย้ายลีกแล้วไม่ซ่อนราคาเดิม", "keep_labels", (SHOWN,), SHOWN, 1, 1, 1),
    ("จงใจพัง: โชว์ผลสแกนที่ตกรอบแล้ว", "ignore_token", (SHOWN,), SHOWN, 1, 1, 1),
    ("จงใจพัง: เปลี่ยนลีกแล้วไม่ล้างราคา", "keep_prices", (ONE_LEAGUE,), ONE_LEAGUE, 1, 1, 1),
    ("จงใจพัง: รับผลดึงของลีกเก่า", "accept_old_league", (ONE_LEAGUE,), ONE_LEAGUE, 1, 1, 1),
    ("จงใจพัง: ผลดึงที่มาช้าทับของใหม่", "accept_late_fetch", (NEWEST,), NEWEST, 1, 1, 1),
    ("จงใจพัง: ใช้ราคาบนดิสก์ของลีกอื่น", "restore_any_league", (ONE_LEAGUE,), ONE_LEAGUE, 1, 1, 1),
]

STEPS = {
    "Restore": "thread ดึงราคา: restore() อ่านไฟล์ราคาแล้วใช้ถ้าเป็นของลีกที่ตั้งไว้",
    "SyncRead": "thread ดึงราคา: check_leagues อ่านลีกของ repo แล้วเช็คว่าจบหรือยัง",
    "SyncNotify": "thread ดึงราคา: ส่ง LeagueEnded แล้วจบ",
    "FetchBegin": "thread ดึงราคา: fetch() จำลีกและรับเลขลำดับ",
    "FetchEnd": "thread ดึงราคา: fetch() ได้คำตอบแล้วเผยแพร่ (หรือทิ้งผล)",
    "ExtraFetch": "auto-refresh หรือปุ่มดึงราคาใหม่ เริ่มดึงอีกรอบ",
    "RetryStart": "thread เบื้องหลัง: ถึงเวลาลองใหม่",
    "Recheck": "thread เบื้องหลัง: check_leagues เช็คลีกที่เคยเช็คพลาด",
    "RetryBegin": "thread เบื้องหลัง: retry จำลีกและหมวดที่พลาด",
    "RetryEnd": "thread เบื้องหลัง: retry เผยแพร่หรือทิ้งผล",
    "PressSettings": "ผู้ใช้กดปุ่ม Settings",
    "Relaunch": "ผู้ใช้เปิดโปรแกรมซ้ำ หน้า Settings จึงเปิดทันที",
    "SaveLeague": "ผู้ใช้เปลี่ยนลีกแล้วกดบันทึก (ส่ง Saved เข้าคิว)",
    "PressScan": "thread หลัก: กด F9 (toggle_scan)",
    "CopyItem": "thread หลัก: กด Ctrl+C บนไอเทม (price_copied)",
    "ScanRead": "thread สแกน: อ่านราคาทั้งชุดครั้งเดียว",
    "ScanPut": "thread สแกน: ส่ง Scanned เข้าคิว",
    "HandleMessage": "thread หลัก: หยิบข้อความแรกในคิว",
}

# state ที่โมเดลอธิบาย — ใครเขียนนอกฟังก์ชันในตาราง = โมเดลยังไม่รู้จัก.
# ทุก field เป็น private จึงเขียนได้เฉพาะจากสองไฟล์นี้
SHARED = {"league", "snapshot", "last_good", "started", "published", "view", "ticket"}
OWNERS = ("src/repository.rs", "src/app.rs")

ROW = re.compile(r"^\| `(src/[\w/]+\.rs)::([\w:]+)` \| (.*?) \| `(\w*)` \|$", re.M)
SYNC = re.compile(r"^(Sync commit: )`(\w+)`$", re.M)


# ---- โค้ดยังตรงกับตอนยืนยันล่าสุดไหม -------------------------------------------

# ลำดับสำคัญ: คอมเมนต์และข้อความต้องมาก่อน ปีกกาข้างในจะได้ไม่ถูกนับ; ' ตัวเดียวคือ lifetime
TOKEN = re.compile(r"""(?P<skip>\s+|//[^\n]*|/\*.*?\*/)
                     | b?r(?P<hash>\#*)".*?"(?P=hash) | b?"(?:\\.|[^"\\])*"
                     | b?'(?:\\(?:u\{\w+\}|x\w\w|.)|[^'\\])'
                     | \w+ | [-+*/%^&|]= | [=!<>]= | => | -> | :: | .""", re.X | re.S)

Token = tuple[str, int]  # (ข้อความ, บรรทัด)


def tokens(source: str) -> list[Token]:
    """token ของ Rust ไม่รวมคอมเมนต์และการเว้นวรรค."""
    found, line = [], 1
    for match in TOKEN.finditer(source):
        if match["skip"] is None:
            found.append((match[0], line))
        line += match[0].count("\n")
    return found


def end_of_block(code: list[Token], start: int) -> int:
    """ตำแหน่งถัดจากปีกกาปิดของบล็อกแรกหลัง `start`."""
    depth = 0
    for at in range(start, len(code)):
        depth += {"{": 1, "}": -1}.get(code[at][0], 0)
        if depth == 0 and code[at][0] == "}":
            return at + 1
    raise ValueError(f"ปีกกาไม่ครบ หลังบรรทัด {code[start][1]}")


def implemented_type(header: list[Token]) -> str:
    """ชื่อชนิดหลัง `impl` หรือหลัง `for` ไม่รวม generic."""
    names, depth = [], 0
    for text, _ in header:
        depth += {"<": 1, ">": -1}.get(text, 0)
        if depth == 0 and text.isidentifier() and text[0].isupper():
            names.append(text)
    return names[-1]


def functions(code: list[Token]) -> dict[str, tuple[int, int]]:
    """ชื่อเต็ม (Type::method หรือ function) -> ช่วงของ token. ชื่อซ้ำ = ตัวแรก (เทสต์อยู่ท้ายไฟล์)."""
    found: dict[str, tuple[int, int]] = {}
    owner, owner_end = "", 0
    for at, (text, _) in enumerate(code):
        if at >= owner_end:
            owner = ""
        if text == "impl" and not owner and code[at - 1][0] in ("}", ";", "]"):
            body = next(i for i in range(at, len(code)) if code[i][0] == "{")
            owner, owner_end = implemented_type(code[at + 1:body]) + "::", end_of_block(code, at)
        elif text == "fn" and code[at + 1][0].isidentifier():
            found.setdefault(owner + code[at + 1][0], (at, end_of_block(code, at)))
    return found


def fingerprint(code: list[Token]) -> str:
    return hashlib.sha256("\0".join(text for text, _ in code).encode()).hexdigest()[:12]


def check_code() -> tuple[list[str], dict[tuple[str, str], str]]:
    """คืน (สิ่งที่ต้องกลับไปดู, hash ปัจจุบันของทุกแถว)."""
    problems, now, covered = [], {}, {}
    for path, name, _, saved in ROW.findall(SKILL.read_text(encoding="utf-8")):
        code = tokens((REPO / path).read_text(encoding="utf-8"))
        span = functions(code).get(name)
        if span is None:
            problems.append(f"หาไม่เจอ: {path}::{name} (เปลี่ยนชื่อหรือลบไปแล้ว?)")
            continue
        now[path, name] = fingerprint(code[slice(*span)])
        covered.setdefault(path, []).append(span)
        if now[path, name] != saved:
            problems.append(f"เปลี่ยนไปจากตอนยืนยัน: {path}:{code[span[0]][1]} {name}")
    if not now:
        problems.append("อ่านตารางใน SKILL.md ไม่ได้")

    for path in OWNERS:
        code = tokens((REPO / path).read_text(encoding="utf-8"))
        for at in range(1, len(code) - 1):
            (before, _), (name, line), (after, _) = code[at - 1:at + 2]
            writes = before == "." and (name in SHARED and after in ("=", "+=") or name == "set_league")
            if writes and not any(start <= at < end for start, end in covered.get(path, [])):
                problems.append(f"มีคนเขียน .{name} นอกฟังก์ชันที่โมเดลรู้จัก: {path}:{line}")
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


def input_hash(model: bytes) -> str:
    """โมเดล, RUNS กับ config ในไฟล์นี้, และรุ่นของ TLC. ไม่มีโค้ด Rust เพราะ TLC ไม่ได้อ่าน."""
    return hashlib.sha256(model + Path(__file__).read_bytes() + TLC_SHA256.encode()).hexdigest()

def passes() -> dict[str, str]:
    """input_hash -> วันเวลาที่ผ่านครบ."""
    lines = PASSED.read_text(encoding="utf-8").splitlines() if PASSED.exists() else []
    return dict(line.split(" ", 1) for line in lines)

def remember(inputs: str, passed: bool) -> None:
    """ผ่าน = จำไว้, ไม่ผ่าน = ลบผลเก่าของข้อมูลเข้าชุดนี้."""
    known = passes()
    known.pop(inputs, None)
    if passed:
        known[inputs] = time.strftime("%Y-%m-%d %H:%M")
    PASSED.write_text("".join(f"{key} {when}\n" for key, when in known.items()), encoding="utf-8")

def run_tlc(jar: Path, model: bytes, work: Path, mutant: str, properties, saves, extra, shows, retry=0) -> str:
    # TLC แตกไฟล์โมดูลมาตรฐานลง tmpdir ด้วยชื่อเดิมเสมอ ถ้าใช้โฟลเดอร์ร่วมกัน รอบที่รันพร้อมกันจะเขียนทับกันจนอ่านไม่ได้
    work.mkdir()
    workers = ", ".join(str(i + 1) for i in range(1 + saves + extra + retry))  # พอให้ทุกการดึงมี thread ของตัวเอง
    config = ["SPECIFICATION Spec", "CHECK_DEADLOCK FALSE", "CONSTANTS", "  None = None",
              '  Ended = "Ended"', '  Current = "Current"', '  Other = "Other"',
              '  Types = {"Currency", "Runes"}', f"  Workers = {{{workers}}}",
              f"  MaxSaves = {saves}", f"  MaxExtra = {extra}", f"  MaxShows = {shows}", f"  MaxRetry = {retry}",
              f'  Mutant = "{mutant}"']
    config += [("PROPERTY " if p == NEWEST else "INVARIANT ") + p for p in properties]
    (work / "run.cfg").write_text("\n".join(config) + "\n", encoding="utf-8")
    (work / MODEL.name).write_bytes(model)
    # worker เดียวเมื่อคาดว่าจะพัง: ได้ลำดับที่สั้นที่สุด และเหมือนเดิมทุกครั้ง
    threads, memory = ("2", "-Xmx1500m") if mutant == "none" else ("1", "-Xmx512m")
    result = subprocess.run(
        ["java", memory, "-XX:+UseSerialGC", "-Dfile.encoding=UTF-8", f"-Djava.io.tmpdir={work}", "-jar", str(jar),
         "-workers", threads, "-config", "run.cfg", MODEL.name],
        cwd=work, capture_output=True, text=True, encoding="utf-8", errors="replace",
        creationflags=getattr(subprocess, "BELOW_NORMAL_PRIORITY_CLASS", 0))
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
    parser.add_argument("--force", action="store_true", help="รัน TLC ใหม่ แม้ข้อมูลเข้าไม่เปลี่ยน")
    args = parser.parse_args()

    problems, now = check_code()
    if args.sync:
        return sync(now)
    if problems:
        print("DRIFT: โค้ดเปลี่ยนไปหลังยืนยันโมเดล — ผล TLC ข้างล่างอาจไม่ใช่เรื่องของโค้ดนี้แล้ว")
        print(*(f"  - {p}" for p in problems), sep="\n")
    else:
        print("ok    โค้ดตรงกับตอนยืนยันโมเดล")

    model = MODEL.read_bytes()  # อ่านครั้งเดียว: ไฟล์อาจถูกแก้ระหว่างรัน แต่ผลที่จำไว้ต้องเป็นของโมเดลชุดที่ตรวจจริง
    inputs = input_hash(model)
    if not args.force and (when := passes().get(inputs)):
        print(f"ok    ไม่ได้รัน TLC รอบนี้: โมเดลกับสคริปต์เหมือนรอบที่ผ่านครบ {len(RUNS)} ข้อเมื่อ {when} (รันใหม่: --force)")
        return 1 if problems else 0

    if shutil.which("java") is None:
        sys.exit("ไม่มี Java ใน PATH (ต้องใช้ 11 ขึ้นไป) — ยังไม่ได้ตรวจโมเดล")
    jar, failed = tlc_jar(), False

    def timed(number: int) -> tuple[str, float]:
        began, (_, mutant, properties, _, *bounds) = time.monotonic(), RUNS[number]
        return run_tlc(jar, model, Path(temp) / str(number), mutant, properties, *bounds), time.monotonic() - began

    # ใช้ CPU ไม่เกินราวหนึ่งในสาม: ผู้ใช้ทำงานบนเครื่องเดียวกัน
    with (tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp,
          ThreadPoolExecutor(max(1, (os.cpu_count() or 1) // 5)) as pool):
        for (title, mutant, _, expected, *_), (output, seconds) in zip(RUNS, pool.map(timed, range(len(RUNS)))):
            got = verdict(output)
            states = re.findall(r"([\d,]+) distinct states found", output)
            result = "ผ่าน" if got is None else f"พัง {got}"
            print(f"{'ok   ' if got == expected else 'FAIL '} {title}: {result}"
                  f"  ({states[-1] if states else '?'} states, {seconds:.0f}s)", flush=True)
            if got != expected:
                failed = True
                print(f"      คาดว่า: {'ผ่าน' if expected is None else 'พัง ' + expected}")
                if got == "โมเดลรันไม่ได้":
                    print(output[-2000:])
            if got not in (None, "โมเดลรันไม่ได้") and mutant == "none":
                tell(output)
    remember(inputs, not failed)
    return 1 if problems or failed else 0


if __name__ == "__main__":
    sys.exit(main())
