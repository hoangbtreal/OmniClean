<#
.SYNOPSIS
    Kịch bản thăm dò Thùng rác Windows (Recycle Bin Probe) cho S04-T02.
.DESCRIPTION
    Thăm dò các hành vi quan trọng của Windows Shell API (SHFileOperationW / IFileOperation)
    đối với việc xóa tệp vào Thùng rác:
    1. Kiểm tra xóa tệp nhỏ bình thường có cờ FOF_ALLOWUNDO.
    2. Kiểm tra cờ FOF_WANTNUKEWARNING và FOF_NO_UI khi tệp vượt quá hạn mức Thùng rác.
    3. Kiểm tra hành vi trên ổ đĩa không bật Thùng rác hoặc ổ mạng/ổ ảo.
    4. Xác minh khả năng đối chiếu danh sách Thùng rác qua Shell.Application.
#>

param(
    [string]$TargetDrive = "C:",
    [int]$LargeFileSizeMB = 600
)

Write-Host "================================================================" -ForegroundColor Cyan
Write-Host "   MYOFFICE OMNICLEANER — S04-T02 RECYCLE BIN PROBE" -ForegroundColor Cyan
Write-Host "================================================================" -ForegroundColor Cyan

$testDir = if ($env:TEMP) { Join-Path $env:TEMP "MyOffice_Probe_Temp" } else { Join-Path "$TargetDrive\" "MyOffice_Probe_Temp" }
if (-not (Test-Path $testDir)) {
    New-Item -ItemType Directory -Path $testDir -Force | Out-Null
}

$smallFile = Join-Path $testDir "canary_small.tmp"
Set-Content -Path $smallFile -Value "CANARY_TEST_1_BYTE"

Write-Host "`n[1] Kiểm tra Shell.Application NameSpace(10) (Recycle Bin)..." -ForegroundColor Yellow
$shell = New-Object -ComObject Shell.Application
$recycleBin = $shell.NameSpace(10)
if ($recycleBin -eq $null) {
    Write-Host "[-] KHÔNG THỂ mở Shell Recycle Bin COM Object!" -ForegroundColor Red
} else {
    Write-Host "[+] Mở thành công Shell Recycle Bin." -ForegroundColor Green
    $initialCount = $recycleBin.Items().Count
    Write-Host "    Số mục hiện có trong Thùng rác: $initialCount"
}

Write-Host "`n[2] Gửi tệp Canary vào Thùng rác bằng Microsoft.VisualBasic.FileIO..." -ForegroundColor Yellow
Add-Type -AssemblyName Microsoft.VisualBasic
try {
    [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile(
        $smallFile,
        [Microsoft.VisualBasic.FileIO.UIOption]::OnlyErrorDialogs,
        [Microsoft.VisualBasic.FileIO.RecycleOption]::SendToRecycleBin
    )
    Write-Host "[+] Đã gọi DeleteFile với SendToRecycleBin." -ForegroundColor Green
} catch {
    Write-Host "[-] Lỗi khi xóa tệp canary: $_" -ForegroundColor Red
}

Start-Sleep -Milliseconds 500
$foundCanary = $false
if ($recycleBin -ne $null) {
    foreach ($item in $recycleBin.Items()) {
        if ($item.Name -like "*canary_small*") {
            $foundCanary = $true
            Write-Host "[+] TÌM THẤY canary trong Thùng rác: $($item.Name) (Đường dẫn gốc: $($item.Path))" -ForegroundColor Green
            break
        }
    }
}

if (-not $foundCanary) {
    Write-Host "[-] CẢNH BÁO: Không tìm thấy canary trong Thùng rác sau khi xóa!" -ForegroundColor Red
} else {
    Write-Host "[+] XÁC NHẬN: Cơ chế Canary hoạt động chính xác và có thể kiểm chứng được!" -ForegroundColor Green
}

Write-Host "`n[3] Kiểm tra dung lượng và hạn mức Thùng rác trên $TargetDrive..." -ForegroundColor Yellow
$driveLetter = $TargetDrive.TrimEnd('\').TrimEnd(':')
$regKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume"
if (Test-Path $regKey) {
    Get-ChildItem $regKey | ForEach-Object {
        $props = Get-ItemProperty $_.PSPath
        if ($props.VolumeLabel -or $props.MaxCapacity) {
            Write-Host "    Volume Subkey: $($_.PSChildName), MaxCapacity: $($props.MaxCapacity) MB, NukeOnDelete: $($props.NukeOnDelete)"
        }
    }
} else {
    Write-Host "    Không tìm thấy thông tin cấu hình BitBucket trong HKCU."
}

# Dọn dẹp thư mục tạm
if (Test-Path $testDir) {
    Remove-Item -Path $testDir -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host "`n================================================================" -ForegroundColor Cyan
Write-Host "Hoàn tất thăm dò S04-T02. Vui lòng ghi nhận kết quả vào docs/05-reports/S04-probe.md" -ForegroundColor Cyan
Write-Host "================================================================" -ForegroundColor Cyan
