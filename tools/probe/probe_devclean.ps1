# tools/probe/probe_devclean.ps1
# Script thăm dò S06-T02: Đo thời gian chạy git status và git ls-files với GIT_OPTIONAL_LOCKS=0,
# và xác minh tính toàn vẹn của .git/index (không bị thay đổi).

$ErrorActionPreference = "Continue"

Write-Host "=== THĂM DÒ S06-T02: HIỆU NĂNG VÀ AN TOÀN GIT TRÊN MÁY THẬT ===" -ForegroundColor Cyan

$targetRepo = "D:\SEMAS"
if (-not (Test-Path "$targetRepo\.git")) {
    $targetRepo = (Get-Location).Path
}

Write-Host "Repo mục tiêu: $targetRepo"

$env:GIT_OPTIONAL_LOCKS = "0"

# 1. Băm SHA256 của .git/index trước khi chạy
$gitIndexPath = Join-Path $targetRepo ".git\index"
$hashBefore = ""
if (Test-Path $gitIndexPath) {
    $hashBefore = (Get-FileHash -Path $gitIndexPath -Algorithm SHA256).Hash
    Write-Host "SHA256 của .git/index trước: $hashBefore" -ForegroundColor Green
} else {
    Write-Host "Không tìm thấy .git/index trực tiếp (có thể bare repo hoặc submodule)" -ForegroundColor Yellow
}

# 2. Đo thời gian chạy git status --porcelain
Push-Location $targetRepo
try {
    $swStatus = [System.Diagnostics.Stopwatch]::StartNew()
    $statusOutput = & git status --porcelain 2>&1
    $swStatus.Stop()
    Write-Host "Thời gian chạy 'git status --porcelain': $($swStatus.ElapsedMilliseconds) ms" -ForegroundColor Cyan
    Write-Host "Số dòng thay đổi phát hiện: $($statusOutput.Count)"

    # 3. Đo thời gian chạy git ls-files trên thư mục con
    $swLs = [System.Diagnostics.Stopwatch]::StartNew()
    $lsOutput = & git ls-files target myoffice/target 2>&1
    $swLs.Stop()
    Write-Host "Thời gian chạy 'git ls-files target': $($swLs.ElapsedMilliseconds) ms" -ForegroundColor Cyan
    Write-Host "Số tệp tracked trong target: $($lsOutput.Count)"
} finally {
    Pop-Location
}

# 4. Băm SHA256 của .git/index sau khi chạy
if (Test-Path $gitIndexPath) {
    $hashAfter = (Get-FileHash -Path $gitIndexPath -Algorithm SHA256).Hash
    Write-Host "SHA256 của .git/index sau:   $hashAfter" -ForegroundColor Green
    if ($hashBefore -eq $hashAfter) {
        Write-Host "✅ XÁC NHẬN: .git/index hoàn toàn KHÔNG THAY ĐỔI (Hash khớp 100%)" -ForegroundColor Green
    } else {
        Write-Host "⚠️ CẢNH BÁO: .git/index đã bị thay đổi!" -ForegroundColor Red
    }
}

Write-Host "=== KẾT THÚC THĂM DÒ T02 ===" -ForegroundColor Cyan
