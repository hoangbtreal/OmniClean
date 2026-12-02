# Bước 0 — Bộ tệp nền cho MyOffice OmniCleaner

Phiên bản 1.0 · 11/11/2026 · Antigravity thực thi, Bùi duyệt ở cổng G4

**Mục tiêu:** dựng bộ khung để mọi bước sau (S00 trở đi) chạy theo cùng một chuẩn, dù dùng mô hình nào. Bước này **không thêm tính năng** và **không đổi hành vi app hiện tại**.

## 1. Cách dùng

1. Bùi dán toàn bộ tài liệu này cho Antigravity cùng prompt ở mục 6.
2. Antigravity khảo sát repo hiện có trước, lập plan, **dừng chờ Bùi duyệt (G3)**, rồi mới tạo tệp.
3. Mọi tệp ở mục 4 được tạo **đúng nguyên văn**. Chỗ ghi `<...>` là chỗ Antigravity điền theo thực tế repo.
4. Làm xong, Antigravity viết báo cáo theo tiêu chí ở mục 3; Bùi duyệt G4.

Tất cả thêm vào **repo hiện có**. Không di chuyển hay sửa nội dung code cũ.

## 2. Giả định kỹ thuật đã chọn

Tôi tự quyết các mục này để Bùi khỏi phải xét sâu. Không đồng ý mục nào thì gạch bỏ, các bước sau sẽ theo.

| Hạng mục | Lựa chọn | Lý do ngắn |
| --- | --- | --- |
| Cách tích hợp | Thêm crate mới vào workspace hiện có; crate cũ giữ nguyên | Không làm vỡ app đang chạy |
| Lõi | Crate `storage-core`, đồng bộ (*sync*) + `rayon`, không `async` | Quét đĩa nghẽn I/O; `async` chỉ ở lớp lệnh Tauri |
| DB | `rusqlite` với tính năng `bundled` | Không phụ thuộc SQLite của hệ thống |
| Lỗi | `thiserror` trong thư viện, `anyhow` trong bin | Chuẩn phổ biến |
| Log | `tracing` | Log có cấu trúc |
| Băm | `blake3` (đã dùng) + `xxhash-rust` (xxh3) | Khớp kế hoạch băm ba tầng |
| Rust | Bản stable mới nhất lúc dựng, **ghi số phiên bản cụ thể** | Ghim để tái lập |
| Tên test | Chứa `sXX_ac_NN` (ví dụ `s01_ac_03_tong_dung_luong`) | Script đối chiếu phủ tiêu chí |
| Thời gian | `i64` giây Unix UTC | Một chuẩn duy nhất |
| Đường dẫn | `PathBuf`, không dùng `String`; hỗ trợ đường dẫn dài Windows | Tránh lỗi 260 ký tự |
| Lệnh kiểm tra | `cargo xtask check` | Một lệnh cho mọi mô hình |
| CI | GitHub Actions, runner Windows | Nếu repo không ở GitHub, dùng tương đương |
| Phạm vi lint ban đầu | Chỉ crate mới (`storage-core`, `xtask`) | Crate cũ có thể vi phạm; đưa vào khi được migrate |

## 3. Nhiệm vụ và tiêu chí nghiệm thu

**Nhiệm vụ (theo thứ tự):**

- **B0-T01 Khảo sát** (không sửa gì): cấu trúc repo, workspace, phiên bản Rust/Tauri/dependency, nơi code quét đĩa hiện tại, cách lưu cache/DB hiện có. Ghi `docs/05-reports/B0-survey.md`.
- **B0-T02** Tạo `docs/` và các tệp nội dung ở mục 4.1 đến 4.7.
- **B0-T03** Ghim toolchain (4.8).
- **B0-T04** Thêm lint workspace và `clippy.toml` (4.9, 4.10).
- **B0-T05** Tạo crate `storage-core` rỗng, có module `quarantine` chỉ chứa phần giữ chỗ.
- **B0-T06** Tạo `xtask` với các kiểm tra cơ bản (4.11).
- **B0-T07** Tạo CI (4.12).
- **B0-T08** Chạy kiểm tra, rồi làm **thử phá**: thêm tạm một lời gọi xóa tệp ngoài `quarantine` và một `unwrap` ngoài test; `cargo xtask check` phải **đỏ**; sau đó gỡ.
- **B0-T09** Ghi nhận CI Windows có chạy được test cần quyền Admin hay không (chỉ ghi nhận, không cố sửa).
- **B0-T10** Báo cáo, session log, cập nhật `STATE.md`.

