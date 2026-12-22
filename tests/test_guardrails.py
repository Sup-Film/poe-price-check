"""กฎของโปรเจกต์ที่บังคับด้วยเทสต์ (เดิมเป็นข้อความใน CLAUDE.md).

ถ้าเทสต์ในไฟล์นี้พัง อ่านข้อความ error แล้วแก้ "โค้ด" ให้เข้ากฎ — อย่าแก้กฎให้ผ่าน
เว้นแต่ผู้ใช้อนุมัติให้เปลี่ยนกฎนั้นเอง. ทุกเทสต์ออฟไลน์: ไม่ยิงเน็ต ไม่จับจอ ไม่สร้างหน้าต่าง.
"""

import ast
import os
import queue
import re
import sys
import unittest
from types import SimpleNamespace
from unittest import mock

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)

from poe_price import app, capture, overlay  # noqa: E402
from poe_price.client import ALL_TYPES  # noqa: E402
from poe_price.config import AppConfig  # noqa: E402
from poe_price.icons import ICON_HOSTS  # noqa: E402
from poe_price.leagues import DEFAULT_LEAGUE  # noqa: E402

CORE = {"models", "normalizer", "client", "leagues", "matcher", "repository"}
NETWORK_MODULES = {"client.py", "trade.py", "icons.py"}
NETWORK_HOSTS = {"poe.ninja", "www.pathofexile.com", "assets.poe.ninja", "web.poecdn.com"}
# ลิงก์ที่โปรแกรมไม่ได้ดึงข้อมูล: ใส่ใน User-Agent และเปิดเบราว์เซอร์เมื่อผู้ใช้คลิกเอง
LINK_HOSTS = {"github.com", "www.youtube.com"}
FORBIDDEN_NAMES = {
    # ส่งปุ่ม/เมาส์เข้าเกม
    "SendInput", "keybd_event", "mouse_event", "SendMessageW", "PostMessageW", "SetCursorPos",
    # หน่วยความจำเกม / inject / hook
    "ReadProcessMemory", "WriteProcessMemory", "OpenProcess", "CreateRemoteThread",
    "SetWindowsHookExW", "SetWindowsHookExA",
    # เขียน clipboard
    "SetClipboardData", "OpenClipboard", "EmptyClipboard", "clipboard_append", "clipboard_clear",
    # รันโปรแกรม/โค้ดอื่น
    "ShellExecuteW", "startfile", "popen", "eval", "exec",
}


def _read(*parts: str) -> str:
    with open(os.path.join(ROOT, *parts), encoding="utf-8") as f:
        return f.read()


def _sources() -> dict[str, ast.Module]:
    """{path สัมพัทธ์ใน poe_price/: AST} ของทุกไฟล์."""
    trees = {}
    base = os.path.join(ROOT, "poe_price")
    for folder, _, files in os.walk(base):
        for name in files:
            if name.endswith(".py"):
                path = os.path.join(folder, name)
                rel = os.path.relpath(path, base).replace(os.sep, "/")
                trees[rel] = ast.parse(_read(path))
    return trees


SOURCES = _sources()


def _imports(tree: ast.Module):
    """(ระดับ relative, ชื่อโมดูลเต็ม) ของทุก import ในไฟล์ รวมที่อยู่ในฟังก์ชัน."""
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            for alias in node.names:
                yield 0, alias.name
        elif isinstance(node, ast.ImportFrom):
            if node.module:
                yield node.level, node.module
            else:
                for alias in node.names:
                    yield node.level, alias.name


def _strings(tree: ast.Module):
    """ค่าคงที่ string ทั้งหมด ยกเว้น docstring."""
    docstrings = set()
    for node in ast.walk(tree):
        if isinstance(node, (ast.Module, ast.ClassDef, ast.FunctionDef, ast.AsyncFunctionDef)):
            first = node.body[0] if node.body else None
            if isinstance(first, ast.Expr) and isinstance(first.value, ast.Constant):
                docstrings.add(first.value)
    for node in ast.walk(tree):
        if isinstance(node, ast.Constant) and isinstance(node.value, str) and node not in docstrings:
            yield node.value


