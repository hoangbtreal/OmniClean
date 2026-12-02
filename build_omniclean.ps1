$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

Write-Host "[1/4] Dong tien trinh cu (tranh loi khoa file)..."
Stop-Process -Name "Omniclean", "Omniclean_Release", "MyOffice", "myoffice", "elevated-helper" -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 600

Write-Host "[2/4] Build Frontend (tsc + vite build)..."
npm run build
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "[3/4] Build Release Rust (myoffice + elevated-helper)..."
cargo build --release -p myoffice --features tauri/custom-protocol
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo build --release -p elevated-helper
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "[4/4] Hop nhat ve ban duy nhat: Omniclean.exe..."
Copy-Item -Path ".\target\release\myoffice.exe" -Destination ".\Omniclean.exe" -Force
Copy-Item -Path ".\target\release\elevated-helper.exe" -Destination ".\elevated-helper.exe" -Force

# Don sach moi ban .exe trung/cu neu co
Remove-Item -Path ".\Omniclean_Release.exe", ".\MyOffice.exe", ".\Run_MyOffice.bat" -Force -ErrorAction SilentlyContinue

Write-Host "HOAN TAT: Chi con 1 ban duy nhat -> $PSScriptRoot\Omniclean.exe"
Get-Item ".\Omniclean.exe", ".\elevated-helper.exe" | Select-Object Name, Length, LastWriteTime
