# Hướng dẫn Đo Baseline MyOffice (`tools/bench`)

Tài liệu hướng dẫn chạy benchmark thực tế trên PC Windows theo Spec `S00` (không yêu cầu quyền Administrator, không tắt Windows Defender, chỉ đọc số liệu hiệu năng).

---

## 1. Chuẩn bị trước khi đo

1. Đứng tại thư mục gốc repo `D:\SEMAS\myoffice` và kiểm tra nhánh `step/S00-baseline`.
2. Build bản ứng dụng **release** (để WebView2 nhúng sẵn giao diện `dist/` và chạy đúng cây tiến trình):
   ```powershell
   npm run build
   npx tauri build --no-bundle
   ```
   Binary sẽ được tạo tại `target\release\myoffice.exe` (hoặc `src-tauri\target\release\myoffice.exe`).
3. Đóng mọi cửa sổ `MyOffice` đang mở, đóng bớt các phần mềm nặng, không để máy ngủ và cắm sạc nếu dùng laptop.
4. Kiểm tra nhanh điều kiện máy trước khi chạy thật:
   ```powershell
   powershell -ExecutionPolicy Bypass -File tools/bench/run-bench.ps1 -MachineLabel pc-chinh -SelfCheck
   ```

---

## 2. Quy trình chạy Baseline đầy đủ (Mục 14)

### Bước A — Lần `cold` (1 lần ngay sau khi khởi động lại Windows)
1. Khởi động lại máy Windows, đợi hệ thống ổn định khoảng 1 phút, không mở app nặng.
2. Chạy lệnh:
   ```powershell
   powershell -ExecutionPolicy Bypass -File tools/bench/run-bench.ps1 -Scenario A -CacheState cold -MachineLabel pc-chinh -OutDir bench-out
   ```
3. Làm theo hướng dẫn trên terminal: vào tab **OmniCleaner → Cây Thư Mục** và bấm **Quét Cây Thư Mục C:\**.

### Bước B — Các lần `warm` (chạy tiếp tục không cần khởi động lại)
Chạy một lệnh cho toàn bộ kịch bản còn lại (`A` 2 lần warm, `B` 3 lần quét lại cùng phiên, `C` 3 lần khởi động lại app quét tiếp, `D` 3 lần đo Treemap + hỏi `ui_janky`, `E` 3 lần app rảnh 60s):
```powershell
powershell -ExecutionPolicy Bypass -File tools/bench/run-bench.ps1 -Scenario all -CacheState warm -MachineLabel pc-chinh -OutDir bench-out
```

---

## 3. Kiểm tra & Gộp kết quả

1. Kiểm tra tính hợp lệ schema v1 từng tệp hoặc gộp bản `cold` + `warm` thành một tệp tổng hợp:
   ```powershell
   cargo xtask bench-validate bench-out/bench-pc-chinh-A-cold-*.json bench-out/bench-pc-chinh-*.json --merge bench-out/bench-pc-chinh-merged.json
   ```
2. So sánh hai kết quả (tuyệt đối và `%`):
   ```powershell
   cargo xtask bench-compare bench-out/truoc.json bench-out/sau.json
   ```

---

## 4. Lưu ý về chỉ số RAM & Mã thoát

- **RAM chính (`ram_private_peak_mb_total`):** Dùng tổng `PrivateMemorySize64` của `myoffice.exe` và toàn bộ tiến trình con (`msedgewebview2.exe`) để **không tính trùng** bộ nhớ chia sẻ. Giá trị này có thể khác cột *Memory* trong Task Manager (`WorkingSet` tham khảo được ghi riêng tại `ram_working_set_peak_mb_total`).
- **Mã thoát của `run-bench.ps1`:**
  - `0`: Thành công
  - `2`: Điều kiện đầu vào chưa đạt (thiếu `-MachineLabel`, app đang mở sẵn, không tìm thấy `.exe`, hoặc phát hiện nguy cơ rò rỉ thông tin riêng tư)
  - `3`: Quá thời gian chờ (`-TimeoutMin`)
  - `4`: Log thiếu mốc sự kiện bắt buộc