class TestDependencies(unittest.TestCase):
    def test_price_core_is_pure_stdlib(self):
        for name in sorted(CORE):
            for level, module in _imports(SOURCES[f"{name}.py"]):
                top = module.split(".")[0]
                ok = top in CORE if level else (top in sys.stdlib_module_names
                                                and top not in {"ctypes", "tkinter"})
                self.assertTrue(ok, f"ชั้น price core ({name}.py) ห้าม import '{module}' — ใช้ได้แค่ "
                                    "stdlib ล้วนและโมดูล core ด้วยกัน. ย้ายโค้ดที่ต้องใช้ไปชั้น Windows")

    def test_only_third_party_is_winrt(self):
        for path, tree in SOURCES.items():
            for level, module in _imports(tree):
                top = module.split(".")[0]
                if level == 0:
                    self.assertTrue(top in sys.stdlib_module_names or top == "winrt",
                                    f"{path} import '{module}': third-party ที่อนุญาตมีแค่ winrt-*")
        for line in _read("requirements.txt").splitlines():
            line = line.strip()
            if line and not line.startswith("#"):
                self.assertTrue(line.startswith("winrt-"),
                                f"requirements.txt: '{line}' — third-party ที่อนุญาตมีแค่ winrt-*")


class TestBuild(unittest.TestCase):
    @staticmethod
    def _pyinstaller_args(*parts: str) -> list[str]:
        text = _read(*parts)
        start = text.index("-m PyInstaller")
        end = text.index("run.py", start) + len("run.py") if "run.py" in text[start:] else len(text)
        return text[start:end].replace("^", " ").split()

    def test_every_build_uses_run_py_and_collects_winrt(self):
        for parts in (("build.bat",), ("build-onedir.bat",), (".github", "workflows", "release.yml")):
            args = self._pyinstaller_args(*parts)
            name = "/".join(parts)
            self.assertEqual(args[-1], "run.py",
                             f"{name}: ต้อง build จาก run.py (build จาก app.py ทำให้ relative import พัง)")
            self.assertIn("--collect-all winrt", " ".join(args),
                          f"{name}: ขาด --collect-all winrt แล้ว OCR ใน .exe จะพังเงียบ ๆ")

    def test_release_workflow_matches_onedir_script(self):
        self.assertEqual(
            self._pyinstaller_args("build-onedir.bat"),
            self._pyinstaller_args(".github", "workflows", "release.yml"),
            "flag ของ PyInstaller ใน build-onedir.bat กับ release.yml ต้องตรงกัน — แก้ทั้งสองที่")


class TestWindowsLayer(unittest.TestCase):
    def test_dpi_aware_before_tk_is_created(self):
        order = []
        with mock.patch.object(capture, "set_dpi_aware", lambda: order.append("dpi")), \
                mock.patch.object(app, "Overlay", lambda **kw: order.append("tk")):
            app.App(AppConfig())
        self.assertEqual(order, ["dpi", "tk"],
                         "ต้องเรียก set_dpi_aware() ก่อนสร้าง Tk ไม่งั้นพิกัดเพี้ยนบนจอที่ scale")

    def test_only_ui_modules_import_tkinter(self):
        for path, tree in SOURCES.items():
            if path in {"app.py", "overlay.py", "settings.py"}:
                continue
            tops = {module.split(".")[0] for level, module in _imports(tree) if not level}
            self.assertNotIn("tkinter", tops,
                             f"{path}: Tk อยู่ main thread เท่านั้น — worker ส่งผลกลับผ่าน queue")

    def test_overlay_is_click_through_and_never_activates(self):
        user32 = mock.MagicMock()
        user32.GetWindowLongW.return_value = 0
        with mock.patch.object(overlay, "_user32", user32), \
                mock.patch.object(overlay, "tk", mock.MagicMock()), \
                mock.patch.object(overlay.Overlay, "_load_icons", lambda self, target: {}):
            overlay.Overlay()
        style = user32.SetWindowLongW.call_args.args[2]
        self.assertTrue(style & 0x00000020, "ขาด WS_EX_TRANSPARENT: overlay จะบังคลิกเข้าเกม (SECURITY.md)")
        self.assertTrue(style & 0x08000000, "ขาด WS_EX_NOACTIVATE: overlay จะแย่งโฟกัสจากเกม (SECURITY.md)")


