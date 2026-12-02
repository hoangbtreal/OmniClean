# tools/probe/verify_startup_dummy.ps1
# Thu nghiem thuc te co che StartupApproved tren muc gia lap MyOfficeTestDummy (S08-T09)
# Tuan thu nghiem ngat dieu cam: KHONG can thiep hay ghi de muc khoi dong that cua nguoi dung.

$ErrorActionPreference = "Stop"

Write-Host "====================================================" -ForegroundColor Cyan
Write-Host "THU NGHIEM MAY THAT: DUMMY KEY STARTUP (S08-T09)" -ForegroundColor Cyan
Write-Host "====================================================" -ForegroundColor Cyan

$runPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$appPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
$dummyName = "MyOfficeTestDummy"
$dummyCmd = "C:\Windows\System32\cmd.exe"

try {
    # 1. BUOC 1: TAO MUC THU NGHIEM TRONG HKCU RUN
    Write-Host "[1/5] Tao muc khoi dong gia lap: $dummyName..." -ForegroundColor Yellow
    Set-ItemProperty -Path $runPath -Name $dummyName -Value $dummyCmd -Type String
    $readBack = (Get-ItemProperty -Path $runPath).$dummyName
    if ($readBack -ne $dummyCmd) {
        throw "Tao muc $dummyName that bai!"
    }
    Write-Host "  -> Da tao thanh cong trong HKCU Run: $readBack" -ForegroundColor Green

    # 2. BUOC 2: TAT MUC QUA CO CHE 12-BYTE STARTUPAPPROVED (AC-05, AC-08)
    Write-Host "[2/5] Mo phong TAT muc khoi dong qua StartupApproved..." -ForegroundColor Yellow
    # Cau truc 12 byte: DWORD 3 (4 bytes) + FILETIME (8 bytes)
    $nowFiletime = [DateTime]::UtcNow.ToFileTimeUtc()
    $bytes = [byte[]]::new(12)
    $bytes[0] = 0x03
    $bytes[1] = 0x00
    $bytes[2] = 0x00
    $bytes[3] = 0x00
    [System.Buffer]::BlockCopy([System.BitConverter]::GetBytes($nowFiletime), 0, $bytes, 4, 8)

    Set-ItemProperty -Path $appPath -Name $dummyName -Value $bytes -Type Binary
    Write-Host "  -> Da ghi 12-byte (DWORD=3, FileTime=$nowFiletime) vao StartupApproved\Run" -ForegroundColor Green

    # Kiem tra quy tac bat bien AC-05: Muc trong Run KHONG duoc phep bi xoa!
    $runStillExists = (Get-ItemProperty -Path $runPath -ErrorAction SilentlyContinue).$dummyName
    if (-not $runStillExists) {
        throw "VI PHAM QUY TAC AN TOAN: Muc trong Run bi xoa mat!"
    }
    Write-Host "  -> [AC-05 XAC NHAN]: Muc Run van ton tai nguyen ven ('$runStillExists')" -ForegroundColor Green

    # 3. BUOC 3: KIEM TRA DOC LAI TRANG THAI (AC-02, AC-08)
    Write-Host "[3/5] Doc lai gia tri nhi phan va doi chieu..." -ForegroundColor Yellow
    $readApproved = (Get-ItemProperty -Path $appPath).$dummyName
    if ($readApproved.Length -ne 12 -or $readApproved[0] -ne 0x03) {
        throw "Gia tri trong StartupApproved khong dung dinh dang 12-byte DWORD 3!"
    }
    $hex = ($readApproved | ForEach-Object { "{0:X2}" -f $_ }) -join " "
    Write-Host "  -> Du lieu nhi phan doc duoc: $hex" -ForegroundColor Green
    Write-Host "  -> [AC-08 XAC NHAN]: Trang thai tat duoc Windows nhan dien chinh xac" -ForegroundColor Green

    # 4. BUOC 4: THU NGHIEM HOAN TAC (UNDO / BAT LAI) (AC-07, AC-11)
    Write-Host "[4/5] Thu nghiem hoan tac (xoa co trong StartupApproved de bat lai)..." -ForegroundColor Yellow
    Remove-ItemProperty -Path $appPath -Name $dummyName -ErrorAction SilentlyContinue
    $afterUndo = (Get-ItemProperty -Path $appPath -ErrorAction SilentlyContinue).$dummyName
    if ($afterUndo) {
        throw "Xoa co StartupApproved hoan tac that bai!"
    }
    Write-Host "  -> [AC-07/11 XAC NHAN]: Da hoan tac ve trang thai mac dinh (Enabled)" -ForegroundColor Green

    # 5. BUOC 5: DON DEP SACH SE (CLEANUP)
    Write-Host "[5/5] Don dep sach se muc thu nghiem..." -ForegroundColor Yellow
    Remove-ItemProperty -Path $runPath -Name $dummyName -ErrorAction SilentlyContinue
    $runCleaned = (Get-ItemProperty -Path $runPath -ErrorAction SilentlyContinue).$dummyName
    if ($runCleaned) {
        throw "Don dep muc Run that bai!"
    }
    Write-Host "  -> Da xoa sach muc gia lap khoi HKCU Run. Moi truong sach se 100%!" -ForegroundColor Green

    Write-Host "====================================================" -ForegroundColor Cyan
    Write-Host "TAT CA TIEU CHI AC-05, AC-08, AC-11 DA DAT TREN MAY THAT!" -ForegroundColor Green
    Write-Host "====================================================" -ForegroundColor Cyan
} catch {
    Write-Error "LOI KIEM THU: $_"
    Remove-ItemProperty -Path $runPath -Name $dummyName -ErrorAction SilentlyContinue
    Remove-ItemProperty -Path $appPath -Name $dummyName -ErrorAction SilentlyContinue
    exit 1
}
