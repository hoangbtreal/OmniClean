# tools/probe/probe_volumes.ps1
# Tham do moi truong O dia, So Serial va Index phuc vu S05b-T02
# 100% Chi doc, khong lam thay doi bat ky tap tin hay registry nao tren he thong.

$ErrorActionPreference = "Continue"

Write-Host "==========================================================" -ForegroundColor Cyan
Write-Host "     MYOFFICE S05b PROBE: VOLUMES, SERIALS & INDEX (T02)   " -ForegroundColor Cyan
Write-Host "==========================================================" -ForegroundColor Cyan

# 1. P/Invoke Win32 API GetDriveTypeW va GetVolumeInformationW
$pinvokeCode = @"
using System;
using System.Text;
using System.Runtime.InteropServices;

public class Win32VolumeProbe {
    public const uint DRIVE_UNKNOWN     = 0;
    public const uint DRIVE_NO_ROOT_DIR = 1;
    public const uint DRIVE_REMOVABLE  = 2;
    public const uint DRIVE_FIXED      = 3;
    public const uint DRIVE_REMOTE     = 4;
    public const uint DRIVE_CDROM      = 5;
    public const uint DRIVE_RAMDISK    = 6;

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Auto)]
    public static extern uint GetDriveType(string lpRootPathName);

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Auto)]
    public static extern bool GetVolumeInformation(
        string lpRootPathName,
        StringBuilder lpVolumeNameBuffer,
        int nVolumeNameSize,
        out uint lpVolumeSerialNumber,
        out uint lpMaximumComponentLength,
        out uint lpFileSystemFlags,
        StringBuilder lpFileSystemNameBuffer,
        int nFileSystemNameSize
    );
}
"@

try {
    Add-Type -TypeDefinition $pinvokeCode
} catch {
    # Type da duoc add trong session
}

# 2. Xac dinh thu muc AppData MyOffice
$appData = [System.Environment]::GetFolderPath([System.Environment+SpecialFolder]::LocalApplicationData)
$myOfficeDataDir = Join-Path $appData "MyOffice"
Write-Host "[*] Thu muc AppData MyOffice: $myOfficeDataDir" -ForegroundColor Yellow

$probeResult = [ordered]@{
    timestamp = (Get-Date).ToString("o")
    machine_label = "pc-chinh"
    os = (Get-CimInstance Win32_OperatingSystem).Caption
    volumes = @()
    summary = [ordered]@{
        total_drives = 0
        fixed_drives = 0
        removable_drives = 0
        remote_drives = 0
        indexed_drives = 0
    }
}

# 3. Quet tat ca cac o dia logic A..Z
$drives = Get-PSDrive -PSProvider FileSystem | Sort-Object Name

foreach ($d in $drives) {
    $driveLetter = $d.Name.ToUpper()
    $volumeKey = "${driveLetter}:"
    $rootPath = "${volumeKey}\"

    $driveTypeInt = [Win32VolumeProbe]::GetDriveType($rootPath)
    $driveTypeName = switch ($driveTypeInt) {
        2 { "removable" }
        3 { "fixed" }
        4 { "remote" }
        5 { "cdrom" }
        6 { "ramdisk" }
        default { "unknown" }
    }

    $volNameBuf = New-Object System.Text.StringBuilder 260
    $fsNameBuf = New-Object System.Text.StringBuilder 260
    $serial = [uint32]0
    $maxLen = [uint32]0
    $flags = [uint32]0

    $success = [Win32VolumeProbe]::GetVolumeInformation(
        $rootPath,
        $volNameBuf,
        260,
        [ref]$serial,
        [ref]$maxLen,
        [ref]$flags,
        $fsNameBuf,
        260
    )

    $serialHex = ("{0:X8}" -f $serial)
    $serialFormatted = if ($serialHex.Length -eq 8) {
        $serialHex.Substring(0, 4) + "-" + $serialHex.Substring(4, 4)
    } else {
        $serialHex
    }

    $volLabel = $volNameBuf.ToString()
    $fsName = $fsNameBuf.ToString()

    $totalBytes = 0
    $freeBytes = 0
    try {
        $diskInfo = Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='$volumeKey'" -ErrorAction SilentlyContinue
        if ($diskInfo) {
            $totalBytes = [int64]$diskInfo.Size
            $freeBytes = [int64]$diskInfo.FreeSpace
        }
    } catch {
        # Bo qua loi CIM
    }

    # Kiem tra index SQLite vol_<id>.db
    $indexDbFound = $false
    $indexDbPath = $null
    $indexFileCount = 0

    if (Test-Path $myOfficeDataDir) {
        $possibleDb = Get-ChildItem -Path $myOfficeDataDir -Filter "*.db" -File -ErrorAction SilentlyContinue | Where-Object {
            $_.Name -like "vol_*$driveLetter*.db" -or $_.Name -like "*$driveLetter*.db"
        }
        if ($possibleDb) {
            $indexDbFound = $true
            $indexDbPath = $possibleDb[0].FullName
        }
    }

    $volRecord = [ordered]@{
        volume_key = $volumeKey
        root_path = $rootPath
        drive_type_raw = $driveTypeInt
        drive_type = $driveTypeName
        label = $volLabel
        file_system = $fsName
        serial_raw = $serial
        serial_hex = $serialFormatted
        total_gb = [math]::Round($totalBytes / 1GB, 3)
        free_gb = [math]::Round($freeBytes / 1GB, 3)
        index_db_exists = $indexDbFound
        index_db_path = $indexDbPath
    }

    $probeResult.volumes += $volRecord
    $probeResult.summary.total_drives++

    if ($driveTypeName -eq "fixed") { $probeResult.summary.fixed_drives++ }
    elseif ($driveTypeName -eq "removable") { $probeResult.summary.removable_drives++ }
    elseif ($driveTypeName -eq "remote") { $probeResult.summary.remote_drives++ }

    if ($indexDbFound) { $probeResult.summary.indexed_drives++ }

    Write-Host "  -> O $volumeKey [$driveTypeName] FS=$fsName Serial=$serialFormatted DungLuong=$([math]::Round($totalBytes / 1GB, 1))GB (Trong $([math]::Round($freeBytes / 1GB, 1))GB) - Index: $(if ($indexDbFound) { 'CO' } else { 'CHUA' })" -ForegroundColor Green
}

