# Báo cáo Baseline Hiệu năng — S00 (`pc-chinh`)

- **Bước:** `S00 — Baseline và đo lường` (Chế độ Gọn · Báo cáo cổng G4)
- **Ngày đo:** 2026-11-11
- **Nhãn máy (`machine_label`):** `pc-chinh` (chạy dưới quyền Standard User, không Admin, Windows Defender bật)
- **Phiên bản đo:** `MyOffice v1.0.0` (commit đo thực tế `49c7ca3`; bản vá median/restart sau đo tại `84b60fe`)
- **Bộ dữ liệu hợp nhất đã kiểm chuẩn:** `bench-out/bench-pc-chinh-merged.json` (gộp từ `bench-pc-chinh-A-cold-20261111-153053.json` và `bench-pc-chinh-20261111-153555.json` qua `cargo xtask bench-validate --merge`)

---

## 1. Cấu hình máy & Môi trường đo

| Thông số | Giá trị đo được |
|---|---|
| Hệ điều hành | `Microsoft Windows 11 Home Single Language (10.0.26200)` |
| CPU | `13th Gen Intel(R) Core(TM) i5-1334U` (10 physical / 12 logical cores) |
| RAM | `16068.7 MB` (~15.7 GB) |
| Ổ đích quét (`C:`) | `NTFS`, `nvme`, tổng `357.32 GB`, đã dùng `269.85–269.86 GB` |
| Quy mô cây quét `C:` | `1,457,478 – 1,473,891` tệp · `221,210 – 221,448` thư mục · `~242.6 – 244.3 GB` · `558–560` lỗi truy cập hệ thống |
| Power Plan / Defender | `Balanced` / `av_realtime = on` |
| Chi phí tiến trình đo (`sampler_overhead`) | `cpu_avg_pct = 0.96–1.16%` · `ram_mb = 102.85–103.39 MB` |

---

## 2. Tổng hợp số liệu theo Kịch bản (`A..E`)

> Bảng dưới lấy từ `summary` đã tính lại chính xác theo trung vị chuẩn trên `bench-pc-chinh-merged.json`. Với kịch bản `A`, bảng tách riêng lần `cold` đơn lẻ và nhóm `warm` (2 lần) để trả lời câu hỏi về cache Windows.

| Kịch bản | Lượt đạt | Thời gian phản hồi đầu (`t_first_feedback_ms`) | Tổng thời gian quét / Treemap (median, `[min .. max]`) | RAM Private đỉnh (median, MB) | Working Set đỉnh (median, MB) | CPU TB / Đỉnh (median, %) | Đọc đĩa vật lý (median, MB) | Đĩa bận TB / Reads/s đỉnh (median) |
|---|---|---|---|---|---|---|---|---|
| **A (cold — sau reboot)** | `1/1` | `18 ms` | **`47,550 ms`** (47.55s) | `234.15 MB` | `473.88 MB` | `10.03%` / `54.15%` | `1,316.17 MB` | `68.96%` / `27,437/s` |
| **A (warm — 2 lượt)** | `2/2` | `20 ms` (`6..34`) | **`19,829 ms`** (`10,263..29,395`) | `252.23 MB` | `480.40 MB` | `8.76%` / `61.60%` | `980.77 MB` | `35.94%` / `15,397/s` |
| **A (gộp 3 lượt cold+warm)** | `3/3` | `18 ms` (`6..34`) | **`29,395 ms`** (`10,263..47,550`) | `240.46 MB` | `473.88 MB` | `9.76%` / `55.72%` | `1,316.17 MB` | `37.28%` / `21,934/s` |
| **B (quét lại cùng phiên)** | `2/3` *(1)* | `26 ms` (`25..27`) | **`76,356 ms`** (`65,798..86,914`) | `230.01 MB` | `454.48 MB` | `4.04%` / `96.52%` | `4,299.01 MB` | `34.78%` / `6,600.5/s` |
| **C (khởi động lại rồi quét)** | `3/3` | `11 ms` (`9..13`) | **`34,288 ms`** (`26,535..53,808`) | `238.21 MB` | `449.44 MB` | `8.32%` / `100.00%` | `422.29 MB` | `29.19%` / `1,591/s` |
| **D (Treemap khung đầu)** | `3/3` | `—` | **`300 ms`** (`270..341`) *(2)* | `229.11 MB` | `446.19 MB` | `10.21%` / `100.00%` | `734.80 MB` | `80.48%` / `3,620/s` |
| **E (rảnh 60s nền)** | `3/3` | `—` | `60,000 ms` (cửa sổ đo) | **`187.08 MB`** | `387.98 MB` | `0.25%` / `3.90%` | `1,055.86 MB` *(3)* | `100.00%` / `4,834/s` *(3)* |

