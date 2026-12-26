@echo off
REM ===== Build ชุดแจก: dist\PoE-Price-Check.zip (มี .exe สองไฟล์) + SHA256 =====
REM ต้องมี Rust (rustup.rs) และ Visual Studio Build Tools แบบ C++ แล้ว. ดับเบิลคลิกรันได้เลย.
setlocal
REM ยึดโฟลเดอร์ของสคริปต์เสมอ — กันลบ dist ของที่อื่นเมื่อรันจากโฟลเดอร์อื่น
cd /d "%~dp0" || goto fail
set "APP=dist\PoE Price Check"
set "ZIP=dist\PoE-Price-Check.zip"
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%~dp0target"
set "EXE=%CARGO_TARGET_DIR%\release\poe-price-check.exe"
REM ตัวแจกไม่คอมไพล์แบบ incremental ที่ .cargo\config.toml เปิดไว้ให้งานพัฒนา
set "CARGO_INCREMENTAL=0"
REM ไม่ให้ชื่อบัญชี Windows ของคน build ติดไปในไฟล์ที่แจก (path ของไลบรารีในข้อความ error).
REM ใช้ --config เพราะรวมกับ rustflags ใน .cargo\config.toml ส่วนตัวแปร RUSTFLAGS จะทับ crt-static ทิ้ง
set "HIDE_USER=target.x86_64-pc-windows-msvc.rustflags=['--remap-path-prefix=%USERPROFILE%=~']"
REM ค่าที่ติดมาจาก PowerShell 7 ทำให้ Windows PowerShell หา Get-FileHash ไม่เจอ
set "PSModulePath="

REM ลบผลรอบก่อนทิ้งก่อน — ถ้า build พัง จะได้ไม่มีไฟล์เก่าค้างให้เข้าใจว่าเป็นของใหม่
if exist "%APP%" rmdir /s /q "%APP%"
if exist "%ZIP%" del /f /q "%ZIP%"
if exist "%ZIP%.sha256.txt" del /f /q "%ZIP%.sha256.txt"
if exist "%APP%" goto fail
if exist "%ZIP%" goto fail
if exist "%ZIP%.sha256.txt" goto fail

echo [1/2] กำลัง build (ครั้งแรกใช้เวลาสักครู่) ...
cargo build --release --locked --bin poe-price-check --config "%HIDE_USER%" || goto fail
mkdir "%APP%" || goto fail
copy /Y "%EXE%" "%APP%\PoE Price Check.exe" >nul || goto fail
REM ไฟล์ Settings = โปรแกรมเดียวกัน ต่างแค่ชื่อ (main.rs ดูจากชื่อไฟล์แล้วเปิดหน้าตั้งค่าให้)
copy /Y "%EXE%" "%APP%\Settings - PoE Price Check.exe" >nul || goto fail

REM Apache-2.0 กำหนดให้แนบสัญญาอนุญาตของโมเดลอ่านไทยไปกับไฟล์ที่แจก
copy /Y "models\thai-ocr\LICENSE.txt" "%APP%\LICENSE - OpenThai OCR.txt" >nul || goto fail

echo [2/2] zip โฟลเดอร์ + สร้าง SHA256 ...
powershell -NoProfile -Command "$ErrorActionPreference='Stop'; Compress-Archive -Path '%APP%' -DestinationPath '%ZIP%' -Force" || goto fail_zip
powershell -NoProfile -Command "$ErrorActionPreference='Stop'; (Get-FileHash '%ZIP%' -Algorithm SHA256).Hash" > "%ZIP%.sha256.txt" || goto fail_zip

echo.
echo เสร็จแล้ว!
echo   ไฟล์แจก : %ZIP%   (แตกแล้วเปิด exe ข้างใน)
echo   SHA256  : %ZIP%.sha256.txt
pause
exit /b 0

:fail_zip
REM zip หรือ hash ไม่ครบ ห้ามเหลือไว้ให้เอาไปแจก
if exist "%ZIP%" del /f /q "%ZIP%"
if exist "%ZIP%.sha256.txt" del /f /q "%ZIP%.sha256.txt"

:fail
echo.
echo ผิดพลาด: build ไม่สำเร็จ ไม่มีไฟล์แจก — ดูข้อความด้านบน
echo (ถ้าลบไฟล์เก่าไม่ได้ ให้ปิดโปรแกรมที่เปิดอยู่ แล้วลองใหม่)
pause
exit /b 1