**Tiêu chí nghiệm thu:**

| Mã | Tiêu chí | Cách kiểm |
| --- | --- | --- |
| B0-AC-01 | `cargo xtask check` xanh trên máy local | Dán kết quả chạy |
| B0-AC-02 | CI xanh trên runner Windows | Liên kết lần chạy CI |
| B0-AC-03 | Thử phá (xóa tệp ngoài quarantine) làm check đỏ | Dán kết quả đỏ, sau đó xanh lại |
| B0-AC-04 | `unwrap` ngoài test bị chặn | Như trên |
| B0-AC-05 | App cũ build và chạy như trước | Build thành công, ghi lại cách đã mở thử app |
| B0-AC-06 | Code cũ không bị sửa nội dung (chỉ thêm tệp; ngoại lệ: tệp Cargo workspace) | `git diff --stat` |
| B0-AC-07 | Báo cáo khảo sát đã nộp | Có tệp `B0-survey.md` |

## 4. Nội dung các tệp

### 4.1 `AGENTS.md` (gốc repo)

```
# AGENTS.md — đọc trước khi làm bất cứ việc gì

Dự án: MyOffice OmniCleaner (Windows, Tauri v2, lõi Rust).
Vai trò của bạn do Bùi giao trong prompt. Bạn KHÔNG quyết định phạm vi.

## Thứ tự đọc
1. docs/00-charter.md
2. docs/STATE.md
3. docs/07-conventions.md
4. docs/glossary.md
5. Spec + contract + task packet của bước được giao

## 8 bất biến (chi tiết ở charter)
1. Không xóa cứng dữ liệu người dùng; xóa đi qua quarantine/Recycle Bin, có manifest hoàn tác.
2. Luôn dry-run trước khi xóa; byte báo cáo khớp byte thực (sai số tối đa 1%).
3. DB index chỉ nằm ổ cục bộ; từ chối đường dẫn mạng.
4. Whitelist hệ thống mặc định chặn; không động tới tệp OneDrive chỉ-có-trên-cloud.
5. App chính không chạy Admin; việc cần quyền cao đi qua helper riêng.
6. Tệp khóa, symlink/junction loop, đường dẫn dài phải được xử lý; không treo, không lỗi im lặng.
7. Số liệu hiệu năng đo trên máy thật, ghi vào docs/05-reports/.
8. storage-core không phụ thuộc UI.

## Lệnh
- Kiểm tra toàn bộ: cargo xtask check   (phải xanh trước khi báo xong)

## Việc cấm
- Sửa spec đã đóng băng, contract hoặc ADR.
- Thêm dependency ngoài allowlist (ADR-002).
- Gọi hàm xóa tệp ngoài module storage_core::quarantine.
- unwrap / expect / panic ngoài test.
- Thêm tính năng ngoài spec; đổi tên công khai mà spec không nói.
- Chạy test phá hủy ngoài thư mục sandbox.

## Quy tắc dừng
Mơ hồ, mâu thuẫn, không khả thi, hoặc cần quyết định ngoài spec:
DỪNG, ghi Spec Question vào báo cáo, không tự đoán.

## Kết thúc phiên
- cargo xtask check xanh.
- Viết báo cáo theo mẫu trong docs/05-reports/.
- Ghi docs/08-session-log/, cập nhật docs/STATE.md.
- Không tự tuyên bố hoàn thành khi còn tiêu chí chưa đạt.
```

### 4.2 `docs/00-charter.md`

