# Báo cáo Nghiệm thu Bước 0 — Bộ tệp nền (G4)

- **Bước:** `B0 — Bộ tệp nền cho MyOffice OmniCleaner`
- **Nhánh Git:** `step/B0-foundation` (tách từ baseline commit `75d4d9a` trên `main`)
- **Ngày thực thi:** 2026-11-11
- **Người thực thi:** Antigravity (Gemini)

---

## 1. Bảng tổng hợp Tiêu chí Nghiệm thu (`B0-AC-01` .. `B0-AC-07`)

| Mã | Tiêu chí | Trạng thái | Tóm tắt bằng chứng |
|---|---|---|---|
| `B0-AC-01` | `cargo xtask check` xanh trên máy local | **ĐẠT** | Chạy `cargo xtask check`: mục 1 (`fmt`), 2 (`clippy -D warnings`), 3 (`cargo test`) PASS (`1 passed; 0 failed`); mục 4..8 in rõ `SKIPPED` (chưa có spec đóng băng). |
| `B0-AC-02` | CI xanh trên runner Windows | **CHƯA ĐẠT (Chờ GitHub remote)** | Đã tạo `.github/workflows/ci.yml` đúng mẫu 4.12 (`actions/checkout@v4`, `actions/cache@v4`, `rustup show`, `cargo xtask check`). Chưa có liên kết lần chạy CI vì repo `D:\SEMAS\myoffice` chưa nằm trên GitHub (chưa cấu hình remote). |
| `B0-AC-03` | Thử phá (xóa tệp ngoài quarantine) làm check đỏ | **ĐẠT** | Thêm tạm `std::fs::remove_file(path)` vào `crates/storage-core/src/lib.rs` -> `cargo xtask check` ĐỎ ở bước 2 (`clippy::disallowed-methods`: `Chi module quarantine duoc xoa tep`, exit code `101`); gỡ ra -> XANH lại. |
| `B0-AC-04` | `unwrap` ngoài test bị chặn | **ĐẠT** | Thêm tạm `Some(1).unwrap()` ngoài `#[cfg(test)]` vào `crates/storage-core/src/lib.rs` -> `cargo xtask check` ĐỎ ở bước 2 (`-D clippy::unwrap-used` & `unnecessary-literal-unwrap`, exit code `101`); gỡ ra -> XANH lại. |
| `B0-AC-05` | App cũ build và chạy như trước | **ĐẠT** | `cargo build -p myoffice` thành công (`Finished dev profile ... target(s) in 7m 56s`, exit code `0`); chạy thử `D:\SEMAS\myoffice\target\debug\myoffice.exe` qua `Start-Process` xác nhận tiến trình sống (`alive=True` sau 3 giây) trước khi đóng sạch. |
| `B0-AC-06` | Code cũ không bị sửa nội dung (ngoại lệ Cargo workspace) | **ĐẠT** | `git diff --stat` từ baseline `main` (`75d4d9a`) chỉ có duy nhất tệp `Cargo.lock` thay đổi (`1 file changed`), toàn bộ `src/`, `src-tauri/src/`, `src-tauri/Cargo.toml` giữ nguyên `0` sửa đổi. |
| `B0-AC-07` | Báo cáo khảo sát đã nộp | **ĐẠT** | Đã tạo `docs/05-reports/B0-survey.md`. |

---

## 2. Bằng chứng chi tiết

### 2.1 `B0-AC-01` — `cargo xtask check` xanh trên máy local
```text
[1/8] cargo fmt --check (new workspace crates)
[1/8] PASS: cargo fmt --check (new workspace crates)
[2/8] cargo clippy -p storage-core -p xtask --all-targets -- -D warnings
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.55s
[2/8] PASS: cargo clippy -p storage-core -p xtask --all-targets -- -D warnings
[3/8] cargo test -p storage-core -p xtask
running 1 test
test quarantine::tests::b0_quarantine_placeholder_smoke ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
[3/8] PASS: cargo test -p storage-core -p xtask
[4/8] SKIPPED: Acceptance criteria coverage (sXX_ac_NN) — chua co spec dong bang (kich hoat tu S01)
[5/8] SKIPPED: Frozen spec hash integrity — chua co spec dong bang (kich hoat tu S01)
[6/8] SKIPPED: Contract hash alignment (docs/03-contracts/) — chua co spec dong bang (kich hoat tu S01)
[7/8] SKIPPED: Diff restricted to spec files_allowed — chua co spec dong bang (kich hoat tu S01)
[8/8] SKIPPED: STATE.md update verified on merge — chua co spec dong bang (kich hoat tu S01)
cargo xtask check: active checks PASSED (4..8 skipped pending frozen spec).
```

