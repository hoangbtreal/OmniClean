# tools/fixtures/wsl_mock.ps1
# Tạo mock VHDX fixture an toàn để kiểm thử compact không chạm distro thật (S07-T08)
param(
    [string]$TargetDir = (Join-Path $env:TEMP "myoffice_wsl_fixture"),
    [int]$SizeMB = 20,
    [switch]$Cleanup
)

$ErrorActionPreference = "Stop"

if ($Cleanup) {
    if (Test-Path $TargetDir) {
        Remove-Item -Recurse -Force $TargetDir
        Write-Host "Đã dọn dẹp fixture tại: $TargetDir" -ForegroundColor Yellow
    }
    return
}

if (-not (Test-Path $TargetDir)) {
    New-Item -ItemType Directory -Path $TargetDir -Force | Out-Null
}

$vhdxPath = Join-Path $TargetDir "ext4.vhdx"

# 1. Tạo tệp với chữ ký chuẩn 'vhdxfile' (8 bytes đầu)
$vhdxSig = [byte[]](0x76, 0x68, 0x64, 0x78, 0x66, 0x69, 0x6c, 0x65)
$fs = [System.IO.File]::Create($vhdxPath)
$fs.Write($vhdxSig, 0, $vhdxSig.Length)

# 2. Ghi thêm dữ liệu giả lập (compressible zeroes + metadata block)
$targetBytes = [int64]$SizeMB * 1024 * 1024
$fs.SetLength($targetBytes)
$fs.Close()

# 3. Tính băm SHA256 ban đầu
$hash = (Get-FileHash -Path $vhdxPath -Algorithm SHA256).Hash

$result = [ordered]@{
    status = "created"
    target_dir = $TargetDir
    vhdx_path = $vhdxPath
    size_bytes = (Get-Item $vhdxPath).Length
    signature_hex = [System.BitConverter]::ToString($vhdxSig).Replace("-", "")
    sha256 = $hash
}

$result | ConvertTo-Json -Depth 4
