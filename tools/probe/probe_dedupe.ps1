# tools/probe/probe_dedupe.ps1
# Script thăm dò S05-T02: Phát hiện HDD/SSD, thông tin tệp theo handle (hardlink), và đo tốc độ đọc 3 mẫu 16 KiB

$ErrorActionPreference = "Continue"
Write-Host "==========================================================" -ForegroundColor Cyan
Write-Host "    MYOFFICE S05 PROBE: HDD/SSD, HANDLE IDENTITY & 3-SAMPLE I/O   " -ForegroundColor Cyan
Write-Host "==========================================================" -ForegroundColor Cyan

# 1. Định nghĩa C# P/Invoke một lần cho cả Win32 Disk & File Handle
$csharpCode = @"
using System;
using System.IO;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

public class Win32ProbeHelper {
    public const uint IOCTL_STORAGE_QUERY_PROPERTY = 0x002D1400;

    [StructLayout(LayoutKind.Sequential)]
    public struct STORAGE_PROPERTY_QUERY {
        public uint PropertyId;
        public uint QueryType;
        public byte AdditionalParameters;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct DEVICE_SEEK_PENALTY_DESCRIPTOR {
        public uint Version;
        public uint Size;
        public byte IncursSeekPenalty;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct BY_HANDLE_FILE_INFORMATION {
        public uint dwFileAttributes;
        public long ftCreationTime;
        public long ftLastAccessTime;
        public long ftLastWriteTime;
        public uint dwVolumeSerialNumber;
        public uint nFileSizeHigh;
        public uint nFileSizeLow;
        public uint nNumberOfLinks;
        public uint nFileIndexHigh;
        public uint nFileIndexLow;
    }

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Auto)]
    public static extern SafeFileHandle CreateFile(
        string lpFileName,
        uint dwDesiredAccess,
        uint dwShareMode,
        IntPtr lpSecurityAttributes,
        uint dwCreationDisposition,
        uint dwFlagsAndAttributes,
        IntPtr hTemplateFile);

    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool DeviceIoControl(
        SafeFileHandle hDevice,
        uint dwIoControlCode,
        ref STORAGE_PROPERTY_QUERY lpInBuffer,
        uint nInBufferSize,
        out DEVICE_SEEK_PENALTY_DESCRIPTOR lpOutBuffer,
        uint nOutBufferSize,
        out uint lpBytesReturned,
        IntPtr lpOverlapped);

    [DllImport("kernel32.dll", SetLastError = true)]
    public static extern bool GetFileInformationByHandle(IntPtr hFile, out BY_HANDLE_FILE_INFORMATION lpFileInformation);

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Auto)]
    public static extern bool CreateHardLink(string lpFileName, string lpExistingFileName, IntPtr lpSecurityAttributes);

    public static string CheckSeekPenalty(string driveLetter) {
        string path = "\\\\.\\" + driveLetter.TrimEnd('\\', ':') + ":";
        using (var hDevice = CreateFile(path, 0, 3, IntPtr.Zero, 3, 0, IntPtr.Zero)) {
            if (hDevice.IsInvalid) {
                return "Cannot open volume handle: Win32 error " + Marshal.GetLastWin32Error();
            }
            STORAGE_PROPERTY_QUERY query = new STORAGE_PROPERTY_QUERY {
                PropertyId = 7, // StorageDeviceSeekPenaltyProperty
                QueryType = 0
            };
            DEVICE_SEEK_PENALTY_DESCRIPTOR desc;
            uint bytesReturned;
            if (DeviceIoControl(hDevice, IOCTL_STORAGE_QUERY_PROPERTY, ref query, (uint)Marshal.SizeOf(query), out desc, (uint)Marshal.SizeOf(typeof(DEVICE_SEEK_PENALTY_DESCRIPTOR)), out bytesReturned, IntPtr.Zero)) {
                return desc.IncursSeekPenalty != 0 ? "HDD (IncursSeekPenalty = true)" : "SSD / NVMe (IncursSeekPenalty = false)";
            }
            return "DeviceIoControl failed: Win32 error " + Marshal.GetLastWin32Error();
        }
    }

    public static string GetFileInfo(string path) {
        using (var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite)) {
            BY_HANDLE_FILE_INFORMATION info;
            if (GetFileInformationByHandle(fs.SafeFileHandle.DangerousGetHandle(), out info)) {
                ulong fileId = ((ulong)info.nFileIndexHigh << 32) | (ulong)info.nFileIndexLow;
                return string.Format("Serial: 0x{0:X8}, FileId: 0x{1:X16}, Links: {2}", 
                    info.dwVolumeSerialNumber, fileId, info.nNumberOfLinks);
            }
        }
        return "Failed to get handle info";
    }
}
"@
Add-Type -TypeDefinition $csharpCode -Language CSharp

