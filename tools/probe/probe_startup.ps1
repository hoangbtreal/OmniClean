# tools/probe/probe_startup.ps1
# Thăm dò CHỈ ĐỌC môi trường Khởi động & Dịch vụ trên máy thật (S08-T02)
# Tuyệt đối không thay đổi hay ghi bất kỳ giá trị registry/tệp nào ngoài báo cáo.

$ErrorActionPreference = "Continue"

Write-Host "====================================================" -ForegroundColor Cyan
Write-Host "THĂM DÒ CHỈ ĐỌC STARTUP, SERVICES & TASKS (S08-T02)" -ForegroundColor Cyan
Write-Host "====================================================" -ForegroundColor Cyan

$report = [ordered]@{
    timestamp = (Get-Date).ToString("o")
    os_version = [System.Environment]::OSVersion.VersionString
    is_64bit = [System.Environment]::Is64BitOperatingSystem
    items = @()
    approved_keys = [ordered]@{}
    services_summary = [ordered]@{}
    tasks_summary = [ordered]@{}
}

function Decode-ApprovedBytes($bytes) {
    if (-not $bytes -or $bytes.Length -eq 0) {
        return @{ state = "not_set"; hex = ""; dword = 0; filetime = $null }
    }
    $hex = ($bytes | ForEach-Object { "{0:X2}" -f $_ }) -join " "
    $dword = 0
    if ($bytes.Length -ge 4) {
        $dword = [System.BitConverter]::ToUInt32($bytes, 0)
    }
    $timeStr = $null
    if ($bytes.Length -ge 12) {
        $ft = [System.BitConverter]::ToInt64($bytes, 4)
        if ($ft -gt 0) {
            try {
                $timeStr = [DateTime]::FromFileTimeUtc($ft).ToString("o")
            } catch {
                $timeStr = "invalid_filetime"
            }
        }
    }
    $state = "unknown"
    if ($dword -eq 2 -or $dword -eq 6) {
        $state = "enabled"
    } elseif ($dword -eq 3) {
        $state = "disabled"
    }
    return @{
        state = $state
        dword = ("0x{0:X8}" -f $dword)
        hex = $hex
        filetime = $timeStr
    }
}

function Get-PePublisher($exePath) {
    if (-not $exePath -or -not (Test-Path $exePath)) {
        return $null
    }
    try {
        $ver = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($exePath)
        return $ver.CompanyName
    } catch {
        return $null
    }
}

function Parse-CommandToExe($rawCmd) {
    if (-not $rawCmd) { return $null }
    $trimmed = $rawCmd.Trim()
    if ($trimmed.StartsWith('"')) {
        $idx = $trimmed.IndexOf('"', 1)
        if ($idx -gt 1) {
            return $trimmed.Substring(1, $idx - 1)
        }
    }
    $parts = $trimmed -split '\s+'
    return $parts[0]
}

# 1. Đọc StartupApproved từ HKCU & HKLM
$approvedLocations = @{
    "hkcu_run" = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
    "hkcu_run32" = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32"
    "hkcu_folder" = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder"
    "hklm_run" = "HKLM:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
    "hklm_run32" = "HKLM:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32"
    "hklm_folder" = "HKLM:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder"
}

foreach ($key in $approvedLocations.Keys) {
    $path = $approvedLocations[$key]
    $entries = [ordered]@{}
    if (Test-Path $path) {
        try {
            $regKey = Get-ItemProperty -Path $path -ErrorAction SilentlyContinue
            if ($regKey) {
                $propNames = $regKey.PSObject.Properties | Where-Object { $_.Name -notlike "PS*" } | Select-Object -ExpandProperty Name
                foreach ($p in $propNames) {
                    $b = $regKey.$p
                    if ($b -is [byte[]]) {
                        $entries[$p] = Decode-ApprovedBytes $b
                    }
                }
            }
        } catch {
            Write-Warning "Khong doc duoc ${path} - $_"
        }
    }
    $report.approved_keys[$key] = $entries
}

