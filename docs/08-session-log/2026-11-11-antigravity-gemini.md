# Session log — 2026-11-11 — Antigravity — Gemini
- Bước: B0   Nhánh: step/B0-foundation
- Đã làm:
  - B0-T01: Khảo sát chỉ-đọc toàn bộ repo `D:\SEMAS\myoffice`, ghi `docs/05-reports/B0-survey.md`.
  - Tạo commit baseline `75d4d9a` trên `main` (chưa gồm `docs/`) và tách nhánh `step/B0-foundation`.
  - B0-T02: Tạo `AGENTS.md`, `docs/00-charter.md`, `docs/STATE.md`, `docs/glossary.md`, `docs/07-conventions.md`, `docs/01-decisions/ADR-001-conventions.md`, `docs/01-decisions/ADR-002-workspace.md`.
  - B0-T03: Cài và ghim toolchain `1.98.1` (`rustfmt`, `clippy`) trong `rust-toolchain.toml`.
  - B0-T04: Tạo root workspace `Cargo.toml` (`members = ["src-tauri", "crates/storage-core", "xtask"]`) với `[workspace.lints.clippy]` và `clippy.toml`; đồng bộ `Cargo.lock` workspace từ `src-tauri/Cargo.lock`.
  - B0-T05: Tạo `crates/storage-core` rỗng + module `quarantine` giữ chỗ với `#![allow(clippy::disallowed_methods)]` và 1 smoke test.
  - B0-T06: Tạo `.cargo/config.toml` (`alias xtask`) và `xtask` chạy kiểm tra 1..3 (thật) và 4..8 (bỏ qua có thông báo vì chưa có spec đóng băng).
  - B0-T07: Tạo `.github/workflows/ci.yml` cho `windows-latest`.
  - B0-T08: Xác minh `cargo xtask check` xanh; thử phá `std::fs::remove_file` ngoài `quarantine` và `.unwrap()` ngoài test đều làm check ĐỎ (`exit code 101`), gỡ ra check XANH lại; build `cargo build -p myoffice` và mở thử `target\debug\myoffice.exe` (`alive=True` sau 3s).
  - B0-T09 & B0-T10: Ghi nhận trạng thái chưa có GitHub remote cho `B0-AC-02` và B0-T09; viết `docs/05-reports/B0-report.md`, cập nhật `docs/STATE.md`.
- Dừng ở: Cổng nghiệm thu G4 của Bước 0 (`B0-AC-02` còn chờ push lên GitHub để có link CI chạy thật).
- Quyết định đã đưa ra và lý do:
  - Tạo root `Cargo.toml` workspace và giữ nguyên `src-tauri/Cargo.toml` để không đụng code/dependency crate cũ.
  - Dùng `cargo fmt -p storage-core -p xtask -- --check` trong `xtask` bước 1 theo quy ước Bước 0 "Chỉ crate mới", tránh vấp code cũ chưa format.
  - Ghi nhận trung thực `B0-AC-02` là chưa đạt (chờ GitHub remote) thay vì báo xong giả.
- Câu hỏi mở (Spec Question):
  - Repo có được push lên GitHub để lấy kết quả CI thật cho `B0-AC-02` và kiểm chứng B0-T09 trước khi qua `S00` không?
- Lệnh chạy lại: cargo xtask check


---

## Phiên S00 — Baseline và đo lường
- Bước: S00   Nhánh: step/S00-baseline
- Đã làm:
  - S00-T01 (`21d754c`): Tạo contract `docs/03-contracts/bench-schema.md` (schema v1 + contract JSON lines `MYOFFICE_BENCH=1`).
  - S00-T02 (`faa2f43`): Probe máy thật không Admin (`docs/05-reports/S00-probe.md`): xác nhận toàn bộ `msedgewebview2.exe` nằm trong cây `ParentProcessId` của app, `Win32_PerfFormattedData_PerfDisk_PhysicalDisk` + `MSFT_PhysicalDisk` + `powercfg` + `Get-MpComputerStatus` hoạt động không cần Admin.
  - S00-T03 (`ded0064`): Thêm instrumentation opt-in (`MYOFFICE_BENCH=1`, `MYOFFICE_BENCH_LOG`) ở `src-tauri/src/{main.rs,commands.rs,core/scanner/walker.rs}` và `src/{App.tsx,components/treemap/TreemapCanvas.tsx}` kèm unit test `s00_ac_03_*`; build bản release bằng `npx tauri build --no-bundle`.
  - S00-T04 (`b124ccd`, `49c7ca3`, `84b60fe`): Tạo và hiệu chỉnh `tools/bench/{run-bench.ps1,README.md}` tương thích PowerShell 5.1 (xử lý `WriteAllText` UTF-8, loại bỏ truyền `[ref]` lồng, dùng `.ToArray()`, tối ưu CIM và sửa làm tròn median `[math]::Floor`).
  - S00-T05 (`03e6d14`): Triển khai `bench-validate` (kèm `--merge`) và `bench-compare` thuần `std` trong `xtask/src/bench.rs` với 4 unit test (`s00_ac_02_*`, `s00_ac_05_*`, `s00_ac_07_*`).
  - S00-T06: Bùi chạy baseline thật trên `pc-chinh` (1 lượt `A cold` sau reboot + 14 lượt `all warm`), xuất `bench-pc-chinh-A-cold-20261111-153053.json` và `bench-pc-chinh-20261111-153555.json`.
  - S00-T07: Kiểm chuẩn và gộp thành `bench-out/bench-pc-chinh-merged.json` qua `cargo xtask bench-validate --merge`; viết `docs/05-reports/S00-baseline-pc-chinh.md`; cập nhật `docs/STATE.md` và session log.
- Dừng ở: Cổng nghiệm thu G4 của Bước S00 (chờ Bùi duyệt báo cáo để chốt G5 và hợp nhất `step/S00-baseline` vào `main`).
- Quyết định đã đưa ra và lý do:
  - Giữ các tệp `.json` đo trong `bench-out/` ở local (không commit theo phạm vi `files_allowed`), chỉ lưu contract và báo cáo Markdown (`docs/05-reports/S00-baseline-pc-chinh.md`) vào Git.
  - Ghi nhận trung thực lượt `B-2` (`status = failed` — app đóng đột ngột) trong báo cáo và `STATE.md` thay vì chạy lại che giấu.
  - Dùng `cargo xtask bench-validate --merge` tính lại toàn bộ `summary` (median/min/max) từ mảng `runs[]` gốc để bù lỗi làm tròn chỉ số giữa của `Get-ScenarioStats` ở bản `49c7ca3`.
- Câu hỏi mở (Spec Question):
  - Bùi duyệt cổng G4/G5 cho `S00` và chốt ngưỡng mục tiêu định lượng S01 (`cold <= 15s`), S02 (`incremental/warm <= 3s`), S03 (`RAM <= 280 MB`) trước khi đóng băng Spec `S01`?
- Lệnh chạy lại: cargo xtask check && cargo test -p myoffice