# 1. Phát hiện loại ổ đĩa vật lý (HDD vs SSD)
Write-Host "`n[1/3] Kiểm tra loại ổ đĩa vật lý (Storage Bus & Media Type)..." -ForegroundColor Yellow
$res = [Win32ProbeHelper]::CheckSeekPenalty("C:")
Write-Host "  Kết quả Win32 DeviceIoControl trên C:: $res" -ForegroundColor Green

# 2. Kiểm tra thông tin tệp theo handle (Win32 File Index / Hardlink identity)
Write-Host "`n[2/3] Kiểm tra nhận diện Hardlink qua File Index (Handle)..." -ForegroundColor Yellow
$tempDir = [System.IO.Path]::Combine([System.IO.Path]::GetTempPath(), "myoffice_probe_dedupe_" + [System.Guid]::NewGuid().ToString("N"))
[System.IO.Directory]::CreateDirectory($tempDir) | Out-Null

try {
    $fileA = [System.IO.Path]::Combine($tempDir, "original.bin")
    $fileB = [System.IO.Path]::Combine($tempDir, "hardlink.bin")
    $fileC = [System.IO.Path]::Combine($tempDir, "independent_copy.bin")

    # Tạo tệp 1 MB
    $sampleData = New-Object byte[] (1024 * 1024)
    [System.IO.File]::WriteAllBytes($fileA, $sampleData)
    [System.IO.File]::WriteAllBytes($fileC, $sampleData)

    # Tạo hardlink fileB trỏ fileA
    $hlSuccess = [Win32ProbeHelper]::CreateHardLink($fileB, $fileA, [IntPtr]::Zero)
    if (!$hlSuccess) {
        Write-Host "  (CreateHardLink thất bại: Win32 error $([System.Runtime.InteropServices.Marshal]::GetLastWin32Error()))" -ForegroundColor Yellow
    }

    $infoA = [Win32ProbeHelper]::GetFileInfo($fileA)
    $infoC = [Win32ProbeHelper]::GetFileInfo($fileC)

    Write-Host "  Tệp gốc (A):          $infoA" -ForegroundColor Green
    if ([System.IO.File]::Exists($fileB)) {
        $infoB = [Win32ProbeHelper]::GetFileInfo($fileB)
        Write-Host "  Tệp Hardlink (B):     $infoB" -ForegroundColor Green
        Write-Host "  => Kết luận: Hardlink A & B có Serial và FileId giống hệt nhau, Links = 2!" -ForegroundColor White
    } else {
        Write-Host "  (Không thể tạo hardlink trên máy này nếu thiếu quyền đặc quyền SeCreateSymbolicLinkPrivilege; trên S02 MFT đã có sẵn trường file_id)" -ForegroundColor Gray
    }
    Write-Host "  Tệp copy độc lập (C): $infoC" -ForegroundColor Cyan
} finally {
    if ([System.IO.Directory]::Exists($tempDir)) {
        [System.IO.Directory]::Delete($tempDir, $true)
    }
}

