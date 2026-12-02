# tools/probe/probe_wsl.ps1
# Thăm dò chỉ đọc môi trường WSL2 & Registry trên máy thật theo S07-T02 (§14)

$ErrorActionPreference = "Continue"

Write-Host "====================================================" -ForegroundColor Cyan
Write-Host "THĂM DÒ CHỈ ĐỌC MÔI TRƯỜNG WSL2 (S07-T02)" -ForegroundColor Cyan
Write-Host "====================================================" -ForegroundColor Cyan

$report = [ordered]@{
    timestamp = (Get-Date).ToString("o")
    wsl_installed = $false
    wsl_version_output = ""
    lxss_registry_found = $false
    distros = @()
    docker_distros = @()
    sparse_vhd_config_found = $false
    wsl_config_path = ""
    wsl_config_content = ""
}

# 1. Kiểm tra lệnh wsl.exe và phiên bản
try {
    $wslPath = (Get-Command wsl.exe -ErrorAction SilentlyContinue).Source
    if ($wslPath) {
        $report.wsl_installed = $true
        $vOut = & wsl.exe --version 2>&1
        $report.wsl_version_output = ($vOut | Out-String).Trim()
    } else {
        $report.wsl_version_output = "wsl.exe not found on PATH"
    }
} catch {
    $report.wsl_version_output = "Error calling wsl.exe: $_"
}

# 2. Kiểm tra .wslconfig
$userProfile = [System.Environment]::GetFolderPath("UserProfile")
$wslConfigPath = Join-Path $userProfile ".wslconfig"
$report.wsl_config_path = $wslConfigPath
if (Test-Path $wslConfigPath) {
    $report.sparse_vhd_config_found = $true
    $report.wsl_config_content = (Get-Content $wslConfigPath -Raw -ErrorAction SilentlyContinue)
}

# 3. Đọc Registry HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss
$lxssPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Lxss"
if (Test-Path $lxssPath) {
    $report.lxss_registry_found = $true
    $subkeys = Get-ChildItem -Path $lxssPath -ErrorAction SilentlyContinue
    foreach ($k in $subkeys) {
        $props = Get-ItemProperty -Path $k.PSPath
        $distroGuid = $k.PSChildName
        $distroName = $props.DistributionName
        $basePath = $props.BasePath
        $version = $props.Version

        if ($distroName) {
            # Bỏ tiền tố \\?\ nếu có
            $cleanBase = $basePath
            if ($cleanBase -and $cleanBase.StartsWith("\\?\")) {
                $cleanBase = $cleanBase.Substring(4)
            }

            $vhdxPath = $null
            $vhdxExists = $false
            $vhdxBytes = 0
            $isSparse = $false

            if ($cleanBase) {
                $vhdxCandidate = Join-Path $cleanBase "ext4.vhdx"
                if (Test-Path $vhdxCandidate) {
                    $vhdxPath = $vhdxCandidate
                    $vhdxExists = $true
                    $fileItem = Get-Item $vhdxCandidate
                    $vhdxBytes = $fileItem.Length
                    # Kiểm tra thuộc tính sparse (0x200 = SparseFile)
                    if (($fileItem.Attributes -band [System.IO.FileAttributes]::SparseFile) -ne 0) {
                        $isSparse = $true
                    }
                }
            }

            $isDocker = $distroName.ToLower().StartsWith("docker-desktop")

            $distroInfo = [ordered]@{
                guid = $distroGuid
                name = $distroName
                version = $version
                base_path = $cleanBase
                vhdx_path = $vhdxPath
                vhdx_exists = $vhdxExists
                vhdx_bytes = $vhdxBytes
                vhdx_gb = [Math]::Round($vhdxBytes / 1GB, 3)
                is_sparse = $isSparse
                is_docker = $isDocker
            }

            $report.distros += $distroInfo
            if ($isDocker) {
                $report.docker_distros += $distroName
            }
        }
    }
}

# 4. Kiểm tra diskpart với stdin
Write-Host "`nĐang thăm dò diskpart qua stdin..." -ForegroundColor Yellow
$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = "diskpart.exe"
$psi.RedirectStandardInput = $true
$psi.RedirectStandardOutput = $true
$psi.RedirectStandardError = $true
$psi.UseShellExecute = $false
$psi.CreateNoWindow = $true

# Lệnh chỉ đọc: list vdisk / exit
$proc = [System.Diagnostics.Process]::Start($psi)
$proc.StandardInput.WriteLine("help")
$proc.StandardInput.WriteLine("exit")
$proc.StandardInput.Flush()
$proc.StandardInput.Close()
$diskpartOut = $proc.StandardOutput.ReadToEnd()
$proc.WaitForExit(5000)
$diskpartExitCode = $proc.ExitCode

$report.diskpart_exit_code = $diskpartExitCode
$report.diskpart_tested = $true

# 5. Xuất kết quả
Write-Host "`nKẾT QUẢ THĂM DÒ (JSON):" -ForegroundColor Green
$jsonOut = $report | ConvertTo-Json -Depth 5
Write-Host $jsonOut

$outPath = "D:\SEMAS\myoffice\docs\05-reports\S07-probe.json"
$jsonOut | Set-Content -Path $outPath -Encoding UTF8
Write-Host "`nĐã lưu kết quả tại: $outPath" -ForegroundColor Cyan
