@echo off
REM ===== Build PoE Price Helper เป็นไฟล์ .exe เดียว (portable) =====
REM ต้องมี Python + ติดตั้ง requirements แล้ว. รันไฟล์นี้ดับเบิลคลิกได้เลย.
setlocal
REM ยึดโฟลเดอร์ของสคริปต์เสมอ — กันลบ dist ของที่อื่นเมื่อรันจากโฟลเดอร์อื่น
cd /d "%~dp0" || goto fail

REM ลบผลรอบก่อนทิ้งก่อน — ถ้า build พัง จะได้ไม่มีไฟล์เก่าค้างให้เข้าใจว่าเป็นของใหม่
if exist "dist\PoE Price Check.exe" del /f /q "dist\PoE Price Check.exe"
if exist "dist\PoE Price Check.exe" goto fail

echo [1/2] ตรวจ/ติดตั้ง PyInstaller ...
py -m pip install --quiet -r requirements-build.txt || goto fail

echo [2/2] กำลัง build (ใช้เวลาสักครู่) ...
py -m PyInstaller --noconfirm --onefile --windowed --name "PoE Price Check" ^
  --add-data "img;img" ^
  --collect-all winrt ^
  --collect-submodules poe_price ^
  run.py || goto fail

echo.
echo เสร็จแล้ว! ไฟล์อยู่ที่  "dist\PoE Price Check.exe"
echo (แจกไฟล์เดียวนี้ได้เลย ดับเบิลคลิกเปิดใช้งาน ไม่มีหน้าต่าง cmd)
pause
exit /b 0

:fail
echo.
echo ผิดพลาด: build ไม่สำเร็จ — ดูข้อความด้านบน
echo (ถ้าลบไฟล์เก่าไม่ได้ ให้ปิดโปรแกรมที่เปิดอยู่ แล้วลองใหม่)
pause
exit /b 1
