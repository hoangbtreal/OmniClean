# Spec S00 — Baseline và đo lường

Phiên bản 1 · Trạng thái: **Draft** · 11/11/2026 · Chế độ quy trình: **GỌN** (cổng G2 và G4)

**Điều kiện đóng băng (G2):** Bước 0 đã qua G5, và `B0-survey.md` cho biết vị trí code quét và code Treemap để điền danh sách tệp được phép sửa. Trước đó Antigravity chỉ đọc, chưa làm.

```
---
id: S00
version: 1
status: draft
depends_on: [B0]
mode: lean
acceptance: [S00-AC-01, S00-AC-02, S00-AC-03, S00-AC-04, S00-AC-05, S00-AC-06, S00-AC-07, S00-AC-08]
files_allowed:
  - tools/bench/**
  - xtask/src/bench.rs
  - docs/03-contracts/bench-schema.md
  - docs/05-reports/S00-*
  - <tệp chứa lệnh quét hiện tại, điền từ B0-survey>
  - <tệp frontend vẽ Treemap, điền từ B0-survey>
files_forbidden:
  - mọi tệp khác của code hiện có
invariants: [5, 7]
---
```

## 1. Mục tiêu

Có số liệu «trước» thật trên máy của Bùi để: (a) biết app nặng ở đâu, (b) chốt mục tiêu cho S01 đến S03, (c) so sánh mọi bước sau theo cùng một cách.

Baseline phải trả lời được bốn câu hỏi:

1. Quét lần hai có nhanh hơn lần một không, và nhanh nhờ **bộ nhớ đệm của Windows** hay nhờ app? (Windows tự giữ dữ liệu thư mục trong RAM nên lần hai thường nhanh hơn dù app không có index.)
2. Điểm nghẽn là đĩa, CPU hay RAM?
3. RAM đỉnh, **gồm cả WebView2**, là bao nhiêu và có tăng theo số tệp không?
4. Treemap có chậm hoặc giật sau khi quét xong không?

## 2. Phạm vi

**Làm:**

- Script đo `tools/bench/run-bench.ps1`.
- Instrumentation tối thiểu trong app (ghi mốc thời gian), **chỉ bật khi có biến môi trường**.
- Trong `xtask`: `bench-validate` (kiểm tra kết quả đúng schema) và `bench-compare` (so hai kết quả).
- Contract schema kết quả, chạy baseline thật, báo cáo.

**Không làm:**

- Không tối ưu gì. Không đổi hành vi hay giao diện khi không bật đo.
- Không thêm dependency. Không đọc nội dung tệp người dùng. Không cần quyền Admin.
- Không tắt Windows Defender hay thay đổi cài đặt hệ thống.

## 3. Phụ thuộc

B0 qua G5; `B0-survey.md`; một PC Windows của Bùi có ổ C: dùng NTFS.

## 4. Thiết kế ngắn

```
run-bench.ps1  ── khởi chạy app với biến môi trường ──► App ghi mốc sự kiện (JSON lines)
     │
     ├─ lấy mẫu mỗi 500 ms: RAM/CPU của app + tiến trình con, thông số đĩa
     └─ ghép mốc sự kiện + mẫu ──► bench-result.json (schema v1)
                                       │
                          cargo xtask bench-validate / bench-compare
```

**Biến môi trường** (không đặt thì app không ghi gì, không tạo tệp):

- `MYOFFICE_BENCH=1`: bật đo.
- `MYOFFICE_BENCH_LOG=<đường dẫn tệp>`: nơi ghi mốc sự kiện.

**Phần app ghi (mỗi dòng một JSON, giờ là mili giây Unix để ghép với script):**

| Sự kiện | Khi nào | Dữ liệu kèm |
| --- | --- | --- |
| `app_ready` | App sẵn sàng nhận thao tác | không |
| `scan_requested` | Người dùng bấm quét | đích quét (chỉ chữ ổ, ví dụ C:) |
| `scan_first_progress` | Lần đầu UI nhận tiến độ | không |
| `scan_done` | Quét xong | số tệp, số thư mục, tổng byte, số lỗi |
| `treemap_ready` | Treemap vẽ xong khung đầu | không |