*(1) Lượt `B-2` có `status = "failed"` (`notes: "Ung dung bi dong dot ngot trong luc do."`, đạt đỉnh `266.45 MB` Private Bytes trước khi thoát). Lượt `B-3` chạy sau khi harness tự khởi động lại app.*
*(2) Chỉ số của D là `t_treemap_ready_ms` tính từ `scan_done` đến `treemap_ready`. Trường `ui_janky`: 2 lượt đầu là `"unknown"` (nhấn Enter mặc định), lượt 3 ghi nhận `"no"`.*
*(3) Bộ đếm `PhysicalDisk` đo hoạt động đĩa cấp hệ thống toàn ổ vật lý (bao gồm tác vụ nền Windows/Defender); CPU của riêng cây tiến trình MyOffice ở E chỉ `0.21–0.54%`.*

### So sánh nhanh `A (cold)` vs `A (warm)` (`cargo xtask bench-compare`)

| Chỉ số | `A (cold)` | `A (warm median)` | Chênh lệch | % thay đổi |
|---|---:|---:|---:|---:|
| `t_scan_total_ms` | `47,550.00` | `19,829.00` | `-27,721.00` | **`-58.30%`** |
| `disk_read_mb_total` | `1,316.17` | `980.77` | `-335.40` | `-25.48%` |
| `disk_active_pct_avg` | `68.96` | `35.94` | `-33.02` | `-47.88%` |
| `disk_reads_per_sec_peak` | `27,437.00` | `15,397.00` | `-12,040.00` | `-43.88%` |
| `ram_private_peak_mb_total` | `234.15` | `252.23` | `+18.08` | `+7.72%` |

---

## 3. Trả lời 4 câu hỏi Baseline của Spec S00

1. **Quét lần hai nhanh hơn nhờ bộ nhớ đệm Windows hay nhờ app?**
   - **Nhờ bộ nhớ đệm hệ điều hành Windows (file-system/MFT cache), không phải nhờ app.** App hiện tại chưa có index hay cache bền vững: khi **khởi động lại app hoàn toàn** (`C warm`), thời gian quét giảm xuống `26,535–53,808 ms` (median `34,288 ms`, lượng đọc đĩa vật lý giảm còn `422.29 MB` so với `1,316.17 MB` lúc `cold`). Ngược lại, khi quét lại **ngay trong cùng phiên** (`B`), app vẫn phải duyệt lại toàn bộ ~`1.46M–1.47M` tệp từ API hệ điều hành (`65,798–86,914 ms`) mà không tái sử dụng kết quả cũ.
2. **Điểm nghẽn là đĩa, CPU hay RAM?**
   - **Nghẽn I/O đĩa ở lượt `cold` & nghẽn duyệt cây / dựng cấu trúc đồng bộ khi `warm`:**
     - Lúc `cold`, ổ NVMe phải xử lý tới `27,437 reads/s` (`disk_active_pct_avg = 68.96%`, đọc `1.32 GB` metadata), trong khi CPU TB toàn kỳ chỉ `10.03%` (đỉnh `54.15%`).
     - Lúc `warm` (`C`, `D`), khi OS cache đã sẵn sàng, CPU chạm đỉnh `100.00%` trong các pha gom/truyền cây JSON qua IPC sang WebView2.
     - RAM (`~230–266 MB` / `16 GB`) **không** chạm trần bộ nhớ hệ thống, nhưng quét lại trong cùng phiên dài cho thấy rủi ro ổn định (`B-2` đóng app đột ngột).
3. **RAM đỉnh (gồm cả WebView2) là bao nhiêu và có tăng theo số tệp không?**
   - **Khi rảnh (`E`):** median `187.08 MB` Private Bytes (`387.98 MB` Working Set), trong đó tiến trình Rust `myoffice` chỉ `5.38–5.91 MB`, còn lại ~`97%` nằm ở 6 tiến trình `msedgewebview2` (renderer chính ~`88.85–98.45 MB`).
   - **Khi quét `~1.46M` tệp:** Private Bytes đỉnh tăng thêm **`+42 đến +79 MB`**, đạt median `229.11–240.46 MB` và cực đại quan sát **`266.45 MB`** (`B-2`, Working Set đỉnh `499.81 MB` ở `A-2`). Tiến trình `myoffice` tăng từ `~5.6 MB` lên `18.2–30.9 MB` khi dựng cây quét. Không ghi nhận rò rỉ tăng vọt giữa `C` và `D`, nhưng giữ state lớn rồi quét lại (`B`) làm tổng đọc đĩa và dao động tài nguyên tăng mạnh.