class TestThreading(unittest.TestCase):
    """method ของ App ที่รันบน background thread ห้ามแตะ Tk หรือเซฟ config."""

    @staticmethod
    def _self_attr(node) -> str | None:
        if isinstance(node, ast.Attribute) and isinstance(node.value, ast.Name) and node.value.id == "self":
            return node.attr
        return None

    def test_worker_methods_only_talk_through_queue(self):
        tree = SOURCES["app.py"]
        cls = next(n for n in tree.body if isinstance(n, ast.ClassDef) and n.name == "App")
        methods = {n.name: n for n in cls.body if isinstance(n, ast.FunctionDef)}
        roots = []
        for node in ast.walk(tree):
            if not isinstance(node, ast.Call):
                continue
            func = node.func.attr if isinstance(node.func, ast.Attribute) else getattr(node.func, "id", "")
            if func in {"Thread", "Timer"}:
                targets = [k.value for k in node.keywords if k.arg in {"target", "function"}]
            elif func in {"on_update", "submit"}:
                targets = node.args[:1]
            else:
                continue
            for target in targets:
                name = self._self_attr(target)
                self.assertIn(name, methods,
                              f"app.py:{node.lineno}: งาน background ต้องเป็น method ของ App "
                              "(self.xxx) เพื่อให้เทสต์นี้ตรวจได้")
                roots.append(name)
        self.assertTrue(roots, "ไม่เจอ worker thread ใน app.py — อัปเดตเทสต์นี้ให้ตรงกับโค้ด")

        seen = set()
        while roots:
            name = roots.pop()
            if name in seen:
                continue
            seen.add(name)
            for node in ast.walk(methods[name]):
                if self._self_attr(node) in methods:
                    roots.append(node.attr)
                if not isinstance(node, ast.Attribute):
                    continue
                touches_tk = self._self_attr(node) == "overlay"
                saves_config = node.attr == "save" and self._self_attr(node.value) == "config"
                self.assertFalse(
                    touches_tk or saves_config,
                    f"app.py:{node.lineno}: {name}() รันบน background thread — ห้ามแตะ Tk/overlay "
                    "หรือ config.save(). ให้ self.queue.put(...) แล้วทำใน _poll()")

    def test_workers_always_post_a_final_message(self):
        """exception ที่หลุดจาก thread ทำให้บรรทัดสถานะค้าง (บั๊ก v0.1.8)."""
        boom = mock.Mock(side_effect=RuntimeError("boom"))
        worker = app.App.__new__(app.App)
        worker.config = AppConfig()
        worker.repo = SimpleNamespace(league=DEFAULT_LEAGUE, item_count=0, snapshot=None,
                                      start_auto_refresh=boom, fetch=boom, price=boom)
        worker.queue = queue.Queue()
        worker._engine = SimpleNamespace(recognize=boom)
        worker._icon_store = None
        worker._trade = SimpleNamespace(price_unique=boom)
        item = SimpleNamespace(name="x", base_type="y", corrupted=False)
        with mock.patch("poe_price.client.fetch_league_index", boom), \
                mock.patch.object(capture, "capture_screen", boom), \
                mock.patch("poe_price.icon_scan.icon_index", boom), \
                mock.patch("builtins.print"):
            for expected, run in (
                ("status", worker._initial_fetch),
                ("status", worker._refetch),
                ("status", worker._scan_once),
                ("status", worker._icon_scan_once),
                ("trade", lambda: worker._trade_worker(1, item, None)),
            ):
                run()
                self.assertEqual(worker.queue.get_nowait()[0], expected,
                                 "worker ต้องโพสต์ผลสุดท้ายเสมอ แม้ network/ภาพหน้าจอพัง")


