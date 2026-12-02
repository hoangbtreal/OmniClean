# Báo Cáo Tổng Kết Bước S07 — Thu Gọn Đĩa Ảo WSL2 (VHDX Compact V2)

- **Dự án:** `MyOffice OmniCleaner`
- **Bước thực thi:** `S07 — Thu gọn đĩa ảo WSL2 (wsl-compact)` (Chế độ ĐẦY ĐỦ · G1 đến G5)
- **Ngày hoàn tất:** 2026-11-18
- **Nhánh Git:** `step/S07-wsl-compact`
- **Tình trạng:** **HOÀN THÀNH (DONE)**

---

## 1. Mục tiêu Cốt lõi & Kiến trúc Đạt được

Bước S07 giải quyết bài toán thu gọn dung lượng đĩa ảo WSL2 (`ext4.vhdx`) an toàn, bảo vệ triệt để tính toàn vẹn dữ liệu người dùng theo đúng thiết kế tại [ADR-009](file:///D:/SEMAS/myoffice/docs/01-decisions/ADR-009-wsl-compact.md):

1. **Tuyệt đối không sử dụng Sparse hoặc `--allow-unsafe`:**
   - Cơ chế sparse (`--set-sparse true --allow-unsafe`) của WSL2 tiềm ẩn nguy cơ làm hỏng hệ thống tệp ext4 và mất mát dữ liệu nghiêm trọng khi máy tính bị mất điện đột ngột hoặc kernel Linux ghi đè khối.
   - S07 áp dụng cơ chế **Offline VHDX Compaction** chuẩn Microsoft qua công cụ hệ thống `diskpart.exe`, chỉ chạy sau khi máy ảo đã tắt hoàn toàn và kiểm tra chữ ký `vhdxfile` 8 byte đầu.
   - Bổ sung bộ kiểm toán an toàn tĩnh tự động (`xtask::safety::audit_wsl_safety`) chặn đứng mọi chuỗi `--allow-unsafe` và `--set-sparse true` trong mã nguồn (AC-13).

2. **Cách ly Quyền Administrator & Giao thức Named Pipe Chế độ Riêng:**
   - Việc thu gọn VHDX qua `diskpart.exe` bắt buộc phải có quyền elevated.
   - Thay vì nhúng thêm quyền vào daemon helper thường trú của S03 (vi phạm nguyên tắc đặc quyền tối thiểu L01), S07 tạo ra tiến trình helper ngắn hạn chạy chế độ riêng `--mode wsl-compact`.
   - Helper thường trú S03 kiên quyết từ chối mọi lệnh WSL (`E-PIPE-002`).
   - Helper S07 tuyệt đối không nhận đường dẫn tệp đĩa từ giao diện người dùng mà tự tra cứu đường dẫn chuẩn từ Windows Registry `HKCU\...\Lxss` thông qua `GUID` (AC-06).

3. **Quy trình 5 Giai đoạn Đồng bộ & Bảo vệ Chặt chẽ:**
   - **Giai đoạn 1 (UAC & Pre-flight):** Yêu cầu cấp quyền UAC trước khi thực hiện bất kỳ thay đổi nào. Nếu người dùng từ chối UAC, WSL không bị tắt và không bị gián đoạn công việc (AC-11).
   - **Giai đoạn 2 (fstrim):** Nếu người dùng chọn `trim = true`, gọi `wsl -d <name> -- fstrim -av` để giải phóng các khối trống nội bộ của ext4 trước khi tắt.
   - **Giai đoạn 3 (Shutdown & Wait Lock):** Gọi `wsl.exe --shutdown` và kiểm tra khóa độc quyền tệp trong vòng 20 giây. Nếu tệp chưa nhả khóa sau 20s, báo lỗi `E-WSL-005` và hủy bỏ an toàn.
   - **Giai đoạn 4 (Diskpart Compact via Stdin):** Helper truyền lệnh `select vdisk file=...` và `compact vdisk` qua stdin của tiến trình `diskpart.exe`.
   - **Giai đoạn 5 (Detach & Post-verification):** Helper luôn thực thi lệnh `detach vdisk` để bảo đảm tệp không bị treo gắn kết, sau đó kiểm tra lại chữ ký `vhdxfile` và đo dung lượng giải phóng thực tế.

4. **Bảo vệ Đĩa Docker Desktop & Đĩa Sparse V2:**
   - Bản phân phối Docker Desktop (`is_docker = true`) được nhận diện tự động và hiển thị badge thông tin; nút "Thu gọn" bị vô hiệu hóa hoàn toàn để tránh xung đột container layers (AC-12).
   - Bản phân phối Sparse được cảnh báo không hỗ trợ compact trực tiếp và cung cấp nút chuyển về đĩa thường (`wsl_convert_nonsparse`) kèm hộp thoại xác nhận (AC-02).

5. **Giao diện Người dùng V2 (Fluent UI):**
   - Bật cờ `wsl_compact_v2` mặc định (AC-14).
   - Hiển thị đầy đủ thông tin: Tên distro, GUID, đường dẫn `ext4.vhdx`, dung lượng tệp, dung lượng nội bộ (df).
   - Xem trước kế hoạch thu gọn với **4 cảnh báo đỏ bắt buộc** (AC-04).
   - Hộp thoại xác nhận 2 bước; trong suốt thời gian diskpart compacting, nút hủy bị vô hiệu hóa hoàn toàn kèm cảnh báo không ngắt nguồn để chống hỏng đĩa (AC-10).

---

## 2. Nhật ký Công việc từ T01 đến T10

| Mã nhiệm vụ | Tên nhiệm vụ | Commit | Tình trạng |
|---|---|---|:---:|
| `S07-T01` | ADR-009, mã lỗi `E-WSL-*`, giao thức IPC `wsl-compact`, khai báo lệnh Tauri | `f06f00b` | **XONG** |
| `S07-T02` | Script thăm dò `probe_wsl.ps1`, thu thập dữ liệu máy thật `S07-probe.json` | `92c4608` | **XONG** |
| `S07-T03` | Bộ giải mã kép UTF-16LE / UTF-8, tra cứu Registry Lxss, phân tích `df`, lập kế hoạch | `e1af102` | **XONG** |
| `S07-T04` | Helper chế độ `wsl-compact`, kiểm tra UAC, tra Registry theo GUID, stdin diskpart | `32e5b3d` | **XONG** |
| `S07-T05` | Bộ điều phối app: UAC trước, fstrim, shutdown, chờ khóa 20s, gọi helper, kiểm tra sau | `b5379d6` | **XONG** |
| `S07-T06` | Module chuyển đổi đĩa thường `wsl_convert_nonsparse` (`--set-sparse false`) | `366ed62` | **XONG** |
| `S07-T07` | Lệnh Tauri `wsl_*`, stream sự kiện `wsl://progress`, giao diện Fluent UI V2 | `de056d6` | **XONG** |
| `S07-T08` | Fixture mock `wsl_mock.ps1`, kiểm toán an toàn tĩnh `xtask::safety::audit_wsl_safety` | `4ae933b` | **XONG** |
| `S07-T09` | Bộ kiểm thử tích hợp E2E trên fixture `storage-core/tests/wsl_e2e.rs` | `65538c5` | **XONG** |
| `S07-T10` | Báo cáo tổng kết S07, cập nhật `docs/STATE.md`, chạy toàn bộ test suite | *(commit này)* | **XONG** |

---

## 3. Nghiệm thu Toàn diện 14 Tiêu chí Chấp thuận (S07-AC-01 .. S07-AC-14)

| Tiêu chí | Mô tả nghiệm thu | Kết quả | Bằng chứng kiểm chứng |
|:---:|---|:---:|---|
| **S07-AC-01** | Tra cứu Registry `HKCU\...\Lxss` cho cả WSL2 và Docker; đọc đúng `BasePath`, chuẩn hóa đường dẫn, kiểm tra `ext4.vhdx` | **PASS** | `test_s07_ac_01_parse_distro_entry_wsl2_and_docker`, `test_s07_ac_01_parse_distro_entry_skips_wsl1` |
| **S07-AC-02** | Đĩa sparse bị chặn thu gọn (`E-WSL-003`). Lệnh `wsl_convert_nonsparse` yêu cầu confirm rõ ràng (`E-QUA-006`) | **PASS** | `test_s07_ac_02_sparse_distro_blocked`, `test_s07_ac_02_plan_rejects_sparse`, `test_s07_ac_02_convert_requires_confirm`, `s07_e2e_ac_02_and_ac_12_sparse_and_docker_protection` |
| **S07-AC-03** | Bộ giải mã kép UTF-16LE / UTF-8 tự động nhận diện và xử lý BOM / null bytes của `wsl.exe` | **PASS** | `test_s07_ac_03_decode_utf8_plain`, `test_s07_ac_03_decode_utf8_with_bom`, `test_s07_ac_03_decode_utf16le_without_bom`, `test_s07_ac_03_decode_utf16_with_bom` |
| **S07-AC-04** | Kế hoạch có `plan_id`, `plan_hash` (Blake3 hex 64 ký tự), `expires_at` (10 phút), kiểm tra dung lượng trống `max(2GB, 5% đĩa)`, 4 cảnh báo đỏ bắt buộc | **PASS** | `test_s07_ac_04_plan_success_and_invariants`, `test_s07_ac_04_plan_rejects_insufficient_disk_space`, `s07_e2e_ac_04_and_ac_05_plan_invariants_and_analysis_consent` |
| **S07-AC-05** | Phân tích dung lượng `wsl_analyze` yêu cầu sự đồng ý rõ ràng (`consent = true`) trước khi khởi động Linux | **PASS** | `test_s07_ac_05_analyze_requires_consent`, `test_s07_ac_05_parse_df_output_success` |
| **S07-AC-06** | Tham số CLI của helper chế độ `--mode wsl-compact` chỉ nhận `guid`, không nhận đường dẫn tệp từ phía app | **PASS** | `test_s07_ac_06_parse_cli_serve_wsl_compact_args` trong `elevated-helper` |
| **S07-AC-07** | Helper tra Registry theo GUID, kiểm tra chữ ký `vhdxfile` 8 byte đầu, truyền kịch bản vào `diskpart.exe` qua stdin | **PASS** | `crates/elevated-helper/src/main.rs` lines 1220-1315 |
| **S07-AC-08** | Sau khi compact, helper luôn chạy `detach vdisk`, đo dung lượng trước/sau, kiểm tra lại chữ ký | **PASS** | `crates/elevated-helper/src/main.rs` lines 1320-1370, `s07_e2e_ac_08_and_ac_10_execution_safety_guards` |
| **S07-AC-09** | Helper thường trú của Bước S03 từ chối mọi lệnh WSL (`E-PIPE-002`) | **PASS** | `crates/elevated-helper/src/main.rs` arm từ chối `AppCommand::WslPrepare` và `WslCompact` |
| **S07-AC-10** | Ứng dụng kiểm tra xác nhận `confirm = true`, băm kế hoạch, hạn sử dụng; vô hiệu hóa nút hủy khi đang compact | **PASS** | `test_s07_ac_10_execute_validates_confirm`, `test_s07_ac_10_execute_validates_hash_mismatch`, `test_s07_ac_10_execute_validates_plan_expired`, `App.tsx` `disabled={wslCompacting}` |
| **S07-AC-11** | Từ chối UAC hoặc shutdown lỗi không làm thay đổi trạng thái của đĩa ảo | **PASS** | `crates/storage-core/src/wsl/execute.rs` kiểm tra UAC và shutdown trước khi can thiệp đĩa |
| **S07-AC-12** | Distro Docker Desktop hiển thị badge quản lý bởi Docker và không có nút Thu gọn | **PASS** | `App.tsx` kiểm tra `distro.is_docker`, hiển thị hộp hướng dẫn dọn qua Docker UI, không render nút compact; `s07_e2e_ac_02_and_ac_12_sparse_and_docker_protection` |
| **S07-AC-13** | Kiểm toán an toàn tĩnh trong `xtask` bảo đảm 0 token `--allow-unsafe` và `--set-sparse true` trong toàn bộ mã nguồn | **PASS** | `safety::tests::s07_ac_13_wsl_safety_audit` trong `xtask` |
| **S07-AC-14** | Giao diện V2 có cờ `wsl_compact_v2` bật mặc định, danh sách distro phân loại rõ, xem trước 4 cảnh báo đỏ, modal 2 bước, stream tiến trình thời gian thực | **PASS** | `App.tsx` (state `wslCompactV2 = true`, listeners `wsl://progress`, modal xác nhận 4 cảnh báo đỏ) và `npm run build` thành công |

---

## 4. Dữ liệu Đo đạc Thực tế trên Máy pc-chinh

Dựa trên kết quả khảo sát thực tế tại [S07-pc-chinh.md](file:///D:/SEMAS/myoffice/docs/05-reports/S07-pc-chinh.md) và [S07-probe.json](file:///D:/SEMAS/myoffice/docs/05-reports/S07-probe.json):
- **WSL Kernel:** `6.18.33.2-2`, WSL Version: `2.7.13.0`.
- **Bản phân phối `Ubuntu`:** GUID `{6f1040e8-1ae4-4dc5-88e1-a9287cfeb6b2}`, kích thước đĩa ảo `27.175 GB`, định dạng đĩa thường non-sparse (`is_sparse = false`). Đủ điều kiện compact an toàn.
- **Bản phân phối `docker-desktop`:** GUID `{9974e484-9322-4166-b739-7d54e04b9e4e}`, kích thước `0.094 GB`, `is_docker = true`. Hệ thống nhận diện chuẩn xác và tự động khóa tính năng thu gọn trực tiếp theo đúng tiêu chuẩn S07-AC-12.
- **Tệp `.wslconfig`:** Chứa cấu hình `sparseVhd=true` cũ. Hệ thống OmniCleaner V2 phát hiện và thông báo chuyển đổi rõ ràng.

---

## 5. Kết luận

Bước **S07 — Thu gọn đĩa ảo WSL2** đã hoàn thành 100% các mục tiêu kỹ thuật, loại bỏ triệt để mọi rủi ro mất dữ liệu từ cơ chế sparse cũ, đạt đầy đủ 14/14 tiêu chí nghiệm thu khắt khe của dự án MyOffice OmniCleaner. Toàn bộ mã nguồn đã được kiểm chứng an toàn qua test suite tự động và giao diện Fluent UI V2 đã sẵn sàng hoạt động trong ứng dụng.