```
# Charter — MyOffice OmniCleaner

## Vấn đề gốc
OmniCleaner quét lại cả ổ đĩa mỗi lần (traversal), không có index lưu sẵn,
nên nặng và chậm. Mục tiêu: index SQLite cục bộ, đọc MFT/USN, dọn dẹp an toàn.

## Trong phạm vi
Index SQLite mỗi ổ + dung lượng cộng dồn cho Treemap; MFT + USN qua helper quyền cao;
quarantine + hoàn tác + dry-run; băm ba tầng + dọn trùng an toàn; dọn rác lập trình;
thu gọn WSL2; Startup/Services an toàn; hoàn thiện phát hành (ký số, tự cập nhật, test).

## Ngoài phạm vi (cần Change Request mới được thêm)
Thay Windows Explorer; Hybrid Cloud; Local AI/LLM; Semantic Tag; tự cài lại Windows;
EmptyWorkingSet; dọn trùng trên cloud (nếu làm sau: chỉ-đọc).

## 8 bất biến
1. Không xóa cứng dữ liệu người dùng. Ngoại lệ duy nhất: thư mục tái tạo được
   (build artifacts) và tệp tạm hệ thống, vẫn phải có dry-run và xác nhận.
2. Dry-run trước khi xóa; byte báo cáo khớp byte thực, sai số tối đa 1%.
3. DB index chỉ ở ổ cục bộ; từ chối mở DB trên đường dẫn mạng.
4. Whitelist chặn: thư mục Windows hệ thống, Program Files, tệp boot,
   tệp OneDrive chỉ-có-trên-cloud.
5. App chính không chạy Admin; phần cần quyền cao qua helper riêng.
   Nếu người dùng từ chối UAC, app chạy chế độ fallback.
6. Xử lý tệp bị khóa, symlink/junction loop, đường dẫn trên 260 ký tự.
7. Mọi số liệu hiệu năng đo trên máy thật, lưu docs/05-reports/.
8. storage-core không phụ thuộc UI; UI chỉ gọi qua lệnh Tauri.

## Chế độ quy trình
- ĐẦY ĐỦ (đụng dữ liệu người dùng hoặc quyền cao: S02, S04, S05, S06, S07, S08):
  spec 15 mục, 5 cổng G1 đến G5.
- GỌN (không phá hủy, không quyền cao: S00, S01, S03, S09):
  spec tối đa 2 trang gồm mục tiêu, phạm vi, contract, tiêu chí nghiệm thu;
  chỉ cần cổng G2 (đóng băng) và G4 (nghiệm thu).
Mọi bước đều phải có tiêu chí nghiệm thu mã Sxx-AC-nn đo được.

## Quy tắc đổi
Đổi phạm vi, contract hay bất biến: tạo docs/06-changes/CR-nnn.md, Bùi quyết định.
```

### 4.3 `docs/STATE.md`

```
# STATE — cập nhật lần cuối: 2026-11-11

## Bước hiện tại
- Bước đang mở: B0 — Bộ tệp nền — trạng thái: Plan
- Chủ khóa (owner): <công cụ/mô hình>   Khóa (lock): có

## Đã hoàn thành (qua G5)
(chưa có)

## Contract hiện hành
(chưa có; tạo ở S01)

## Số đo mới nhất
(chưa có; tạo ở S00)

## Nợ kỹ thuật / Câu hỏi mở / CR đang chờ
- Chưa biết CI Windows có chạy được test cần quyền Admin không (B0-T09)
- Crate cũ chưa nằm trong phạm vi lint; đưa vào khi migrate
```

### 4.4 `docs/glossary.md`

```
# Từ điển thuật ngữ — một tên cho một khái niệm

| Tên chuẩn | Nghĩa | Không dùng |
|---|---|---|
| volume | Một ổ/phân vùng (C:, D:) | drive, disk, partition |
| entry | Một dòng tệp hoặc thư mục trong index | node, item, record |
| dir | Thư mục trong index (bảng dir) | folder |
| index | Dữ liệu quét lưu sẵn trong SQLite | cache, snapshot |
| quarantine | Vùng cách ly giữ tệp đã dọn để hoàn tác | trash, bin |
| manifest | Tệp JSON ghi mọi hành động để hoàn tác | log, journal |
| dry-run | Chạy thử, tính kết quả, chưa đổi gì | simulate, preview |
| helper | Tiến trình nhỏ chạy quyền cao | service, daemon |
| delta | Danh sách thay đổi từ lần đồng bộ trước | diff, changes |
| cursor | Mốc đồng bộ (USN ID hoặc mtime) | checkpoint, offset |
| step | Một bước S00..S09 của lộ trình | phase, sprint |
| spec / contract / ADR / CR | Như tài liệu kế hoạch | |

Thêm khái niệm mới: bổ sung vào bảng này trước khi dùng trong code.
```

### 4.5 `docs/07-conventions.md`

