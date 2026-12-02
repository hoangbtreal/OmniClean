@echo off
title OmniCleaner Bootloader
echo ====================================================
echo     KICH HOAT HE THONG DO HOA OMNICLEANER (TAURI V2)
echo ====================================================

echo [1/4] Dang giai phong cac tien trinh zombie chay ngam...
taskkill /f /im omnicleaner.exe 2>nul

echo [2/4] Dang nap bien moi truong Target-Dir...
set CARGO_TARGET_DIR=D:\cargo_omnicleaner_build

echo [3/4] Dang kich hoat may chu Vite Frontend ngam...
rem Ch?y pnpm dev ??c l?p ? lu?ng n?n
start /b pnpm dev

echo [4/4] Dong bo hang doi: Doi may chu thong cong mang (3 giay)...
timeout /t 3 /nobreak >nul

echo ?? Khoi chay cua so ung duong native Tauri V2...
cd src-tauri
npx tauri dev --no-watch

pause