4. **Treemap có chậm hoặc giật sau khi quét xong không?**
   - Khung đầu Treemap vẽ khá nhanh sau `scan_done`: **`270–341 ms` (median `300 ms`)**, người đo ghi nhận không giật (`ui_janky = "no"` ở lượt 3; 2 lượt đầu giữ mặc định `"unknown"`). Tuy nhiên, mốc `t_treemap_ready_ms` mới đo thời gian ra khung đầu; độ mượt khi zoom/di chuyển sâu trên `1.46M` nút sẽ được đánh giá riêng nếu nâng cấp render.

---

## 4. Đề xuất mục tiêu định lượng cho S01–S03 (Tham khảo đóng băng S01)

Dựa trên nền đo thật trên NVMe `1.46M` tệp (`pc-chinh`), đề xuất ngưỡng kiểm chứng cho các bước tối ưu tiếp theo:
- **S01 (MFT/USN & Index SQLite — khởi tạo lần đầu `cold`):** Quét toàn ổ `C:` `cold` giảm từ `47.55s` xuống **`<= 15s`** (giảm `>= 68%`), không đóng app đột ngột ở mọi lượt lặp (`runs_ok = 3/3`).
- **S02 (Delta / Incremental Rescan sau `warm` hoặc mở lại app `C`):** Cập nhật thay đổi hoặc tải từ index trong **`<= 3s`** (so với median hiện tại `34.29s` ở `C` và `76.36s` ở `B`).
- **S03 (Kiểm soát RAM & ổn định WebView2):** Giữ `ram_private_peak_mb_total` khi quét/hiển thị **`<= 280 MB`** (ổn định không vượt baseline + chi phí index SQLite/pagination) và tỷ lệ sập giữa phiên bằng `0%`.

---

## 5. Tổng hợp Tiêu chí Nghiệm thu S00 (`S00-AC-01` .. `S00-AC-08`)

| Mã | Trạng thái | Bằng chứng xác minh |
|---|---|---|
| `S00-AC-01` | **ĐẠT** | `tools/bench/run-bench.ps1` chạy hoàn chỉnh dưới Standard User, bắt đúng `myoffice` + 6 `msedgewebview2`, CIM đĩa vật lý, `powercfg`, Defender read-only, exit `0`. |
| `S00-AC-02` | **ĐẠT** | Contract `docs/03-contracts/bench-schema.md` + `cargo xtask bench-validate` PASS các test `s00_ac_02_*` và xác nhận `VALID` cả tệp `cold`, `warm` và `merged`. |
| `S00-AC-03` | **ĐẠT** | Instrumentation chỉ ghi khi đặt `MYOFFICE_BENCH=1`; unit test `s00_ac_03_disabled_creates_no_log_file` và `s00_ac_03_enabled_writes_sanitized_json_lines` PASS. |
| `S00-AC-04` | **ĐẠT** | Thu đủ 5 kịch bản `A (cold + warm)`, `B`, `C`, `D`, `E` trên PC thật (`15` lượt tổng cộng; `14 ok`, ghi nhận trung thực `B-2` `failed`). |
| `S00-AC-05` | **ĐẠT** | `cargo xtask bench-compare` xuất bảng chênh lệch tuyệt đối và `%` (`A cold` vs `A warm`: `-58.30%`), test `s00_ac_05_compare_outputs_abs_and_pct_deltas` PASS. |
| `S00-AC-06` | **ĐẠT** | Báo cáo `docs/05-reports/S00-baseline-pc-chinh.md` trả lời đầy đủ 4 câu hỏi và đề xuất mục tiêu cho S01–S03. |
| `S00-AC-07` | **ĐẠT** | Không chứa đường dẫn tệp người dùng, hostname hay username trong JSON lẫn báo cáo; test `s00_ac_07_rejects_private_paths_username_or_hostname` và `bench-validate` PASS. |
| `S00-AC-08` | **ĐẠT** | `cargo xtask check` xanh, cập nhật `docs/STATE.md` và `docs/08-session-log/2026-11-11-antigravity-gemini.md`. |