Các mốc phát sinh ở frontend (`scan_requested`, `treemap_ready`) gửi qua một lệnh Tauri `bench_mark(event)`. Lệnh này **không làm gì** khi `MYOFFICE_BENCH` chưa đặt. Các mốc phát sinh ở Rust ghi trực tiếp.

## 5. Contract: `bench-result.json` phiên bản 1

Lưu tại `docs/03-contracts/bench-schema.md`. Khóa JSON dùng tiếng Anh dạng `snake_case`.

| Nhóm | Trường | Kiểu | Bắt buộc | Ghi chú |
| --- | --- | --- | --- | --- |
| gốc | `schema_version` | số | có | = 1 |
| gốc | `run_id` | chuỗi | có | dạng `YYYYMMDD-HHMMSS` |
| gốc | `created_at` | i64 | có | giây Unix UTC |
| gốc | `machine_label` | chuỗi | có | Bùi tự đặt, **không dùng tên máy hay tên người dùng Windows** |
| `app` | `name`, `version`, `git_commit` | chuỗi | có |  |
| `machine` | `os_version`, `cpu_model` | chuỗi | có |  |
| `machine` | `cpu_cores_physical`, `cpu_cores_logical`, `ram_total_mb` | số | có |  |
| `machine` | `disk_type` | `ssd`, `hdd`, `nvme`, `unknown` | có |  |
| `machine` | `fs`, `volume_total_gb`, `volume_used_gb` | chuỗi/số | có |  |
| `machine` | `power_plan`, `av_realtime` | chuỗi; `on`, `off`, `unknown` | có | trạng thái Defender chỉ đọc, không đổi |
| `runs[]` | `scenario` | `A`, `B`, `C`, `D`, `E` | có | mục 6 |
| `runs[]` | `run_index`, `status` | số; `ok`, `failed`, `timeout` | có |  |
| `runs[]` | `cache_state` | `cold`, `warm`, `unknown` | có |  |
| `runs[]` | `t_first_feedback_ms` | số | A, B, C | từ `scan_requested` đến `scan_first_progress` |
| `runs[]` | `t_scan_total_ms` | số | A, B, C | từ `scan_requested` đến `scan_done` |
| `runs[]` | `t_treemap_ready_ms` | số | D | từ `scan_done` đến `treemap_ready` |
| `runs[]` | `entries_files`, `entries_dirs`, `bytes_total`, `errors_count` | số | A, B, C |  |
| `runs[]` | `ram_private_peak_mb_total` | số | có | **chỉ số RAM chính**: tổng Private Bytes đỉnh của app và mọi tiến trình con |
| `runs[]` | `ram_working_set_peak_mb_total` | số | có | tham khảo; gồm trang dùng chung nên có thể tính trùng |
| `runs[]` | `ram_by_process[]` | mảng `{name, pid, private_peak_mb}` | có | tách app và `msedgewebview2` |
| `runs[]` | `cpu_avg_pct`, `cpu_peak_pct` | số | có | chuẩn hóa theo số nhân logic, 0 đến 100 |
| `runs[]` | `disk_read_mb_total`, `disk_active_pct_avg`, `disk_reads_per_sec_peak` | số | có | của đĩa vật lý chứa ổ C: |
| `runs[]` | `ui_janky` | `yes`, `no`, `unknown` | D | người chạy ghi nhận khi script hỏi |
| `runs[]` | `notes` | chuỗi | không |  |
| `summary` | theo từng kịch bản: median, min, max của các chỉ số chính |  | có |  |
| `sampler_overhead` | `cpu_avg_pct`, `ram_mb` | số | có | chi phí của chính script đo |

**Quy tắc riêng tư:** kết quả **không chứa tên tệp, tên thư mục, tên máy hay tên người dùng**. Chỉ có số liệu. Để Bùi gửi đi đúng chỗ an toàn.

## 6. Hành vi script và kịch bản

**Cách gọi:**

```
powershell -ExecutionPolicy Bypass -File tools/bench/run-bench.ps1 -Scenario all -MachineLabel pc-chinh -OutDir bench-out
```