class TestLeagueAndCategories(unittest.TestCase):
    def test_default_league_is_written_once(self):
        found = [path for path, tree in SOURCES.items() if DEFAULT_LEAGUE in _strings(tree)]
        self.assertEqual(found, ["leagues.py"],
                         "ชื่อลีกเริ่มต้นมีที่เดียว — import leagues.DEFAULT_LEAGUE แทนการพิมพ์ซ้ำ")

    def test_generic_name_categories_stay_excluded(self):
        self.assertNotIn(
            "PrecursorTablets", ALL_TYPES,
            "PrecursorTablets ชื่อเป็นแค่ฐาน ('Expedition Tablet') ทำให้ prefix match ป้าย UI "
            "'Expedition' ผิด — ห้ามเพิ่มจนกว่าจะแก้ matcher ให้ไม่ชน")


class TestSecurityPosture(unittest.TestCase):
    """สัญญาใน SECURITY.md: อ่านหน้าจออย่างเดียว."""

    def test_network_only_in_approved_modules(self):
        for path, tree in SOURCES.items():
            for level, module in _imports(tree):
                if level:
                    continue
                self.assertNotIn(module.split(".")[0], {"socket", "subprocess", "ftplib", "smtplib"},
                                 f"{path}: import '{module}' ขัดกับ SECURITY.md")
                if module in {"urllib.request", "http.client"}:
                    self.assertIn(path, NETWORK_MODULES,
                                  f"{path}: โค้ดเน็ตเวิร์กอยู่ได้แค่ใน {sorted(NETWORK_MODULES)}")

    def test_only_approved_hosts(self):
        self.assertEqual(ICON_HOSTS, {"assets.poe.ninja", "web.poecdn.com"},
                         "เพิ่ม host ต้องให้ผู้ใช้อนุมัติก่อน และอัปเดต SECURITY.md")
        for path, tree in SOURCES.items():
            for value in _strings(tree):
                self.assertNotIn("http://", value, f"{path}: ใช้ HTTPS เท่านั้น")
                for host in re.findall(r"https://([A-Za-z0-9.-]+)", value):
                    self.assertIn(host, NETWORK_HOSTS | LINK_HOSTS,
                                  f"{path}: host ใหม่ '{host}' — ต้องให้ผู้ใช้อนุมัติก่อน "
                                  "และอัปเดต SECURITY.md")

    def test_no_input_injection_memory_access_clipboard_write_or_code_execution(self):
        for path, tree in SOURCES.items():
            for node in ast.walk(tree):
                if isinstance(node, ast.Attribute):
                    name = node.attr
                    if name == "system" and getattr(node.value, "id", "") == "os":
                        name = "popen"
                elif isinstance(node, ast.Name):
                    name = node.id
                else:
                    continue
                self.assertNotIn(name, FORBIDDEN_NAMES,
                                 f"{path}:{node.lineno}: '{name}' ขัดกับ SECURITY.md (อ่านหน้าจออย่างเดียว: "
                                 "ไม่ส่งปุ่มเข้าเกม ไม่แตะหน่วยความจำ ไม่เขียน clipboard ไม่รันโค้ดอื่น)")

    def test_trade_lookup_is_opt_in_and_anonymous(self):
        self.assertFalse(AppConfig().trade_enabled, "ถามราคาเทรด GGG ต้องปิดเป็นค่าเริ่มต้น")
        for path, tree in SOURCES.items():
            for value in _strings(tree):
                self.assertNotRegex(value, r"(?i)^cookie$|POESESSID=",
                                    f"{path}: ห้ามส่ง cookie/POESESSID/ข้อมูลบัญชี")


if __name__ == "__main__":
    unittest.main()