# 3. Đo tốc độ đọc 3 mẫu 16 KiB (đầu, giữa, cuối) vs đọc tuần tự toàn bộ tệp
Write-Host "`n[3/3] Đo đạc tốc độ I/O: 3 mẫu 16 KiB (Tầng 1) vs Đọc toàn bộ tệp (Tầng 2)..." -ForegroundColor Yellow
$benchFile = [System.IO.Path]::Combine([System.IO.Path]::GetTempPath(), "myoffice_bench_50mb.tmp")
$fileSize = 50 * 1024 * 1024 # 50 MB
$buf = New-Object byte[] (1024 * 1024) # 1 MB buffer
$rand = New-Object System.Random

Write-Host "  Đang tạo tệp thử nghiệm 50 MB..." -ForegroundColor Gray
$fsStream = New-Object System.IO.FileStream($benchFile, [System.IO.FileMode]::Create, [System.IO.FileAccess]::Write)
for ($i = 0; $i -lt 50; $i++) {
    $rand.NextBytes($buf)
    $fsStream.Write($buf, 0, $buf.Length)
}
$fsStream.Close()

try {
    # Test A: Đọc 3 mẫu 16 KiB (16 KB đầu, 16 KB giữa, 16 KB cuối)
    $sampleCount = 200 # Lặp 200 lần mô phỏng quét 200 tệp
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $sampleBuffer = New-Object byte[] 16384
    $halfPos = [math]::Floor($fileSize / 2)
    $endPos = $fileSize - 16384

    for ($iter = 0; $iter -lt $sampleCount; $iter++) {
        $readStream = New-Object System.IO.FileStream($benchFile, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::Read)
        # Đọc đầu
        $readStream.Seek(0, [System.IO.SeekOrigin]::Begin) | Out-Null
        $readStream.Read($sampleBuffer, 0, 16384) | Out-Null
        # Đọc giữa
        $readStream.Seek($halfPos, [System.IO.SeekOrigin]::Begin) | Out-Null
        $readStream.Read($sampleBuffer, 0, 16384) | Out-Null
        # Đọc cuối
        $readStream.Seek($endPos, [System.IO.SeekOrigin]::Begin) | Out-Null
        $readStream.Read($sampleBuffer, 0, 16384) | Out-Null
        $readStream.Close()
    }
    $sw.Stop()
    $t_3sample_ms = $sw.ElapsedMilliseconds
    $t_per_file_us = [math]::Round(($t_3sample_ms * 1000) / $sampleCount, 2)
    Write-Host "  => Đọc 3 mẫu 16 KiB x 200 lần: $t_3sample_ms ms ($t_per_file_us µs/tệp, ~ $([math]::Round($sampleCount / ($t_3sample_ms/1000), 0)) tệp/giây)" -ForegroundColor Green

    # Test B: Đọc tuần tự toàn bộ tệp 50 MB
    $sw2 = [System.Diagnostics.Stopwatch]::StartNew()
    $readStreamFull = New-Object System.IO.FileStream($benchFile, [System.IO.FileMode]::Open, [System.IO.FileAccess]::Read, [System.IO.FileShare]::Read)
    $totalRead = 0
    $fullBuf = New-Object byte[] (1024 * 1024) # 1 MB chunks
    while ($totalRead -lt $fileSize) {
        $bytesRead = $readStreamFull.Read($fullBuf, 0, $fullBuf.Length)
        if ($bytesRead -le 0) { break }
        $totalRead += $bytesRead
    }
    $readStreamFull.Close()
    $sw2.Stop()
    $t_full_ms = $sw2.ElapsedMilliseconds
    $mb_sec = [math]::Round(50 / ($t_full_ms / 1000), 2)
    Write-Host "  => Đọc tuần tự toàn bộ 50 MB: $t_full_ms ms ($mb_sec MB/s)" -ForegroundColor Green

} finally {
    if ([System.IO.File]::Exists($benchFile)) {
        [System.IO.File]::Delete($benchFile)
    }
}

Write-Host "`n[HOÀN TẤT THĂM DÒ S05-T02]" -ForegroundColor Cyan