| Tham số | Ý nghĩa | Mặc định |
| --- | --- | --- |
| `-Scenario` | `A`, `B`, `C`, `D`, `E` hoặc `all` | `all` |
| `-MachineLabel` | nhãn máy do người dùng đặt | bắt buộc |
| `-OutDir` | nơi ghi kết quả | `bench-out` |
| `-CacheState` | `cold` (vừa khởi động lại máy), `warm`, `unknown` | `unknown` |
| `-AppPath` | đường dẫn app | tự tìm; nếu không thấy thì báo lỗi rõ |
| `-SampleMs` | chu kỳ lấy mẫu | 500 |
| `-TimeoutMin` | thời gian tối đa mỗi lần | 30 |

**Môi trường:** Windows PowerShell 5.1 trở lên, **không cần Admin**; nếu đang chạy Admin thì cảnh báo nhưng vẫn chạy.

**Quy trình mỗi lần chạy:** kiểm tra điều kiện (app chưa chạy, đủ chỗ ghi) → ghi thông tin máy → khởi chạy app với biến môi trường → in hướng dẫn ngắn cho người dùng thao tác (ví dụ «bấm Quét C: bây giờ») → lấy mẫu liên tục → phát hiện kết thúc kịch bản khi thấy sự kiện kết thúc trong log hoặc hết thời gian → ghi kết quả.

**Mã thoát:** 0 thành công; 2 điều kiện không đạt; 3 hết thời gian; 4 log thiếu mốc bắt buộc.

**Kịch bản:**

| Mã | Nội dung | Số lần | Sự kiện kết thúc |
| --- | --- | --- | --- |
| A | App mới mở, quét ổ C: lần đầu | 1 lần `cold` + 2 lần `warm` | `scan_done` |
| B | Quét lại ổ C: ngay sau A, cùng phiên | 3 | `scan_done` |
| C | Đóng app, mở lại, quét lần nữa (kiểm tra có lưu kết quả giữa các phiên không) | 3 | `scan_done` |
| D | Sau khi quét xong: thời gian vẽ Treemap và có giật không | 3 | `treemap_ready` |
| E | App rảnh 60 giây sau khi mở (RAM nền) | 3 | đủ 60 giây |

**Định nghĩa `cold`:** ngay sau khi khởi động lại máy, chưa mở gì nặng. Vì khởi động lại phá phiên script, lần `cold` chạy riêng: `-Scenario A -CacheState cold`, rồi các lần còn lại chạy tiếp với `-CacheState warm`. Script gộp nhiều tệp kết quả bằng `bench-validate` hoặc lệnh gộp đơn giản trong xtask.

**Cách đo từng chỉ số (quyết định đã chọn):**

- **Tiến trình:** `Get-Process` cho `PrivateMemorySize64`, `WorkingSet64`, `TotalProcessorTime`. Cây tiến trình xây từ PID app và các tiến trình con (qua CIM `Win32_Process`, trường cha), dựng lại mỗi mẫu vì tiến trình con xuất hiện và mất liên tục.
- **CPU:** Δ `TotalProcessorTime` chia (Δ thời gian thực nhân số nhân logic), đổi ra phần trăm.
- **Đĩa:** dùng lớp CIM `Win32_PerfFormattedData_PerfDisk_PhysicalDisk` (tên lớp và thuộc tính không đổi theo ngôn ngữ Windows). **Không dùng** `Get-Counter` hoặc `typeperf` vì tên bộ đếm bị dịch trên Windows tiếng Việt, sẽ lỗi.
- **RAM chính = Private Bytes**, vì không tính trùng trang dùng chung giữa các tiến trình. Con số này có thể khác cột «Memory» trong Task Manager; ghi chú trong báo cáo để tránh nhầm.

## 7. Biên và xử lý lỗi