# 4. Xuat JSON bao cao
$outDir = Join-Path $PSScriptRoot "..\..\docs\05-reports"
if (-not (Test-Path $outDir)) {
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
}

$jsonPath = Join-Path $outDir "S05b-probe.json"
$probeResult | ConvertTo-Json -Depth 5 | Set-Content -Path $jsonPath -Encoding UTF8
Write-Host "[+] Da xuat bao cao JSON: $jsonPath" -ForegroundColor Cyan

# 5. Xuat Markdown bao cao
$mdPath = Join-Path $outDir "S05b-pc-chinh.md"
$mdContent = @"
# Báo Cáo Thăm Dò Khảo Sát Ổ Đĩa — S05b-T02 (pc-chinh)

- **Ngày thăm dò:** $(Get-Date -Format "yyyy-MM-dd HH:mm:ss")
- **Hệ điều hành:** $($probeResult.os)
- **Tổng số ổ đĩa:** $($probeResult.summary.total_drives) (Cố định: $($probeResult.summary.fixed_drives), Rời: $($probeResult.summary.removable_drives), Mạng: $($probeResult.summary.remote_drives))

## Danh sách Ổ đĩa Chi tiết

| Ổ | Loại ổ | Nhãn | Hệ thống tệp | Số Serial | Dung lượng | Còn trống | Index SQLite |
|---|---|---|---|---|---|---|---|
"@

foreach ($v in $probeResult.volumes) {
    $mdContent += "`n| **$($v.volume_key)** | $($v.drive_type) | $($v.label) | $($v.file_system) | `$($v.serial_hex)` | $($v.total_gb) GB | $($v.free_gb) GB | $(if ($v.index_db_exists) { 'Đã có' } else { 'Chưa có' }) |"
}

$mdContent += @"

## Đánh Giá Cho Bước S05b (Quét Tệp Trùng Xuyên Ổ)

1. **Các ổ đĩa hợp lệ cho quét xuyên ổ:**
   - Các ổ có loại `fixed` (cố định) và định dạng NTFS/ReFS được hỗ trợ đầy đủ.
   - Ổ rời `removable` bị cô lập trừ khi người dùng bật tường minh cờ `include_removable = true`.
   - Ổ mạng `remote` bị từ chối triệt để theo rào chắn an toàn (E-DUPX-001).
2. **Đối chiếu số Serial:**
   - Từng ổ ghi nhận số serial duy nhất để xác thực kép trước khi lập kế hoạch dọn dẹp và thực thi (E-DUPX-002).
"@

$mdContent | Set-Content -Path $mdPath -Encoding UTF8
Write-Host "[+] Da xuat bao cao Markdown: $mdPath" -ForegroundColor Cyan
Write-Host "==========================================================" -ForegroundColor Cyan
Write-Host "HOAN TAT THAM DO O DIA S05b-T02!" -ForegroundColor Green
Write-Host "==========================================================" -ForegroundColor Cyan
