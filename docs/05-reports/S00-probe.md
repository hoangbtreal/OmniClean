# Báo cáo Probe Máy thật — S00-T02

- **Ngày đo:** 2026-11-11
- **Quyền thực thi:** Standard User (không chạy Administrator)
- **Mục tiêu:** Giải đáp Câu hỏi mở #1 (cây tiến trình `msedgewebview2.exe`) và #3 (lớp CIM đĩa & chỉ số môi trường) của Spec S00.

---

## 1. Xác minh cây tiến trình WebView2 (Câu hỏi mở #1)

- **Kết quả:** **CÓ — toàn bộ các tiến trình `msedgewebview2.exe` của ứng dụng nằm trực tiếp trong cây con (`ParentProcessId`) của tiến trình app.**
- **Bằng chứng đo thực tế trên `MyOffice.exe` (bản release đã đóng gói `frontendDist`):**
  - Tiến trình gốc: `MyOffice.exe` (`PID=30008`, `PrivateMemorySize64 ≈ 8.3 MB`)
  - Tiến trình trình duyệt gốc con trực tiếp: `msedgewebview2.exe` (`PID=31464`, `PPID=30008`, `≈ 35.77 MB`)
  - 5 tiến trình con cấp 2 của `PID=31464`: `msedgewebview2.exe` (`PID=33164, 6992, 31700, 27480, 28360`, `PPID=31464`, `PrivateMB` từ `2.63` đến `90.36 MB`)
  - Tổng cộng trong cây tiến trình app: **7 tiến trình** (1 `MyOffice.exe` + 6 `msedgewebview2.exe`).
- **Lưu ý quan trọng khi triển khai `run-bench.ps1`:**
  1. Trên máy có thể đang chạy sẵn các `msedgewebview2.exe` của ứng dụng khác (quan sát thực tế có 6 tiến trình ngoài cây `PPID=7144`, không khớp user-data-dir của MyOffice). Do đó script **phải** duyệt cây `ParentProcessId` đệ quy từ PID app gốc (tránh cộng nhầm WebView2 của app khác); nhánh fallback theo command-line user-data-dir (`com.semas.myoffice` / `MyOffice`) chỉ dùng khi cây không có `msedgewebview2.exe`.
  2. Bản `target\debug\myoffice.exe` biên dịch bằng `cargo build` đơn thuần không tự nhúng `dist/` (chỉ dùng với Vite dev server); khi chạy `run-bench.ps1` để đo baseline ở T06 cần dùng bản build Tauri có nhúng frontend (`target\release\myoffice.exe` tạo bởi `npx tauri build --no-bundle`).

---

## 2. Xác minh CIM Đĩa vật lý, Phần cứng & Môi trường (Câu hỏi mở #3)

### 2.1 Ánh xạ ổ `C:` -> Đĩa vật lý & Loại ổ
- `Win32_LogicalDisk (DeviceID='C:')`: `FileSystem = NTFS`, tổng `357.32 GB`, trống `90.08 GB` (chỉ đọc không Admin: **Thành công**).
- `Win32_LogicalDisk -> Win32_DiskPartition -> Win32_DiskDrive`: `PhysicalDriveIndex = 1`, `InterfaceType = SCSI`, `MediaType = Fixed hard disk media` (**Thành công**).
- `MSFT_PhysicalDisk` (`root/Microsoft/Windows/Storage`): `DeviceId=1`, `MediaType=4` (SSD), `BusType=17` (NVMe) -> ánh xạ chuẩn về `"nvme"` (**Thành công không Admin**).

### 2.2 Bộ đếm hiệu năng đĩa CIM (`Win32_PerfFormattedData_PerfDisk_PhysicalDisk`)
- **Kết quả:** **Hoạt động bình thường không cần Admin** trên Windows 11 (`Build 26200`, `Locale=0409 / en-US`):
  - Quan sát trực tiếp bản ghi khớp `Index = 1`: `Name = '1 C: E:'`, `DiskReadsPersec = 501`, `DiskReadBytesPersec = 20422010`, `PercentDiskReadTime = 18`, `PercentDiskTime = 18`.
  - Instance `_Total` và ổ `0 D: F:` tách biệt rõ ràng; trong `run-bench.ps1` lọc theo prefix `"<PhysicalDriveIndex> "` hoặc khớp ký tự ổ `"C:"` trong `Name`.
- **Ghi chú tương thích ngôn ngữ (Windows tiếng Việt):** Trên máy đang thử là `en-US` nên cần vẫn giữ nguyên lưu ý trong `bench-result.json` / báo cáo nếu máy Bùi chạy locale `vi-VN` hoặc chuẩn dấu thập phân `,` (dùng số thực `[double]` + `InvariantCulture` khi xuất JSON để tránh lỗi dấu phẩy `,` thành `16068,7`).

### 2.3 CPU, RAM, Power Plan & Windows Defender (chỉ đọc)
- `Win32_Processor` + `Win32_ComputerSystem`: đọc thành công không Admin (`CPU = 13th Gen Intel(R) Core(TM) i5-1334U`, `Phys = 10`, `Log = 12`, `TotalRAM_MB ≈ 16068.7`).
- `Win32_PowerPlan` (`root/cimv2/power`): **Thất bại khi không có quyền Admin** (`HRESULT 0x80070668`).
  - **Giải pháp thay thế đã xác minh chạy không cần Admin:** `powercfg /getactivescheme` trả về thành công `"Balanced"` (`Power Scheme GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (Balanced)`).
- `Get-MpComputerStatus`: đọc thành công không Admin (`RealTimeProtectionEnabled = True` -> `av_realtime = "on"`). Không thay đổi cấu hình Defender.