- **Windows Defender quét nền** làm lệch kết quả: chỉ ghi nhận trạng thái (`av_realtime`), không tắt. Nếu hai lần cùng điều kiện lệch nhiều, ghi vào `notes`.
- **Tiến trình WebView2 không nằm trong cây con của app:** fallback bằng tên tiến trình `msedgewebview2` kết hợp thư mục dữ liệu của app; ghi rõ giới hạn trong báo cáo. Xem câu hỏi mở 1.
- **App đóng đột ngột giữa lần chạy:** đánh dấu `status=failed`, ghi lại và tiếp tục lần sau.
- **Lỗi khi quét** (tệp khóa, đường dẫn dài, không đủ quyền đọc): app xử lý như hiện có; bench chỉ đếm vào `errors_count`.
- **Không tìm thấy app hoặc log thiếu mốc:** thoát với mã lỗi 2 hoặc 4 kèm thông báo tiếng Việt dễ hiểu.
- **Đồng hồ đổi giữa lần chạy:** dùng thời gian Unix mili giây cho cả hai bên; đo khoảng cách trong cùng một phiên, không so tuyệt đối giữa các máy.

## 8. An toàn

- **Bất biến 5:** script và app không đòi Admin.
- **Bất biến 7:** đây chính là bước tạo số đo máy thật.
- **Chỉ đọc:** script không xóa, không ghi đè, không ghi ra ngoài `-OutDir`. Không truy cập mạng.
- **Riêng tư:** kết quả không chứa định danh cá nhân (mục 5).
- **Instrumentation tắt mặc định:** test tự động phải chứng minh không đặt biến thì không tạo tệp và không đổi hành vi.

## 9. Chi phí của bộ đo

Script tự đo CPU và RAM của chính nó (`sampler_overhead`). Mục tiêu đề xuất: CPU trung bình dưới 1% (**cần đo**). Nếu vượt, tăng `-SampleMs`. Bộ đo không được làm chậm app đến mức làm sai số liệu.

## 10. Tiêu chí nghiệm thu

| Mã | Tiêu chí | Cách kiểm |
| --- | --- | --- |
| S00-AC-01 | `run-bench.ps1` chạy trên PowerShell 5.1, không cần Admin, xuất JSON đúng schema v1 | Chạy thật, dán kết quả `bench-validate` |
| S00-AC-02 | `bench-validate` báo lỗi rõ khi thiếu trường bắt buộc hoặc sai kiểu | Unit test với tệp mẫu hợp lệ và không hợp lệ (`s00_ac_02_...`) |
| S00-AC-03 | Không đặt `MYOFFICE_BENCH` thì app không tạo tệp và hành vi y hệt | Test tự động (`s00_ac_03_...`) + build app cũ vẫn qua |
| S00-AC-04 | Đủ kịch bản A đến E theo đúng số lần ở mục 6, có median/min/max | Kết quả thật trên máy Bùi |
| S00-AC-05 | `bench-compare a.json b.json` in bảng độ lệch (tuyệt đối và %) cho chỉ số chính | Unit test với hai tệp mẫu (`s00_ac_05_...`) |
| S00-AC-06 | RAM ghi đủ theo từng tiến trình, có `msedgewebview2`; nếu không lấy được, báo cáo nêu rõ giới hạn | Báo cáo + JSON |
| S00-AC-07 | Kết quả không chứa tên tệp, tên thư mục, tên máy, tên người dùng | Test tìm chuỗi trong JSON mẫu + xem xét báo cáo |
| S00-AC-08 | Báo cáo `S00-baseline` trả lời bốn câu hỏi ở mục 1 bằng số liệu, và đề xuất mục tiêu cho S01 đến S03 | Đọc báo cáo |

## 11. Kế hoạch test

- **Unit test** (`cargo test -p xtask`): validate và compare với tệp mẫu tạo sẵn, có hạt giống cố định.
- **Test app:** bật và tắt biến môi trường, kiểm tra tệp log có/không.
- **Thủ công trên máy thật:** chạy script theo quy trình mục 14.
- Không cần sandbox phá hoại vì bước này chỉ đọc.

## 12. Mục tiêu đề xuất cho các bước sau (chốt sau baseline)

Đây là **đề xuất chưa đo**; sau khi có baseline, cập nhật bảng và đóng băng cùng S01.

