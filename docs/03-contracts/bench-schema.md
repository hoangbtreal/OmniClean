# Contract: `bench-result.json` phiên bản 1 (`bench-schema`)

- **Trạng thái:** Hiệu lực (S00-T01 · 2026-11-11)
- **Định dạng:** JSON UTF-8, mọi khóa dạng `snake_case` tiếng Anh.
- **Mục đích:** Chuẩn hóa dữ liệu đo lường giữa `tools/bench/run-bench.ps1` và `cargo xtask bench-validate` / `cargo xtask bench-compare`.

---

## 1. Cấu trúc gốc (`bench-result.json`)

| Nhóm | Trường | Kiểu JSON | Bắt buộc | Quy tắc / Ghi chú |
|---|---|---|---|---|
| Gốc | `schema_version` | number (int) | Có | Cố định `1` |
| Gốc | `run_id` | string | Có | Định dạng `YYYYMMDD-HHMMSS` |
| Gốc | `created_at` | number (`i64`) | Có | Số giây Unix UTC |
| Gốc | `machine_label` | string | Có | Nhãn do người dùng đặt; không chứa hostname hay Windows username |
| `app` | `app.name` | string | Có | Tên ứng dụng (`"MyOffice"`) |
| `app` | `app.version` | string | Có | Phiên bản gói (từ `tauri.conf.json` / `Cargo.toml`) |
| `app` | `app.git_commit` | string | Có | Mã commit rút gọn trên nhánh đo |
| `machine` | `machine.os_version` | string | Có | Phiên bản Windows (không chứa tên máy/user) |
| `machine` | `machine.cpu_model` | string | Có | Tên model CPU |
| `machine` | `machine.cpu_cores_physical` | number (int) | Có | `> 0` |
| `machine` | `machine.cpu_cores_logical` | number (int) | Có | `>= cpu_cores_physical` |
| `machine` | `machine.ram_total_mb` | number | Có | `> 0` |
| `machine` | `machine.disk_type` | string | Có | Enum: `"ssd" \| "hdd" \| "nvme" \| "unknown"` |
| `machine` | `machine.fs` | string | Có | Hệ thống tệp của `C:` (ví dụ `"NTFS"`) |
| `machine` | `machine.volume_total_gb` | number | Có | Tổng dung lượng ổ `C:` (GB) |
| `machine` | `machine.volume_used_gb` | number | Có | Dung lượng đã dùng ổ `C:` (GB) |
| `machine` | `machine.power_plan` | string | Có | Tên Power Plan hiện hành |
| `machine` | `machine.av_realtime` | string | Có | Enum: `"on" \| "off" \| "unknown"` (chỉ đọc Defender, không đổi cài đặt) |
| `runs` | `runs[]` | array | Có | Mảng tối thiểu 1 phần tử |
| `summary` | `summary.<A..E>` | object | Có | Tổng hợp theo từng kịch bản xuất hiện trong `runs[]` |
| `sampler_overhead` | `sampler_overhead` | object | Có | Chi phí của tiến trình script đo |

---

## 2. Cấu trúc phần tử trong `runs[]`

| Trường | Kiểu JSON | Bắt buộc | Quy tắc / Ghi chú |
|---|---|---|---|
| `scenario` | string | Có | Enum: `"A" \| "B" \| "C" \| "D" \| "E"` |
| `run_index` | number (int) | Có | Thứ tự lần chạy trong kịch bản (`>= 1`) |
| `status` | string | Có | Enum: `"ok" \| "failed" \| "timeout"` |
| `cache_state` | string | Có | Enum: `"cold" \| "warm" \| "unknown"` |
| `t_first_feedback_ms` | number | Khi `scenario` ∈ `{A, B, C}` & `status == "ok"` | `ts(scan_first_progress) - ts(scan_requested)` (`>= 0`) |
| `t_scan_total_ms` | number | Khi `scenario` ∈ `{A, B, C}` & `status == "ok"` | `ts(scan_done) - ts(scan_requested)` (`>= 0`) |
| `t_treemap_ready_ms` | number | Khi `scenario == "D"` & `status == "ok"` | `ts(treemap_ready) - ts(scan_done)` (`>= 0`) |
| `entries_files` | number (int) | Khi `scenario` ∈ `{A, B, C}` & `status == "ok"` | Số tệp quét được |
| `entries_dirs` | number (int) | Khi `scenario` ∈ `{A, B, C}` & `status == "ok"` | Số thư mục quét được |
| `bytes_total` | number (int) | Khi `scenario` ∈ `{A, B, C}` & `status == "ok"` | Tổng byte báo cáo |
| `errors_count` | number (int) | Khi `scenario` ∈ `{A, B, C}` & `status == "ok"` | Số lỗi truy cập/đọc gặp phải khi quét |
| `ram_private_peak_mb_total` | number | Có | Chỉ số RAM chính: tổng Private Bytes đỉnh của app + tiến trình con (`>= 0`) |
| `ram_working_set_peak_mb_total` | number | Có | Tham khảo: tổng WorkingSet64 đỉnh (`>= 0`; có thể tính trùng trang dùng chung) |
| `ram_by_process` | array | Có | Mảng `{ "name": string, "pid": number, "private_peak_mb": number }` (tách rõ app và `msedgewebview2`) |
| `cpu_avg_pct` | number | Có | Chuẩn hóa theo `cpu_cores_logical`, trong `[0, 100]` |
| `cpu_peak_pct` | number | Có | Chuẩn hóa theo `cpu_cores_logical`, trong `[0, 100]` |
| `disk_read_mb_total` | number | Có | Tổng MB đọc trên đĩa vật lý chứa ổ `C:` (`>= 0`) |
| `disk_active_pct_avg` | number | Có | `%` hoạt động trung bình của đĩa vật lý chứa `C:` (`0..100`) |
| `disk_reads_per_sec_peak` | number | Có | Đỉnh `DiskReadsPersec` trên đĩa vật lý chứa `C:` (`>= 0`) |
| `ui_janky` | string | Khi `scenario == "D"` | Enum: `"yes" \| "no" \| "unknown"` (người chạy nhập khi script hỏi) |
| `notes` | string | Không | Ghi chú tùy chọn (ví dụ Defender chạy nền lệch số đo) |

