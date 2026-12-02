@echo off
title Khoi dong Omniclean
taskkill /F /IM Omniclean.exe /T >nul 2>&1
taskkill /F /IM myoffice.exe /T >nul 2>&1
ping 127.0.0.1 -n 2 >nul

if exist "%~dp0Omniclean.exe" (
    start "" "%~dp0Omniclean.exe"
) else (
    echo Khong tim thay Omniclean.exe. Hay chay build_omniclean.ps1 truoc!
    pause
)