```
# Quy ước code (chốt ở ADR-001)

## Rust
- Định dạng: cargo fmt mặc định. Lint: clippy với -D warnings.
- Lỗi: thư viện dùng thiserror (enum lỗi theo module); bin dùng anyhow.
- Cấm unwrap, expect, panic, todo, dbg trong code không phải test.
- Mã lỗi: chuỗi dạng E-<KHU>-<NNN>, ví dụ E-IDX-001, E-QUA-004. Đăng ký trong
  docs/03-contracts/error-codes.md khi tạo mã mới.
- Log: tracing, trường có cấu trúc (volume_id, step, entry_id), không log đường dẫn
  đầy đủ ở mức info.
- Thời gian: i64 giây Unix UTC. Đường dẫn: PathBuf/OsString, không String.
- Song song: rayon; số luồng mặc định = số nhân vật lý trừ 1, có thể cấu hình.
- Không async trong storage-core. Lệnh Tauri gọi core bằng spawn_blocking.

## Xóa tệp
- Chỉ module storage_core::quarantine được gọi hàm xóa của std::fs.
  Module này có #![allow(clippy::disallowed_methods)] ở đầu tệp.

## Test
- Tên test chứa mã tiêu chí: sXX_ac_NN (ví dụ s01_ac_03_tong_dung_luong).
- Test phá hủy chỉ chạy trong thư mục sandbox tạm; không bao giờ trên ổ thật.
- Dữ liệu mẫu sinh bằng script với hạt giống cố định.

## Commit và nhánh
- Nhánh: step/Sxx-<tên>. Commit: Sxx/Tnn: mô tả ngắn.

## Ngôn ngữ
- Tài liệu tiếng Việt; thuật ngữ kỹ thuật giữ tiếng Anh, giải thích lần đầu.
- Tên mã, biến, commit bằng tiếng Anh.
```

### 4.6 `docs/01-decisions/ADR-001-conventions.md`

```
# ADR-001 — Quy ước code
Trạng thái: Chấp nhận (2026-11-11)
Quyết định: áp dụng toàn bộ docs/07-conventions.md.
Lý do: một chuẩn duy nhất để mọi mô hình viết code tương thích; bất biến được máy ép.
Phương án đã loại: để mỗi mô hình tự chọn phong cách (dễ lệch, khó review).
Giả định đã chọn: thiserror/anyhow, tracing, mã lỗi E-<KHU>-<NNN>.
```

### 4.7 `docs/01-decisions/ADR-002-workspace.md`

```
# ADR-002 — Cấu trúc workspace và dependency
Trạng thái: Chấp nhận (2026-11-11)

## Cấu trúc
- crates/storage-core : lõi (index, scan, hash, dedupe, module quarantine)
- crates/elevated-helper : helper quyền cao (tạo ở S02)
- xtask : lệnh kiểm tra
- Ứng dụng Tauri hiện có giữ nguyên vị trí; chỉ thêm lệnh gọi vào storage-core từ S01.

## Allowlist dependency ban đầu
rusqlite (bundled), serde, serde_json, thiserror, anyhow, tracing,
tracing-subscriber, rayon, blake3, xxhash-rust (xxh3).
Thêm dependency khác: phải ghi trong plan và được Bùi duyệt ở G3.

## Toolchain
Ghim bản Rust stable mới nhất tại thời điểm dựng; ghi số cụ thể: <điền>.
Cargo.lock được commit.

Giả định đã chọn: phạm vi lint chỉ crate mới; crate cũ đưa vào khi migrate.
```

### 4.8 `rust-toolchain.toml`

```
[toolchain]
channel = '<số phiên bản stable cụ thể, điền lúc dựng>'
components = ['rustfmt', 'clippy']
```

### 4.9 Lint workspace (thêm vào `Cargo.toml` gốc; crate mới thêm `[lints] workspace = true`)

```
[workspace.lints.clippy]
unwrap_used = 'deny'
expect_used = 'deny'
panic = 'deny'
todo = 'deny'
dbg_macro = 'deny'
```

Chỉ crate mới bật `[lints] workspace = true`. Crate cũ để nguyên.

### 4.10 `clippy.toml`

```
allow-unwrap-in-tests = true
allow-expect-in-tests = true
allow-panic-in-tests = true
disallowed-methods = [
  { path = 'std::fs::remove_file', reason = 'Chi module quarantine duoc xoa tep' },
  { path = 'std::fs::remove_dir', reason = 'Chi module quarantine duoc xoa tep' },
  { path = 'std::fs::remove_dir_all', reason = 'Chi module quarantine duoc xoa tep' },
]
```

Lint `disallowed_methods` mặc định ở mức cảnh báo, và `-D warnings` biến nó thành lỗi.