| Chỉ số | Mục tiêu đề xuất | Thuộc bước |
| --- | --- | --- |
| Mở app lần hai, hiện Treemap từ dữ liệu lưu | Dưới 1 giây | S01 |
| Quét lần đầu ổ NTFS | Giảm rõ rệt so với A (con số chốt sau baseline) | S02 |
| Quét lại sau 24 giờ | Dưới 10 giây | S03 |
| RAM đỉnh khi quét | Không tăng tuyến tính theo số tệp | S01 |
| Thời gian vẽ Treemap | Không giật, vẽ từ dữ liệu cộng dồn | S01 |

## 13. Câu hỏi mở (không câu nào chặn triển khai)

1. Các tiến trình `msedgewebview2` của app có nằm trong cây con của tiến trình app không? **Tôi kỳ vọng là có**, nhưng chưa kiểm chứng trên máy này. Antigravity xác minh ở S00-T02 và ghi kết quả.
2. Tên và vị trí code quét, code Treemap: lấy từ `B0-survey.md`.
3. Lớp CIM `Win32_PerfFormattedData_PerfDisk_PhysicalDisk` có trả dữ liệu đúng trên Windows tiếng Việt của Bùi không: xác minh khi chạy thật; nếu lỗi thì ghi để Thinkrail vá spec (v2).

## 14. Quy trình Bùi chạy baseline trên PC

Bùi chỉ cần làm một lần, trên PC Windows:

1. Lấy nhánh `step/S00-baseline` về PC, build app như bình thường.
2. **Lần cold:** khởi động lại máy, chưa mở gì nặng, chạy `-Scenario A -CacheState cold -MachineLabel pc-chinh`, làm theo hướng dẫn trên màn hình.
3. **Các lần còn lại:** chạy `-Scenario all -CacheState warm -MachineLabel pc-chinh`.
4. Gửi lại các tệp trong thư mục `bench-out` (chỉ chứa số liệu, không có thông tin cá nhân). Tổng thời gian dự kiến: khoảng 30 đến 60 phút tùy tốc độ quét.

Trong lúc chạy: không mở phần mềm nặng khác, không để máy chuyển sang chế độ ngủ, cắm sạc nếu là laptop.

## 15. Nhiệm vụ con

- **S00-T01** Contract: `docs/03-contracts/bench-schema.md`.
- **S00-T02** Xác minh cây tiến trình WebView2 và lớp CIM đĩa trên máy thật; ghi kết quả vào `docs/05-reports/S00-probe.md`.**S00-T07** Báo cáo `S00-baseline-<nhãn máy>.md` + JSON; cập nhật STATE; session log.
- **S00-T03** Instrumentation tối thiểu trong app (mục 4), tắt mặc định, có test.
- **S00-T04** `tools/bench/run-bench.ps1` + `tools/bench/README.md`.
- **S00-T05** `bench-validate` và `bench-compare` trong xtask, có unit test.
- **S00-T06** Chạy baseline theo mục 14 (phần Bùi), xử lý kết quả.
-

## 16. Prompt giao Antigravity (dùng sau khi spec đóng băng)

```
VAI TRÒ: Người thực thi dự án MyOffice OmniCleaner, bước S00. Làm đúng spec
S00-v1 đã đóng băng, không tự sửa, không làm ngoài phạm vi.

NẠP NGỮ CẢNH (đọc theo thứ tự): AGENTS.md, docs/00-charter.md, docs/STATE.md,
docs/07-conventions.md, docs/glossary.md, docs/05-reports/B0-survey.md, spec S00.

QUY TRÌNH:
1. Chạy cargo xtask check, báo kết quả. Viết 10 dòng hiểu biết, DỪNG chờ xác nhận.
2. Lập plan, điền files_allowed từ B0-survey, DỪNG chờ duyệt.
3. Làm T01 đến T05, test cho từng S00-AC. Commit dạng S00/Tnn: mô tả.
4. Dừng ở T06 chờ tôi chạy baseline trên PC, rồi làm T07.
5. Mơ hồ hoặc không khả thi (ví dụ CIM đĩa lỗi trên Windows tiếng Việt): DỪNG,
   ghi Spec Question kèm bằng chứng.

CẤM: thêm dependency; đổi hành vi app khi không bật MYOFFICE_BENCH; tắt Defender;
ghi tên tệp/tên người dùng/tên máy vào kết quả; báo xong khi còn tiêu chí chưa đạt.
```
