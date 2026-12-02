<#
.SYNOPSIS
    Baseline benchmark runner for MyOffice OmniCleaner (Spec S00).
.DESCRIPTION
    Launches MyOffice with MYOFFICE_BENCH=1 and MYOFFICE_BENCH_LOG inside -OutDir,
    samples the full process tree (app + child msedgewebview2) and C: physical disk
    via CIM every -SampleMs ms, and outputs bench-result.json conforming to schema v1.
#>
[CmdletBinding()]
param(
    [ValidateSet("A", "B", "C", "D", "E", "all")]
    [string]$Scenario = "all",

    [string]$MachineLabel = "",

    [string]$OutDir = "bench-out",

    [ValidateSet("cold", "warm", "unknown")]
    [string]$CacheState = "unknown",

    [string]$AppPath = "",

    [int]$SampleMs = 500,

    [int]$TimeoutMin = 30,

    [int]$Runs = 0,

    [switch]$SelfCheck
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

# Exit codes per Spec S00 Section 6:
# 0 = success, 2 = precondition failed, 3 = timeout, 4 = missing required log markers

function Write-Utf8NoBom {
    param([string]$Path, [string]$Text)
    $enc = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($Path, $Text, $enc)
}

function Exit-WithError {
    param([int]$Code, [string]$Message)
    [Console]::Error.WriteLine("LOI ($Code): $Message")
    exit $Code
}

function Get-UnixSeconds {
    return [int64][System.DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
}

function Get-UnixMs {
    return [int64][System.DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
}

function Test-IsAdministrator {
    try {
        $id = [Security.Principal.WindowsIdentity]::GetCurrent()
        $principal = New-Object Security.Principal.WindowsPrincipal($id)
        return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    } catch {
        return $false
    }
}

function Resolve-AppBinary {
    param([string]$RequestedPath)
    if (-not [string]::IsNullOrWhiteSpace($RequestedPath)) {
        if (Test-Path -LiteralPath $RequestedPath) {
            return (Resolve-Path -LiteralPath $RequestedPath).Path
        }
        return $null
    }

    $repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
    $candidates = @(
        (Join-Path $repoRoot "target\release\myoffice.exe"),
        (Join-Path $repoRoot "src-tauri\target\release\myoffice.exe"),
        (Join-Path $repoRoot "MyOffice.exe")
    )
    foreach ($cand in $candidates) {
        if (Test-Path -LiteralPath $cand) {
            return $cand
        }
    }
    return $null
}

function Get-SanitizedAppMetadata {
    $repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
    $name = "MyOffice"
    $version = "1.0.0"
    $confPath = Join-Path $repoRoot "src-tauri\tauri.conf.json"
    if (Test-Path -LiteralPath $confPath) {
        try {
            $conf = Get-Content -LiteralPath $confPath -Raw | ConvertFrom-Json
            if ($conf.productName) { $name = [string]$conf.productName }
            if ($conf.version) { $version = [string]$conf.version }
        } catch {}
    }

    $gitCommit = "unknown"
    try {
        $sha = & git -C $repoRoot rev-parse --short HEAD 2>$null
        if ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($sha)) {
            $gitCommit = $sha.Trim()
        }
    } catch {}

    return [ordered]@{
        name       = $name
        version    = $version
        git_commit = $gitCommit
    }
}

function Get-MachineSnapshot {
    $os = Get-CimInstance Win32_OperatingSystem
    $cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
    $cs = Get-CimInstance Win32_ComputerSystem
    $ld = Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='C:'"

    $diskIndex = -1
    $diskType = "unknown"
    try {
        $parts = Get-CimAssociatedInstance -InputObject $ld -ResultClassName Win32_DiskPartition
        foreach ($pt in $parts) {
            $drives = Get-CimAssociatedInstance -InputObject $pt -ResultClassName Win32_DiskDrive
            foreach ($d in $drives) {
                $diskIndex = [int]$d.Index
                break
            }
            if ($diskIndex -ge 0) { break }
        }
    } catch {}

    if ($diskIndex -ge 0) {
        try {
            $msft = Get-CimInstance -Namespace root/Microsoft/Windows/Storage -ClassName MSFT_PhysicalDisk |
                Where-Object { [int]$_.DeviceId -eq $diskIndex } |
                Select-Object -First 1
            if ($msft) {
                if ([int]$msft.BusType -eq 17) {
                    $diskType = "nvme"
                } elseif ([int]$msft.MediaType -eq 4) {
                    $diskType = "ssd"
                } elseif ([int]$msft.MediaType -eq 3) {
                    $diskType = "hdd"
                }
            }
        } catch {}
    }

    $powerPlan = "unknown"
    try {
        $pCfg = (& powercfg /getactivescheme 2>$null) -join " "
        if ($pCfg -match "\(([^)]+)\)") {
            $powerPlan = $Matches[1].Trim()
        }
    } catch {}

    $avState = "unknown"
    try {
        $mp = Get-MpComputerStatus -ErrorAction Stop
        if ($null -ne $mp.RealTimeProtectionEnabled) {
            $avState = if ($mp.RealTimeProtectionEnabled) { "on" } else { "off" }
        }
    } catch {}

    $volTotalGb = [math]::Round(([double]$ld.Size) / 1GB, 2)
    $volUsedGb = [math]::Round(([double]($ld.Size - $ld.FreeSpace)) / 1GB, 2)
    $ramTotalMb = [math]::Round(([double]$cs.TotalPhysicalMemory) / 1MB, 1)

    $info = [ordered]@{
        os_version         = ("{0} ({1})" -f $os.Caption.Trim(), $os.Version.Trim())
        cpu_model          = $cpu.Name.Trim()
        cpu_cores_physical = [int]$cpu.NumberOfCores
        cpu_cores_logical  = [int]$cpu.NumberOfLogicalProcessors
        ram_total_mb       = [double]$ramTotalMb
        disk_type          = $diskType
        fs                 = [string]$ld.FileSystem
        volume_total_gb    = [double]$volTotalGb
        volume_used_gb     = [double]$volUsedGb
        power_plan         = $powerPlan
        av_realtime        = $avState
    }

    return [pscustomobject]@{
        Metadata         = $info
        PhysicalDiskIdx  = $diskIndex
        LogicalCores     = [int]$cpu.NumberOfLogicalProcessors
    }
}

function Get-AppProcessTreeIds {
    param([int]$RootPid)
    $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name
    $tree = New-Object 'System.Collections.Generic.HashSet[int]'
    [void]$tree.Add($RootPid)

    $changed = $true
    while ($changed) {
        $changed = $false
        foreach ($pr in $all) {
            $pidVal = [int]$pr.ProcessId
            $ppidVal = [int]$pr.ParentProcessId
            if ($tree.Contains($ppidVal) -and -not $tree.Contains($pidVal)) {
                [void]$tree.Add($pidVal)
                $changed = $true
            }
        }
    }

    $hasWebView = $false
    foreach ($pr in $all) {
        if ($tree.Contains([int]$pr.ProcessId) -and ($pr.Name -like "*msedgewebview2*")) {
            $hasWebView = $true
            break
        }
    }

    # Fallback per Spec S00 Section 7 & T02 probe: only query CommandLine if WebView2 is outside process tree
    if (-not $hasWebView) {
        $webviews = Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" -Property ProcessId, CommandLine
        foreach ($pr in $webviews) {
            if ($pr.CommandLine -and (($pr.CommandLine -match "com\.semas\.myoffice") -or ($pr.CommandLine -match "\\MyOffice\\EBWebView"))) {
                [void]$tree.Add([int]$pr.ProcessId)
            }
        }
    }

    return $tree
}

function Read-PhysicalDiskPerf {
    param([int]$DiskIndex)
    if ($DiskIndex -ge 0) {
        $rows = Get-CimInstance Win32_PerfFormattedData_PerfDisk_PhysicalDisk -Filter ("Name LIKE '{0} %' OR Name='{0}'" -f $DiskIndex)
        foreach ($row in $rows) {
            return $row
        }
    } else {
        $rows = Get-CimInstance Win32_PerfFormattedData_PerfDisk_PhysicalDisk
        foreach ($row in $rows) {
            if (([string]$row.Name) -match "(^|\s)C:") {
                return $row
            }
        }
    }
    return $null
}

function Read-NewLogEvents {
    param(
        [string]$LogPath,
        [int]$StartLine
    )
    $events = New-Object 'System.Collections.Generic.List[object]'
    if (-not (Test-Path -LiteralPath $LogPath)) {
        return [pscustomobject]@{ Events = $events; NextLine = $StartLine }
    }
    $lines = Get-Content -LiteralPath $LogPath -Encoding UTF8 -ErrorAction SilentlyContinue
    if ($null -eq $lines) {
        return [pscustomobject]@{ Events = $events; NextLine = $StartLine }
    }
    $arr = @($lines)
    for ($i = $StartLine; $i -lt $arr.Count; $i++) {
        $raw = $arr[$i]
        if ([string]::IsNullOrWhiteSpace($raw)) { continue }
        try {
            $parsed = $raw | ConvertFrom-Json
            if ($null -ne $parsed) {
                $events.Add($parsed)
            }
        } catch {}
    }
    return [pscustomobject]@{ Events = $events; NextLine = $arr.Count }
}

function Get-ScenarioStats {
    param(
        [object[]]$RunsForScenario,
        [string]$ScenarioName
    )
    $okRuns = @($RunsForScenario | Where-Object { $_.status -eq "ok" })
    $metricKeys = New-Object 'System.Collections.Generic.List[string]'
    if ($ScenarioName -in @("A", "B", "C", "F")) {
        $metricKeys.Add("t_first_feedback_ms")
        $metricKeys.Add("t_scan_total_ms")
    } elseif ($ScenarioName -eq "D") {
        $metricKeys.Add("t_treemap_ready_ms")
    }
    foreach ($commonKey in @(
        "ram_private_peak_mb_total",
        "ram_working_set_peak_mb_total",
        "cpu_avg_pct",
        "cpu_peak_pct",
        "disk_read_mb_total",
        "disk_active_pct_avg",
        "disk_reads_per_sec_peak"
    )) {
        $metricKeys.Add($commonKey)
    }

    $medMap = [ordered]@{}
    $minMap = [ordered]@{}
    $maxMap = [ordered]@{}

    if ($okRuns.Count -gt 0) {
        foreach ($k in $metricKeys) {
            $vals = New-Object 'System.Collections.Generic.List[double]'
            foreach ($r in $okRuns) {
                if ($r.Contains($k) -and $null -ne $r[$k]) {
                    $vals.Add([double]$r[$k])
                }
            }
            if ($vals.Count -gt 0) {
                $sorted = @($vals | Sort-Object)
                $cnt = $sorted.Count
                $minVal = $sorted[0]
                $maxVal = $sorted[$cnt - 1]
                if ($cnt % 2 -eq 1) {
                    $medVal = $sorted[[int][math]::Floor($cnt / 2)]
                } else {
                    $medVal = ($sorted[($cnt / 2) - 1] + $sorted[$cnt / 2]) / 2.0
                }
                $minMap[$k] = [math]::Round($minVal, 2)
                $maxMap[$k] = [math]::Round($maxVal, 2)
                $medMap[$k] = [math]::Round($medVal, 2)
            }
        }
    }

    return [ordered]@{
        runs_total = [int]$RunsForScenario.Count
        runs_ok    = [int]$okRuns.Count
        median     = $medMap
        min        = $minMap
        max        = $maxMap
    }
}

function Invoke-SampledRun {
    param(
        [string]$ScenarioName,
        [int]$RunIndex,
        [string]$RunCacheState,
        [System.Diagnostics.Process]$AppProcess,
        [string]$LogPath,
        [int]$StartLine,
        [int]$PhysicalDiskIdx,
        [int]$LogicalCores,
        [int]$SampleIntervalMs,
        [int]$TimeoutMinutes,
        [int]$IdleSeconds = 0
    )

    Write-Host ""
    Write-Host ("=== Kich ban {0} - Lan {1} (cache={2}) ===" -f $ScenarioName, $RunIndex, $RunCacheState) -ForegroundColor Cyan
    switch ($ScenarioName) {
        "A" { Write-Host "Huong dan: Trong app MyOffice, chon tab 'OmniCleaner' -> 'Cay Thu Muc' va bam 'Quet Cay Thu Muc C:\' bay gio." -ForegroundColor Yellow }
        "B" { Write-Host "Huong dan: Khong dong app! Bam lai 'Quet Cay Thu Muc C:\' ngay trong phien hien tai." -ForegroundColor Yellow }
        "C" { Write-Host "Huong dan: App vua khoi dong lai. Chon 'OmniCleaner' -> 'Cay Thu Muc' va bam 'Quet Cay Thu Muc C:\' bay gio." -ForegroundColor Yellow }
        "D" { Write-Host "Huong dan: Bam 'Quet Cay Thu Muc C:\' va cho Treemap ve xong khung dau." -ForegroundColor Yellow }
        "E" { Write-Host ("Huong dan: KHONG THAO TAC GI trong {0} giay de do RAM nen..." -f $IdleSeconds) -ForegroundColor Yellow }
        "F" { Write-Host "Huong dan: Trong app MyOffice, chon tab 'OmniCleaner' -> 'Cay Thu Muc' va bam 'Lam moi nhanh' bay gio." -ForegroundColor Yellow }
    }

    $privPeakTotalBytes = [int64]0
    $wsPeakTotalBytes = [int64]0
    $procPeakBytes = @{}
    $prevCpuMs = @{}
    $cpuSamples = New-Object 'System.Collections.Generic.List[double]'
    $cpuPeakPct = [double]0.0
    $diskReadMbTotal = [double]0.0
    $diskActiveSamples = New-Object 'System.Collections.Generic.List[double]'
    $diskReadsPeak = [double]0.0

    $runStartMs = Get-UnixMs
    $prevWallMs = $runStartMs
    $timeoutMs = [int64]$TimeoutMinutes * 60 * 1000

    $seenAppReady = $false
    $tsScanRequested = $null
    $tsFirstProgress = $null
    $tsScanDone = $null
    $tsTreemapReady = $null
    $scanDoneObj = $null

    $finalStatus = "ok"
    $noteList = New-Object 'System.Collections.Generic.List[string]'
    $curLine = $StartLine

    while ($true) {
        $nowMs = Get-UnixMs
        $elapsedMs = $nowMs - $runStartMs

        # Process tree sampling
        try {
            $treeIds = Get-AppProcessTreeIds -RootPid $AppProcess.Id
            $curPrivSum = [int64]0
            $curWsSum = [int64]0
            $deltaCpuMs = [double]0.0
            $dtMs = [math]::Max(1.0, [double]($nowMs - $prevWallMs))

            foreach ($procId in $treeIds) {
                $gp = Get-Process -Id $procId -ErrorAction SilentlyContinue
                if ($null -eq $gp) { continue }
                $curPrivSum += [int64]$gp.PrivateMemorySize64
                $curWsSum += [int64]$gp.WorkingSet64

                $key = "{0}|{1}" -f $procId, $gp.ProcessName
                if (-not $procPeakBytes.ContainsKey($key) -or [int64]$gp.PrivateMemorySize64 -gt $procPeakBytes[$key]) {
                    $procPeakBytes[$key] = [int64]$gp.PrivateMemorySize64
                }

                try {
                    $curTotalCpu = $gp.TotalProcessorTime.TotalMilliseconds
                    if ($prevCpuMs.ContainsKey($procId)) {
                        $d = $curTotalCpu - $prevCpuMs[$procId]
                        if ($d -gt 0) { $deltaCpuMs += $d }
                    }
                    $prevCpuMs[$procId] = $curTotalCpu
                } catch {}
            }

            if ($curPrivSum -gt $privPeakTotalBytes) { $privPeakTotalBytes = $curPrivSum }
            if ($curWsSum -gt $wsPeakTotalBytes) { $wsPeakTotalBytes = $curWsSum }

            if ($cpuSamples.Count -gt 0 -or $elapsedMs -ge $SampleIntervalMs) {
                $intervalCpu = ($deltaCpuMs / ($dtMs * [math]::Max(1, $LogicalCores))) * 100.0
                if ($intervalCpu -lt 0.0) { $intervalCpu = 0.0 }
                if ($intervalCpu -gt 100.0) { $intervalCpu = 100.0 }
                $cpuSamples.Add($intervalCpu)
                if ($intervalCpu -gt $cpuPeakPct) { $cpuPeakPct = $intervalCpu }
            }

            $diskRow = Read-PhysicalDiskPerf -DiskIndex $PhysicalDiskIdx
            if ($null -ne $diskRow) {
                $readBytesSec = [double]$diskRow.DiskReadBytesPersec
                $diskReadMbTotal += ($readBytesSec * ($dtMs / 1000.0)) / 1MB
                $pct = [math]::Min(100.0, [math]::Max(0.0, [double]$diskRow.PercentDiskTime))
                $diskActiveSamples.Add($pct)
                $rps = [double]$diskRow.DiskReadsPersec
                if ($rps -gt $diskReadsPeak) { $diskReadsPeak = $rps }
            }
        } catch {}
        $prevWallMs = $nowMs

        # Read new marker lines
        $logBatch = Read-NewLogEvents -LogPath $LogPath -StartLine $curLine
        $curLine = [int]$logBatch.NextLine
        foreach ($ev in $logBatch.Events) {
            switch ([string]$ev.event) {
                "app_ready" { $seenAppReady = $true }
                "scan_requested" {
                    if ($null -eq $tsScanRequested) { $tsScanRequested = [int64]$ev.ts_ms }
                }
                "scan_first_progress" {
                    if ($null -ne $tsScanRequested -and $null -eq $tsFirstProgress) {
                        $tsFirstProgress = [int64]$ev.ts_ms
                    }
                }
                "scan_done" {
                    if ($null -ne $tsScanRequested -and $null -eq $tsScanDone) {
                        $tsScanDone = [int64]$ev.ts_ms
                        $scanDoneObj = $ev
                    }
                }
                "treemap_ready" {
                    if ($null -ne $tsScanDone -and $null -eq $tsTreemapReady) {
                        $tsTreemapReady = [int64]$ev.ts_ms
                    }
                }
            }
        }

        if ($AppProcess.HasExited) {
            $finalStatus = "failed"
            $noteList.Add("Ung dung bi dong dot ngot trong luc do.")
            break
        }

        if ($ScenarioName -in @("A", "B", "C", "F") -and $null -ne $tsScanDone) {
            break
        }
        if ($ScenarioName -eq "D" -and $null -ne $tsTreemapReady) {
            break
        }
        if ($ScenarioName -eq "E" -and $elapsedMs -ge ([int64]$IdleSeconds * 1000)) {
            if (-not $seenAppReady) {
                $noteList.Add("Het 60s ranh nhung chua thay su kien app_ready trong log.")
            }
            break
        }
        if ($elapsedMs -ge $timeoutMs) {
            $finalStatus = "timeout"
            $noteList.Add("Vuot qua TimeoutMin khi cho su kien ket thuc.")
            break
        }

        Start-Sleep -Milliseconds $SampleIntervalMs
    }

    $ramByProc = New-Object 'System.Collections.Generic.List[object]'
    foreach ($k in ($procPeakBytes.Keys | Sort-Object)) {
        $parts = $k -split '\|', 2
        $ramByProc.Add([ordered]@{
            name            = $parts[1]
            pid             = [int]$parts[0]
            private_peak_mb = [math]::Round(([double]$procPeakBytes[$k]) / 1MB, 2)
        })
    }

    $cpuAvg = if ($cpuSamples.Count -gt 0) {
        [math]::Round((($cpuSamples | Measure-Object -Average).Average), 2)
    } else { 0.0 }
    $diskActiveAvg = if ($diskActiveSamples.Count -gt 0) {
        [math]::Round((($diskActiveSamples | Measure-Object -Average).Average), 2)
    } else { 0.0 }

    $runObj = [ordered]@{
        scenario                      = $ScenarioName
        run_index                     = [int]$RunIndex
        status                        = $finalStatus
        cache_state                   = $RunCacheState
        ram_private_peak_mb_total     = [math]::Round(([double]$privPeakTotalBytes) / 1MB, 2)
        ram_working_set_peak_mb_total = [math]::Round(([double]$wsPeakTotalBytes) / 1MB, 2)
        ram_by_process                = [object[]]$ramByProc.ToArray()
        cpu_avg_pct                   = [double]$cpuAvg
        cpu_peak_pct                  = [math]::Round($cpuPeakPct, 2)
        disk_read_mb_total            = [math]::Round($diskReadMbTotal, 2)
        disk_active_pct_avg           = [double]$diskActiveAvg
        disk_reads_per_sec_peak       = [math]::Round($diskReadsPeak, 2)
    }

    $missingRequiredMarker = $false
    if ($ScenarioName -in @("A", "B", "C", "F") -and $finalStatus -eq "ok") {
        if ($null -eq $tsScanRequested -or $null -eq $tsFirstProgress -or $null -eq $tsScanDone -or $null -eq $scanDoneObj) {
            $missingRequiredMarker = $true
            $runObj["status"] = "failed"
            $noteList.Add("Thieu moc bat buoc (scan_requested / scan_first_progress / scan_done).")
        } else {
            $runObj["t_first_feedback_ms"] = [math]::Max(0, [int64]($tsFirstProgress - $tsScanRequested))
            $runObj["t_scan_total_ms"] = [math]::Max(0, [int64]($tsScanDone - $tsScanRequested))
            $runObj["entries_files"] = [int64]$scanDoneObj.entries_files
            $runObj["entries_dirs"] = [int64]$scanDoneObj.entries_dirs
            $runObj["bytes_total"] = [int64]$scanDoneObj.bytes_total
            $runObj["errors_count"] = [int64]$scanDoneObj.errors_count
        }
    } elseif ($ScenarioName -eq "D") {
        if ($finalStatus -eq "ok") {
            if ($null -eq $tsScanDone -or $null -eq $tsTreemapReady) {
                $missingRequiredMarker = $true
                $runObj["status"] = "failed"
                $noteList.Add("Thieu moc scan_done hoac treemap_ready cho kich ban D.")
            } else {
                $runObj["t_treemap_ready_ms"] = [math]::Max(0, [int64]($tsTreemapReady - $tsScanDone))
            }
        }
        $ans = Read-Host "Sau khi quet xong, Treemap co bi giat/cham khong? (y=co, n=khong, enter=unknown)"
        $ansNorm = if ($null -eq $ans) { "" } else { $ans.Trim().ToLowerInvariant() }
        $runObj["ui_janky"] = switch ($ansNorm) {
            "y" { "yes" }
            "yes" { "yes" }
            "n" { "no" }
            "no" { "no" }
            default { "unknown" }
        }
    } elseif ($ScenarioName -eq "E" -and -not $seenAppReady -and $finalStatus -eq "ok") {
        $missingRequiredMarker = $true
        $runObj["status"] = "failed"
    }

    if ($noteList.Count -gt 0) {
        $runObj["notes"] = ($noteList -join " ")
    }

    return [pscustomobject]@{
        Run                   = $runObj
        MissingRequiredMarker = $missingRequiredMarker
        NextLine              = $curLine
    }
}

# === Main Execution ===
if (Test-IsAdministrator) {
    Write-Warning "Canh bao: PowerShell dang chay duoi quyen Administrator. Spec S00 khong yeu cau Admin."
}

if ([string]::IsNullOrWhiteSpace($MachineLabel)) {
    Exit-WithError 2 "Thieu tham so -MachineLabel (bat buoc, khong dung ten may hay ten nguoi dung Windows)."
}

$compLower = $env:COMPUTERNAME.ToLowerInvariant()
$userLower = $env:USERNAME.ToLowerInvariant()
$labelLower = $MachineLabel.ToLowerInvariant()
if ($labelLower.Contains($compLower) -or $labelLower.Contains($userLower)) {
    Exit-WithError 2 "Vi pham rieng tu: -MachineLabel khong duoc chua ten may hoac ten nguoi dung Windows."
}

$resolvedApp = Resolve-AppBinary -RequestedPath $AppPath
if ($null -eq $resolvedApp) {
    Exit-WithError 2 "Khong tim thay file thuc thi MyOffice. Hay build ban release (npx tauri build --no-bundle) hoac truyen -AppPath."
}

# Precondition: ensure MyOffice is not already running
$existing = Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -match "^(myoffice|MyOffice)$" }
if ($existing) {
    Exit-WithError 2 "MyOffice dang chay san. Hay dong ung dung truoc khi bat dau do baseline."
}

# Ensure OutDir writable
try {
    if (-not (Test-Path -LiteralPath $OutDir)) {
        New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
    }
    $resolvedOutDir = (Resolve-Path -LiteralPath $OutDir).Path
    $outDriveRoot = [System.IO.Path]::GetPathRoot($resolvedOutDir)
    $driveInfo = New-Object System.IO.DriveInfo($outDriveRoot)
    if ($driveInfo.AvailableFreeSpace -lt 50MB) {
        Exit-WithError 2 "Khong du dung luong trong (> 50 MB) tai thu muc -OutDir."
    }
} catch {
    Exit-WithError 2 ("Khong the ghi vao -OutDir: {0}" -f $_.Exception.Message)
}

$machineInfo = Get-MachineSnapshot
$appMeta = Get-SanitizedAppMetadata

if ($SelfCheck) {
    Write-Host "SelfCheck PASS:"
    Write-Host ("  AppBinaryFound=True OS={0} CPU={1} DiskIdx={2} AV={3}" -f $machineInfo.Metadata.os_version, $machineInfo.Metadata.cpu_model, $machineInfo.PhysicalDiskIdx, $machineInfo.Metadata.av_realtime)
    exit 0
}

$runId = (Get-Date).ToString("yyyyMMdd-HHmmss")
$samplerStartWall = Get-UnixMs
$samplerProc = Get-Process -Id $PID
$samplerCpuStart = $samplerProc.TotalProcessorTime.TotalMilliseconds

# Define scenario plan
$plan = New-Object 'System.Collections.Generic.List[object]'
if ($Scenario -eq "all") {
    $aCount = if ($CacheState -eq "cold") { 1 } elseif ($CacheState -eq "warm") { 2 } else { 3 }
    for ($i = 1; $i -le $aCount; $i++) { $plan.Add(@{ Scenario = "A"; RunIndex = $i; RestartBefore = $true }) }
    for ($i = 1; $i -le 3; $i++) { $plan.Add(@{ Scenario = "B"; RunIndex = $i; RestartBefore = $false }) }
    for ($i = 1; $i -le 3; $i++) { $plan.Add(@{ Scenario = "C"; RunIndex = $i; RestartBefore = $true }) }
    for ($i = 1; $i -le 3; $i++) { $plan.Add(@{ Scenario = "D"; RunIndex = $i; RestartBefore = $true }) }
    for ($i = 1; $i -le 3; $i++) { $plan.Add(@{ Scenario = "E"; RunIndex = $i; RestartBefore = $true }) }
    for ($i = 1; $i -le 3; $i++) { $plan.Add(@{ Scenario = "F"; RunIndex = $i; RestartBefore = $false }) }
} else {
    $cnt = if ($Runs -gt 0) {
        $Runs
    } elseif ($Scenario -eq "A") {
        if ($CacheState -eq "cold") { 1 } elseif ($CacheState -eq "warm") { 2 } else { 3 }
    } else { 3 }
    for ($i = 1; $i -le $cnt; $i++) {
        $restart = if ($Scenario -eq "B") { $i -eq 1 } else { $true }
        $plan.Add(@{ Scenario = $Scenario; RunIndex = $i; RestartBefore = $restart })
    }
}

$logPath = Join-Path $resolvedOutDir ("_bench_events_{0}_{1}.jsonl" -f $Scenario, $runId)
$lineCursor = 0
$activeAppProc = $null
$collectedRuns = New-Object 'System.Collections.Generic.List[object]'
$anyTimeout = $false
$anyMissingLog = $false

$prevBenchEnv = $env:MYOFFICE_BENCH
$prevLogEnv = $env:MYOFFICE_BENCH_LOG

try {
    foreach ($step in $plan) {
        if ($step.RestartBefore -or $null -eq $activeAppProc -or $activeAppProc.HasExited) {
            if ($null -ne $activeAppProc -and -not $activeAppProc.HasExited) {
                Stop-Process -Id $activeAppProc.Id -Force -ErrorAction SilentlyContinue
                Start-Sleep -Seconds 2
            }
            $env:MYOFFICE_BENCH = "1"
            $env:MYOFFICE_BENCH_LOG = $logPath
            $activeAppProc = Start-Process -FilePath $resolvedApp -PassThru
            Start-Sleep -Seconds 2
        }

        $res = Invoke-SampledRun `
            -ScenarioName $step.Scenario `
            -RunIndex $step.RunIndex `
            -RunCacheState $CacheState `
            -AppProcess $activeAppProc `
            -LogPath $logPath `
            -StartLine $lineCursor `
            -PhysicalDiskIdx $machineInfo.PhysicalDiskIdx `
            -LogicalCores $machineInfo.LogicalCores `
            -SampleIntervalMs $SampleMs `
            -TimeoutMinutes $TimeoutMin `
            -IdleSeconds 60

        $lineCursor = [int]$res.NextLine
        $collectedRuns.Add($res.Run)
        if ($res.Run["status"] -eq "timeout") { $anyTimeout = $true }
        if ($res.MissingRequiredMarker) { $anyMissingLog = $true }
    }
} finally {
    if ($null -ne $activeAppProc -and -not $activeAppProc.HasExited) {
        Stop-Process -Id $activeAppProc.Id -Force -ErrorAction SilentlyContinue
    }
    $env:MYOFFICE_BENCH = $prevBenchEnv
    $env:MYOFFICE_BENCH_LOG = $prevLogEnv
    if (Test-Path -LiteralPath $logPath) {
        Remove-Item -LiteralPath $logPath -Force -ErrorAction SilentlyContinue
    }
}

# Build summary per scenario present
$summaryObj = [ordered]@{}
foreach ($sc in @("A", "B", "C", "D", "E")) {
    $scRuns = @($collectedRuns | Where-Object { $_["scenario"] -eq $sc })
    if ($scRuns.Count -gt 0) {
        $summaryObj[$sc] = Get-ScenarioStats -RunsForScenario $scRuns -ScenarioName $sc
    }
}

# Sampler overhead
$samplerEndWall = Get-UnixMs
$samplerProcAfter = Get-Process -Id $PID
$samplerCpuEnd = $samplerProcAfter.TotalProcessorTime.TotalMilliseconds
$samplerWallMs = [math]::Max(1.0, [double]($samplerEndWall - $samplerStartWall))
$samplerCpuPct = [math]::Min(100.0, [math]::Max(0.0, (($samplerCpuEnd - $samplerCpuStart) / ($samplerWallMs * [math]::Max(1, $machineInfo.LogicalCores))) * 100.0))
$samplerRamMb = [math]::Round(([double]$samplerProcAfter.PrivateMemorySize64) / 1MB, 2)

$resultDoc = [ordered]@{
    schema_version   = 1
    run_id           = $runId
    created_at       = Get-UnixSeconds
    machine_label    = $MachineLabel
    app              = $appMeta
    machine          = $machineInfo.Metadata
    runs             = [object[]]$collectedRuns.ToArray()
    summary          = $summaryObj
    sampler_overhead = [ordered]@{
        cpu_avg_pct = [math]::Round($samplerCpuPct, 2)
        ram_mb      = [double]$samplerRamMb
    }
}

$jsonText = $resultDoc | ConvertTo-Json -Depth 8

# Privacy safeguard (S00-AC-07)
foreach ($sensitive in @($env:COMPUTERNAME, $env:USERNAME)) {
    if (-not [string]::IsNullOrWhiteSpace($sensitive)) {
        if ($jsonText.IndexOf($sensitive, [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
            Exit-WithError 2 "Loi rieng tu: ket qua JSON vo tinh chua dinh danh may/nguoi dung."
        }
    }
}
if ($jsonText -match '[A-Za-z]:\\\\') {
    Exit-WithError 2 "Loi rieng tu: ket qua JSON khong duoc chua duong dan tep/thu muc."
}

$outFileName = if ($Scenario -eq "all") {
    "bench-{0}-{1}.json" -f $MachineLabel, $runId
} else {
    "bench-{0}-{1}-{2}-{3}.json" -f $MachineLabel, $Scenario, $CacheState, $runId
}
$outFilePath = Join-Path $resolvedOutDir $outFileName
Write-Utf8NoBom -Path $outFilePath -Text $jsonText

Write-Host ""
Write-Host ("Da ghi ket qua: {0}" -f $outFilePath) -ForegroundColor Green
Write-Host ("Hay kiem tra schema bang: cargo xtask bench-validate {0}" -f $outFilePath) -ForegroundColor Green

if ($anyTimeout) { exit 3 }
if ($anyMissingLog) { exit 4 }
exit 0