### 4.11 `xtask` — các kiểm tra

Thêm vào `.cargo/config.toml`:

```
[alias]
xtask = 'run --package xtask --'
```

`cargo xtask check` chạy lần lượt, dừng ở lỗi đầu tiên:

| # | Kiểm tra | Bước 0 | Ghi chú |
| --- | --- | --- | --- |
| 1 | `cargo fmt --check` | Có | Chỉ crate mới |
| 2 | `cargo clippy -p storage-core -p xtask --all-targets -- -D warnings` | Có | Mở rộng khi migrate crate cũ |
| 3 | `cargo test -p storage-core -p xtask` | Có |  |
| 4 | Phủ mã tiêu chí: mỗi `Sxx-AC-nn` trong spec đã đóng băng có test chứa `sxx_ac_nn` | Khung, chưa có spec | Kích hoạt từ S01 |
| 5 | Spec đã đóng băng không bị sửa (so băm) | Khung | Kích hoạt từ S01 |
| 6 | Contract khớp `docs/03-contracts/` (so băm) | Khung | Kích hoạt từ S01 |
| 7 | Diff chỉ chạm tệp trong `files_allowed` của spec | Khung | Kích hoạt từ S01 |
| 8 | `STATE.md` được cập nhật khi merge | Khung | Kích hoạt từ S01 |

Kiểm tra 4 đến 8 ở Bước 0 chỉ cần **tồn tại và báo `bỏ qua: chưa có spec đóng băng`**, không được báo xanh giả.

### 4.12 `.github/workflows/ci.yml`

```
name: ci
on: [push, pull_request]
jobs:
  check:
    runs-on: windows-latest
    steps:
      - uses: actions/checkout@v4
      - run: rustup show
      - run: cargo xtask check
```

Antigravity kiểm tra phiên bản `actions/checkout` hiện hành và thêm bộ nhớ đệm build nếu cần. Nếu repo không ở GitHub, viết tương đương cho nền tảng đang dùng.

### 4.13 Mẫu `docs/08-session-log/YYYY-MM-DD-<công cụ>-<mô hình>.md`

```
# Session log — <ngày> — <công cụ> — <mô hình>
- Bước: <Sxx>   Nhánh: <tên>
- Đã làm: ...
- Dừng ở: ...
- Quyết định đã đưa ra và lý do: ...
- Câu hỏi mở (Spec Question): ...
- Lệnh chạy lại: cargo xtask check
```

## 5. Việc cần Bùi quyết định

Chỉ hai việc, đều không cần kiến thức kỹ thuật sâu:

1. **Repo MyOffice có nằm trên GitHub không?** (Quyết định chọn CI ở 4.12. Nếu không rõ, cứ để Antigravity ghi nhận trong khảo sát B0-T01.)
2. **Có chấp nhận chế độ quy trình Gọn/Đầy đủ ở charter không?** (Gọn cho bước không phá hủy, Đầy đủ cho bước đụng dữ liệu người dùng.)

Mọi chi tiết kỹ thuật còn lại ở mục 2 là giả định đã chọn.

## 6. Prompt giao Antigravity

```
VAI TRÒ: Bạn là người thực thi cho dự án MyOffice OmniCleaner. Làm đúng tài liệu
«Bước 0 — Bộ tệp nền» dán bên dưới. Không tự sửa nội dung, không thêm tính năng.

QUY TRÌNH:
1. Làm B0-T01 (khảo sát repo, không sửa gì). Lập plan thực thi cho B0-T02 đến T10,
   nêu các tệp sẽ thêm/sửa. DỪNG chờ tôi duyệt.
2. Sau khi duyệt: tạo nhánh step/B0-foundation, làm tuần tự các nhiệm vụ.
3. Nếu cấu trúc repo thực tế khiến một chỉ dẫn không áp dụng được, DỪNG và ghi
   Spec Question; không tự đoán.
4. Cuối cùng: cargo xtask check xanh, báo cáo từng mã B0-AC-nn kèm bằng chứng
   (kết quả lệnh, liên kết CI), session log, cập nhật STATE.md. DỪNG chờ nghiệm thu.

CẤM: di chuyển hoặc sửa nội dung code cũ (trừ tệp Cargo workspace); thêm dependency
ngoài allowlist; báo xong khi còn tiêu chí chưa đạt.

[Dán toàn bộ tài liệu Bước 0 bên dưới dòng này]
```