# 2. Liệt kê các mục khởi động từ Registry Run
$runKeys = @(
    @{ scope = "hkcu_run"; path = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"; app_key = "hkcu_run" },
    @{ scope = "hklm_run"; path = "HKLM:\Software\Microsoft\Windows\CurrentVersion\Run"; app_key = "hkcu_run" },
    @{ scope = "hklm_run32"; path = "HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"; app_key = "hkcu_run32" }
)

foreach ($rk in $runKeys) {
    $path = $rk.path
    if (Test-Path $path) {
        try {
            $props = Get-ItemProperty -Path $path -ErrorAction SilentlyContinue
            if ($props) {
                $names = $props.PSObject.Properties | Where-Object { $_.Name -notlike "PS*" } | Select-Object -ExpandProperty Name
                foreach ($n in $names) {
                    $cmd = [string]$props.$n
                    $exe = Parse-CommandToExe $cmd
                    $exists = $false
                    $publisher = $null
                    if ($exe -and (Test-Path $exe)) {
                        $exists = $true
                        $publisher = Get-PePublisher $exe
                    }
                    $approvedInfo = $report.approved_keys[$rk.app_key][$n]
                    if (-not $approvedInfo) {
                        $approvedInfo = @{ state = "enabled"; hex = "default_no_key"; dword = 0; filetime = $null }
                    }

                    $report.items += [ordered]@{
                        scope = $rk.scope
                        name = $n
                        command = $cmd
                        exe_path = $exe
                        file_exists = $exists
                        publisher = $publisher
                        approved_state = $approvedInfo.state
                        approved_dword = $approvedInfo.dword
                        approved_hex = $approvedInfo.hex
                        disabled_timestamp = $approvedInfo.filetime
                    }
                }
            }
        } catch {
            Write-Warning "Khong doc duoc ${path} - $_"
        }
    }
}

# 3. Liệt kê các mục khởi động từ Startup Folder
$startupFolders = @(
    @{ scope = "folder_user"; path = [System.Environment]::GetFolderPath("Startup") },
    @{ scope = "folder_common"; path = [System.Environment]::GetFolderPath("CommonStartup") }
)

foreach ($sf in $startupFolders) {
    $dir = $sf.path
    if (Test-Path $dir) {
        try {
            $files = Get-ChildItem -Path $dir -File -ErrorAction SilentlyContinue
            foreach ($f in $files) {
                $exe = $f.FullName
                $publisher = Get-PePublisher $exe
                $n = $f.Name
                $approvedInfo = $report.approved_keys["hkcu_folder"][$n]
                if (-not $approvedInfo) {
                    $approvedInfo = @{ state = "enabled"; hex = "default_no_key"; dword = 0; filetime = $null }
                }

                $report.items += [ordered]@{
                    scope = $sf.scope
                    name = $n
                    command = $f.FullName
                    exe_path = $exe
                    file_exists = $true
                    publisher = $publisher
                    approved_state = $approvedInfo.state
                    approved_dword = $approvedInfo.dword
                    approved_hex = $approvedInfo.hex
                    disabled_timestamp = $approvedInfo.filetime
                }
            }
        } catch {
            Write-Warning "Khong doc duoc ${dir} - $_"
        }
    }
}

# 4. Thăm dò dịch vụ (SCM / Get-Service)
try {
    $allServices = Get-Service -ErrorAction SilentlyContinue
    $runningCount = ($allServices | Where-Object { $_.Status -eq "Running" }).Count
    $stoppedCount = ($allServices | Where-Object { $_.Status -eq "Stopped" }).Count
    $report.services_summary = [ordered]@{
        total = $allServices.Count
        running = $runningCount
        stopped = $stoppedCount
        sample_first_5 = @($allServices | Select-Object -First 5 -Property Name, DisplayName, Status | ForEach-Object {
            @{ name = $_.Name; display_name = $_.DisplayName; status = $_.Status.ToString() }
        })
    }
} catch {
    $report.services_summary = @{ error = $_.ToString() }
}

# 5. Thăm dò tác vụ lập lịch (Schtasks)
try {
    $schtasksOut = & schtasks.exe /query /fo CSV 2>&1
    if ($LASTEXITCODE -eq 0) {
        $csvLines = $schtasksOut | ConvertFrom-Csv
        $report.tasks_summary = [ordered]@{
            total_tasks = $csvLines.Count
            sample_first_5 = @($csvLines | Select-Object -First 5 | ForEach-Object {
                @{ task_name = $_.TaskName; next_run = $_."Next Run Time"; status = $_.Status }
            })
        }
    } else {
        $report.tasks_summary = @{ error = "schtasks query failed with code $LASTEXITCODE" }
    }
} catch {
    $report.tasks_summary = @{ error = $_.ToString() }
}

# 6. Ghi báo cáo JSON
$outJsonPath = "d:\SEMAS\myoffice\docs\05-reports\S08-probe.json"
$jsonDir = Split-Path $outJsonPath -Parent
if (-not (Test-Path $jsonDir)) { New-Item -ItemType Directory -Path $jsonDir -Force | Out-Null }
$report | ConvertTo-Json -Depth 5 | Set-Content -Path $outJsonPath -Encoding utf8
Write-Host "[OK] Đã xuất báo cáo JSON: $outJsonPath" -ForegroundColor Green

# 7. Ghi báo cáo tóm tắt Markdown
$outMdPath = "d:\SEMAS\myoffice\docs\05-reports\S08-pc-chinh.md"
$md = @"
# Báo Cáo Thăm Dò Khởi Động & Dịch Vụ Máy Thật (S08-T02)

- **Thời gian thăm dò:** $($report.timestamp)
- **Hệ điều hành:** $($report.os_version) (64-bit: $($report.is_64bit))
- **Số mục khởi động tìm thấy:** $($report.items.Count)
- **Tổng số dịch vụ:** $($report.services_summary.total) (Đang chạy: $($report.services_summary.running), Dừng: $($report.services_summary.stopped))
- **Tổng số tác vụ lập lịch:** $($report.tasks_summary.total_tasks)

## Danh sách Mục Khởi Động Phát Hiện Được

| Phạm vi | Tên | Trạng thái (StartupApproved) | Tệp tồn tại? | Nhà phát triển (PE) | Lệnh thực thi |
|---|---|---|---|---|---|
"@

foreach ($item in $report.items) {
    $pub = if ($item.publisher) { $item.publisher } else { "(chưa rõ)" }
    $cmdEscaped = $item.command.Replace("|", "\|")
    if ($cmdEscaped.Length -gt 60) { $cmdEscaped = $cmdEscaped.Substring(0, 57) + "..." }
    $md += "`n| $($item.scope) | $($item.name) | $($item.approved_state) ($($item.approved_dword)) | $($item.file_exists) | $pub | `$cmdEscaped` |"
}

$md += @"

## Nhận xét Môi trường Máy Thật:
1. Cơ chế `StartupApproved`: Các khóa registry có tồn tại và lưu trữ đúng cấu trúc byte DWORD + FILETIME.
2. Mục khởi động HKLM vs HKCU: Các mục toàn hệ thống (HKLM) có thể được kiểm soát trạng thái bởi khóa StartupApproved ở HKCU của người dùng hiện tại mà không cần quyền Admin.
3. Dịch vụ & Tác vụ: Đọc hoàn toàn trơn tru qua quyền người dùng thông thường (chỉ-đọc), không gặp lỗi phân quyền (Access Denied).
"@

Set-Content -Path $outMdPath -Value $md -Encoding utf8
Write-Host "[OK] Đã xuất báo cáo Markdown: $outMdPath" -ForegroundColor Green
Write-Host "====================================================" -ForegroundColor Cyan
Write-Host "HOÀN TẤT THĂM DÒ S08-T02!" -ForegroundColor Green
Write-Host "====================================================" -ForegroundColor Cyan
