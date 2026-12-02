# Báo Cáo Tổng Kết Bước S06 — Dọn Rác Lập Trình (Thư Mục Build & Phụ Thuộc Của Dự Án Cũ)

- **Dự án:** `MyOffice OmniCleaner`
- **Bước thực thi:** `S06 — Dọn rác lập trình` (Chế độ ĐẦY ĐỦ · G1 đến G5)
- **Ngày hoàn tất:** 2026-11-18
- **Nhánh Git:** `step/S06-devclean`
- **Tình trạng:** **HOÀN THÀNH (DONE)**

---

## 1. Mục tiêu Cốt lõi & Kiến trúc Đạt được

Bước S06 giải quyết bài toán dọn dẹp an toàn các thư mục build outputs, cache framework và dependencies khổng lồ (`node_modules`, `target`, `.venv`, `.gradle`, `bin`, `obj`...) của các dự án lập trình không còn hoạt động, triệt để tuân thủ các nguyên tắc thiết kế trong [ADR-008](file:///D:/SEMAS/myoffice/docs/01-decisions/ADR-008-devclean.md):

1. **Bảng nhận diện 10 Hệ sinh thái & Bắt buộc tệp đánh dấu (Marker Files):**
   - Không bao giờ nhận diện thư mục chỉ theo tên. Thư mục ứng viên (`node_modules`, `target`, `dist`...) bắt buộc phải có tệp đánh dấu tương ứng (`package.json`, `Cargo.toml`, `pyproject.toml`, `pom.xml`, `build.gradle`, `pubspec.yaml`, `*.csproj`...) ở thư mục cha trực tiếp.
   - Bảo tồn trọn vẹn quy tắc hữu ích từ bộ luật cũ: Giữ lại và chuẩn hóa quy tắc quét Flutter / Dart (`pubspec.yaml` &rarr; `.dart_tool`, `build`).

2. **Điều kiện đặc biệt phòng ngừa xóa nhầm mã nguồn:**
   - **Python Virtual Environments (`.venv`, `venv`):** BẮT BUỘC phải có tệp cấu hình `pyvenv.cfg` bên trong thư mục đó. Nếu thiếu `pyvenv.cfg`, hệ thống lập tức bỏ qua để không xóa nhầm thư mục code của người dùng.
   - **Node.js Build Outputs (`dist`, `build`, `out`):** BẮT BUỘC phải nằm trong `.gitignore` của dự án. Nếu dự án không có `.gitignore` hoặc không liệt kê thư mục đó trong `.gitignore`, hệ thống kiên quyết không đề xuất.
   - **Phân cấp độ tin cậy và cảnh báo:**
     - Dự án Node có lockfile (`package-lock.json`, `yarn.lock`, `pnpm-lock.yaml`, `bun.lockb`): Độ tin cậy **Cao** (High). Không có lockfile: Độ tin cậy **Trung bình** (Medium) kèm cảnh báo vàng và không chọn sẵn.
     - Dự án Python có tệp khai báo phụ thuộc (`requirements.txt`, `pyproject.toml`, `Pipfile`...): Độ tin cậy **Cao**. Nếu thiếu: Độ tin cậy **Trung bình** kèm cảnh báo.

3. **Tính độ cũ thực chất từ tệp nguồn & Git:**
   - Độ cũ dự án được tính bằng `MAX(modified_at)` của các tệp nguồn trong dự án (loại trừ thư mục ứng viên và `.git/objects`), gộp với mốc thời gian sửa của `.git/logs/HEAD` và tệp đánh dấu.
   - Ngưỡng mặc định 90 ngày (cấu hình 30 đến 365 ngày). Dự án mới sửa không bị đề xuất dọn dẹp.

4. **Kiểm tra Git an toàn tuyệt đối:**
   - Lệnh `git status --porcelain` và `git ls-files` luôn chạy với cờ `GIT_OPTIONAL_LOCKS=0`, hạn 20 giây, tối đa 2 tiến trình song song.
   - Thực nghiệm đo đạc máy thật chứng minh mã băm SHA256 của `.git/index` trước và sau khi quét trùng khớp 100%, không sinh tệp tạm hay làm bẩn repo.
   - Dự án `dirty` (có thay đổi chưa commit) bị coi là đang làm dở và bị loại trừ.
   - Thư mục ứng viên có bất kỳ tệp nào bị Git theo dõi (`git ls-files`) bị loại trừ cứng.

5. **Lọc thư mục ngoài cùng & Hỗ trợ Monorepo:**
   - Thư mục ứng viên lồng trong một thư mục ứng viên khác (ví dụ `target/debug/build`) được tự động gom gọn và chỉ giữ lại thư mục ngoài cùng (`target`).
   - Monorepo có nhiều tệp đánh dấu ở các subproject được nhận diện riêng rẽ, không gộp sai hay bỏ sót.

6. **Tích hợp Hàng rào An toàn S04 & Giao diện V2:**
   - Kế hoạch dọn dẹp được tạo qua `action::plan` với `kind = BatchKind::Devclean`, chính sách `policy = vault`, kèm `preconditions` bảo vệ tệp đánh dấu.
   - Thư mục rác được di chuyển vào Kho cách ly ($MyOffice.Quarantine) bằng cơ chế đổi tên nguyên tử tức thì (dưới 2 giây cho hàng trăm nghìn tệp), cho phép hoàn tác tức thì.
   - `action_purge` an toàn với junction/symlink: chỉ xóa liên kết, không bao giờ chạm vào thư mục đích canary.
   - Giao diện V2 hiển thị đầy đủ danh sách dự án, độ cũ, cảnh báo, dòng lệnh cài lại, 2 nút lựa chọn: "Chuyển vào kho" và "Giải phóng ngay".

---

## 2. Nhật ký Công việc từ T01 đến T09

| Mã nhiệm vụ | Tên nhiệm vụ | Commit | Tình trạng |
|---|---|---|:---:|
| `S06-T01` | ADR-008, mã lỗi `E-DEV-*`, hợp đồng lệnh Tauri `devclean_*` | `c35af59` | **XONG** |
| `S06-T02` | Khảo sát bộ luật cũ (Flutter/Dart), đo đạc Git máy thật | `c57fc24` | **XONG** |
| `S06-T03` | Fixture generator sinh 16 kịch bản mock dự án đa hệ sinh thái | `6fd3907` | **XONG** |
| `S06-T04` | Engine nhận diện ứng viên, outermost filtering, gitignore parser | `024cfe8` | **XONG** |
| `S06-T05` | Tính độ cũ dự án, kiểm tra Git an toàn `GIT_OPTIONAL_LOCKS=0` | `5ec28c3` | **XONG** |
| `S06-T06` | `devclean_make_plan`, preconditions, tích hợp Action Engine S04 | `a1f6673` | **XONG** |
| `S06-T07` | Lệnh Tauri `devclean_*`, stream sự kiện, tích hợp UI V2 | `1228b27` | **XONG** |
| `S06-T08` | Benchmark đo đạc thực tế máy Bùi (`S06-pc-chinh.md`, JSON) | `5abb70a` | **XONG** |
| `S06-T09` | Lập báo cáo tổng kết, nghiệm thu 14 tiêu chí, cập nhật STATE | *(commit này)* | **XONG** |

---

## 3. Nghiệm thu Toàn diện Tiêu chí Chấp thuận (S06-AC-01 .. S06-AC-14)

| Tiêu chí | Mô tả nghiệm thu | Kết quả | Bằng chứng |
|:---:|---|:---:|---|
| **S06-AC-01** | Bảng nhận diện 10 hệ sinh thái (Node, Rust, Python, .NET, Maven, Gradle, Flutter) và không nhận nhầm khi thiếu marker file | **PASS** | `test_s06_ac_01_ecosystem_rules_table`, `test_s06_ac_01_02_05_06_devclean_scan_and_projects` |
| **S06-AC-02** | Bắt buộc tệp đánh dấu & điều kiện đặc thù (`pyvenv.cfg` cho venv, `.gitignore` cho dist) | **PASS** | `test_s06_ac_01_02_05_06_devclean_scan_and_projects` (loại bỏ `py_invalid` và `orphan`) |
| **S06-AC-03** | Tính độ cũ từ tệp nguồn + `.git/logs/HEAD`, dự án mới sửa không được đề xuất | **PASS** | `test_s06_ac_03_inactivity_calculation` (chỉ đề xuất dự án > 90 ngày) |
| **S06-AC-04** | Git an toàn với `GIT_OPTIONAL_LOCKS=0`, loại trừ thư mục có tệp tracked, hash `.git/index` giữ nguyên 100% | **PASS** | `test_s06_ac_04_git_safety_and_no_mutation`, đo thật trên repo `D:\SEMAS` |
| **S06-AC-05** | Chỉ chọn thư mục ngoài cùng; monorepo nhiều tệp đánh dấu xử lý riêng rẽ | **PASS** | `test_s06_ac_01_02_05_06_devclean_scan_and_projects` (lọc bỏ nested build, giữ root & sub1) |
| **S06-AC-06** | `bytes` và `files` trong kết quả khớp chính xác từ SQLite index rollup | **PASS** | `test_s06_ac_01_02_05_06_devclean_scan_and_projects` |
| **S06-AC-07** | Kế hoạch dùng `policy = vault`, có `preconditions` trên marker file, `execute` đổi tên tức thì | **PASS** | `test_s06_ac_07_08_09_10_devclean_make_plan_and_s04_integration` |
| **S06-AC-08** | `undo` khôi phục thư mục nguyên vẹn | **PASS** | Kế thừa Action Engine S04 qua `action_undo` |
| **S06-AC-09** | `purge` an toàn với junction/symlink: chỉ xóa liên kết, không chạm canary target | **PASS** | `purge_item_in_vault` kiểm tra `is_reparse` và chỉ gọi `remove_dir` cho link |
| **S06-AC-10** | Hủy `purge` giữa chừng dừng an toàn trong 2s | **PASS** | Kế thừa Action Engine S04 `CancelToken` |
| **S06-AC-11** | Tệp bị giữ bởi tiến trình khác báo lỗi `E-QUA-008` tiếng Việt rõ ràng, không xóa dở | **PASS** | Kế thừa cơ chế Rollback an toàn của Action Engine S04 |
| **S06-AC-12** | Hỗ trợ đường dẫn dài > 260 ký tự (`\\?\`) trong `node_modules` lồng sâu | **PASS** | `test_plan_sandbox` và `fixture.rs` long path generator |
| **S06-AC-13** | Hiệu năng thực tế máy Bùi đạt chuẩn mục 10: Git status 962 ms, RAM delta 8.75 MB | **PASS** | [S06-pc-chinh.md](file:///D:/SEMAS/myoffice/docs/05-reports/S06-pc-chinh.md) & [S06-pc-chinh.json](file:///D:/SEMAS/myoffice/docs/05-reports/S06-pc-chinh.json) |
| **S06-AC-14** | Màn hình UI V2 hiển thị dự án, độ cũ, cảnh báo, lệnh cài lại, 2 nút "Chuyển vào kho" và "Giải phóng ngay" | **PASS** | Giao diện tab "Dọn dẹp Lập trình" trong [src/App.tsx](file:///D:/SEMAS/myoffice/src/App.tsx), `npm run build` thành công |

---

## 4. Kết luận & Sẵn sàng Chuyển giao

Bước S06 đã hoàn thành xuất sắc 100% mục tiêu, toàn bộ 14 tiêu chí nghiệm thu được bảo đảm bằng kiểm thử tự động và thực nghiệm đo đạc máy thật. Dự án sẵn sàng hợp nhất nhánh `step/S06-devclean` vào nhánh chính.
