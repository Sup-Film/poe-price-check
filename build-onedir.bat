@echo off
REM ===== Build แบบ onedir + zip (โดน antivirus เตือนน้อยกว่า --onefile มาก) =====
REM ได้ผลลัพธ์เป็น dist\PoE-Price-Check.zip -> แจก zip นี้
REM ผู้ใช้แตก zip แล้วเปิด "PoE Price Check.exe" ข้างในโฟลเดอร์
setlocal
REM ยึดโฟลเดอร์ของสคริปต์เสมอ — กันลบ dist ของที่อื่นเมื่อรันจากโฟลเดอร์อื่น
cd /d "%~dp0" || goto fail

REM ลบผลรอบก่อนทิ้งก่อน — ถ้า build พัง จะได้ไม่มีไฟล์เก่าค้างให้เข้าใจว่าเป็นของใหม่
if exist "dist\PoE Price Check" rmdir /s /q "dist\PoE Price Check"
if exist "dist\PoE-Price-Check.zip" del /f /q "dist\PoE-Price-Check.zip"
if exist "dist\PoE-Price-Check.zip.sha256.txt" del /f /q "dist\PoE-Price-Check.zip.sha256.txt"
if exist "dist\PoE Price Check" goto fail
if exist "dist\PoE-Price-Check.zip" goto fail
if exist "dist\PoE-Price-Check.zip.sha256.txt" goto fail

echo [1/3] ตรวจ/ติดตั้ง PyInstaller ...
py -m pip install --quiet -r requirements-build.txt || goto fail

echo [2/3] กำลัง build (onedir) ...
py -m PyInstaller --noconfirm --onedir --windowed --name "PoE Price Check" ^
  --add-data "img;img" ^
  --collect-all winrt ^
  --collect-submodules poe_price ^
  run.py || goto fail

REM ไฟล์ Settings = โปรแกรมเดียวกัน ต่างแค่ชื่อ (app.py ดูจากชื่อไฟล์แล้วเปิดหน้าตั้งค่าให้)
copy /Y "dist\PoE Price Check\PoE Price Check.exe" "dist\PoE Price Check\Settings - PoE Price Check.exe" >nul || goto fail

echo [3/3] zip โฟลเดอร์ + สร้าง SHA256 ...
powershell -NoProfile -Command "$ErrorActionPreference='Stop'; Compress-Archive -Path 'dist\PoE Price Check' -DestinationPath 'dist\PoE-Price-Check.zip' -Force" || goto fail_zip
powershell -NoProfile -Command "$ErrorActionPreference='Stop'; (Get-FileHash 'dist\PoE-Price-Check.zip' -Algorithm SHA256).Hash" > "dist\PoE-Price-Check.zip.sha256.txt" || goto fail_zip

echo.
echo เสร็จแล้ว!
echo   ไฟล์แจก : dist\PoE-Price-Check.zip   (แตกแล้วเปิด exe ข้างใน)
echo   SHA256  : dist\PoE-Price-Check.zip.sha256.txt
echo (onedir โดน antivirus เตือนน้อยกว่า onefile)
pause
exit /b 0

:fail_zip
REM zip หรือ hash ไม่ครบ ห้ามเหลือไว้ให้เอาไปแจก
if exist "dist\PoE-Price-Check.zip" del /f /q "dist\PoE-Price-Check.zip"
if exist "dist\PoE-Price-Check.zip.sha256.txt" del /f /q "dist\PoE-Price-Check.zip.sha256.txt"

:fail
echo.
echo ผิดพลาด: build ไม่สำเร็จ ไม่มีไฟล์แจก — ดูข้อความด้านบน
echo (ถ้าลบไฟล์เก่าไม่ได้ ให้ปิดโปรแกรมที่เปิดอยู่ แล้วลองใหม่)
pause
exit /b 1