### 2.2 `B0-AC-02` — CI Windows
- Tệp đã tạo: `.github/workflows/ci.yml` (`runs-on: windows-latest`, `actions/checkout@v4`, `actions/cache@v4`, `rustup show`, `cargo xtask check`).
- Trạng thái thực tế: **Chưa thể kích hoạt** vì repo `D:\SEMAS\myoffice` chưa đẩy lên GitHub (xác nhận từ Bùi). Cần đẩy lên GitHub và chạy workflow để đóng `B0-AC-02` hoàn toàn.

### 2.3 `B0-AC-03` — Thử phá xóa tệp ngoài `quarantine`
Kết quả ĐỎ khi thêm tạm `std::fs::remove_file(path)` trong `crates/storage-core/src/lib.rs`:
```text
[1/8] PASS: cargo fmt --check (new workspace crates)
[2/8] cargo clippy -p storage-core -p xtask --all-targets -- -D warnings
    Checking storage-core v0.1.0 (D:\SEMAS\myoffice\crates\storage-core)
error: use of a disallowed method `std::fs::remove_file`
 --> crates\storage-core\src\lib.rs:9:5
  |
9 |     std::fs::remove_file(path)
  |     ^^^^^^^^^^^^^^^^^^^^
  |
  = note: Chi module quarantine duoc xoa tep
  = help: for further information visit https://rust-lang.github.io/rust-clippy/rust-1.98.0/index.html#disallowed_methods
  = note: `-D clippy::disallowed-methods` implied by `-D warnings`
Error: check 2 failed with status: exit code: 101
```
Sau khi gỡ hàm thử phá -> chạy lại `cargo xtask check` XANH (exit code `0`).

### 2.4 `B0-AC-04` — Chặn `unwrap` ngoài test
Kết quả ĐỎ khi thêm tạm `Some(1).unwrap()` ngoài `#[cfg(test)]` trong `crates/storage-core/src/lib.rs`:
```text
error: used `unwrap()` on an `Option` value
 --> crates\storage-core\src\lib.rs:9:5
  |
9 |     Some(1).unwrap()
  |     ^^^^^^^^^^^^^^^^
  |
  = note: if this value is `None`, it will panic
  = note: requested on the command line with `-D clippy::unwrap-used`
Error: check 2 failed with status: exit code: 101
```
Sau khi gỡ hàm thử phá -> chạy lại `cargo xtask check` XANH (exit code `0`).

### 2.5 `B0-AC-05` — App cũ build và chạy như trước
- Lệnh build: `cargo build -p myoffice` trong `D:\SEMAS\myoffice` -> thành công (`Finished dev profile [unoptimized + debuginfo] target(s) in 7m 56s`).
- Cách đã mở thử app: Khởi chạy trực tiếp `D:\SEMAS\myoffice\target\debug\myoffice.exe` bằng `Start-Process`, đợi 3 giây và kiểm tra `!$p.HasExited` -> trả về `alive=True` trước khi dừng tiến trình bằng `Stop-Process`.

### 2.6 `B0-AC-06` — Không sửa code cũ (`git diff --stat`)
- Nhánh `main` giữ commit baseline `75d4d9a` (`chore: baseline before B0 foundation`).
- Trên nhánh `step/B0-foundation`, `git diff --stat`:
```text
 Cargo.lock | 387 +++++++++++++++++++++++++++++++++++++++++++++++++++++++++----
 1 file changed, 367 insertions(+), 20 deletions(-)
```
- Toàn bộ tệp mới nằm ở: `AGENTS.md`, `Cargo.toml`, `clippy.toml`, `rust-toolchain.toml`, `.cargo/config.toml`, `.github/workflows/ci.yml`, `crates/storage-core/**`, `xtask/**`, `docs/**`. Không sửa nội dung code cũ trong `src/`, `src-tauri/src/`, hay `src-tauri/Cargo.toml`.

### 2.7 Ghi nhận B0-T09 (CI Windows & quyền Admin)
- **Trạng thái quan sát:** Chưa kiểm chứng thực tế trên GitHub Actions `windows-latest` vì repo chưa có GitHub remote. Tiếp tục giữ mục mở này trong `docs/STATE.md` để ghi nhận kết quả thực khi triển khai CI ở bước sau (tuyệt đối không đoán hay tự chỉnh quyền runner trước khi đo).