---

## 3. Cấu trúc `summary` và `sampler_overhead`

### 3.1 `summary.<SCENARIO>` (cho mỗi kịch bản `A..E` có trong `runs[]`)
Mỗi đối tượng kịch bản gồm:
- `runs_total`: number (int)
- `runs_ok`: number (int)
- `median`: object chứa trung vị các chỉ số chính có ở kịch bản đó (`t_first_feedback_ms`, `t_scan_total_ms`, `t_treemap_ready_ms`, `ram_private_peak_mb_total`, `ram_working_set_peak_mb_total`, `cpu_avg_pct`, `cpu_peak_pct`, `disk_read_mb_total`, `disk_active_pct_avg`, `disk_reads_per_sec_peak`)
- `min`: object cùng bộ khóa với `median`
- `max`: object cùng bộ khóa với `median`

*(Khi kịch bản chưa có lượt `status == "ok"`, `median`/`min`/`max` có thể rỗng `{}` nhưng phải đủ khóa `runs_total`, `runs_ok`.)*

### 3.2 `sampler_overhead`
- `cpu_avg_pct`: number (`>= 0`, `<= 100`)
- `ram_mb`: number (`>= 0`)

---

## 4. Contract Log Instrumentation (`MYOFFICE_BENCH=1`)

Khi đặt đồng thời `MYOFFICE_BENCH=1` và `MYOFFICE_BENCH_LOG=<đường dẫn tệp>`, ứng dụng ghi mỗi sự kiện trên một dòng JSON (JSON Lines) với timestamp `ts_ms` (`i64` mili giây Unix UTC):

| `event` | Nguồn phát | Trường dữ liệu cho phép |
|---|---|---|
| `app_ready` | Frontend / App mount | không |
| `scan_requested` | Frontend trước lệnh quét | `target` (chỉ ký tự ổ, ví dụ `"C:"`) |
| `scan_first_progress` | Rust (`scan_disk_tree`) | không |
| `scan_done` | Rust (`scan_disk_tree`) | `entries_files`, `entries_dirs`, `bytes_total`, `errors_count` |
| `treemap_ready` | Frontend (`TreemapCanvas` khung đầu) | không |

Khi **không** đặt `MYOFFICE_BENCH=1`: ứng dụng không tạo/mở tệp log và không thay đổi hành vi/giao diện.

---

## 5. Quy tắc Riêng tư & Mã thoát Script

1. **Riêng tư bắt buộc (`S00-AC-07`):** Toàn bộ tệp `bench-result.json` và báo cáo S00 **tuyệt đối không** chứa đường dẫn tệp (`C:\Users\...`, `D:\...`), tên tệp, tên thư mục, hostname (`$env:COMPUTERNAME`) hoặc Windows username (`$env:USERNAME`). `ram_by_process[].name` chỉ giữ tên tiến trình (ví dụ `"myoffice"`, `"msedgewebview2"`).
2. **Mã thoát `run-bench.ps1`:**
   - `0`: Thành công
   - `2`: Điều kiện tiên quyết không đạt (ví dụ thiếu `-MachineLabel`, app đang chạy sẵn, không tìm thấy binary app, ổ ghi không hợp lệ)
   - `3`: Hết thời gian (`-TimeoutMin`)
   - `4`: Log instrumentation thiếu mốc sự kiện bắt buộc
