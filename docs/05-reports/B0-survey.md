# Báo cáo Khảo sát Repo — B0-T01

- **Ngày khảo sát:** 2026-11-11
- **Repo mục tiêu:** `D:\SEMAS\myoffice`
- **Thực thi:** Antigravity (NEXUS Orchestrator) — Nhiệm vụ B0-T01 (chỉ đọc, không sửa code cũ)

---

## 1. Cấu trúc Repo & Git

### 1.1 Cây tệp chính tại `D:\SEMAS\myoffice`
- **Root files:** `Cargo.lock` (118,491 bytes, `2026-09-08`), `package.json`, `package-lock.json`, `pnpm-lock.yaml`, `pnpm-workspace.yaml`, `tsconfig.json`, `index.html`, `.gitignore`, `MyOffice.exe`, `Run_MyOffice.bat`, `omni.bat`, `license.dtl`
- **Tài liệu / context có sẵn ngoài `docs/`:** `architecture.md`, `goal-and-requirements.md`, `src/SPEC.md`, `src-tauri/SPEC.md`, `src-tauri/src/core/storage/SPEC.md`, `.thinkrail/context/` (`MYOFFICE-TAKEOVER.md`, `TASK-myoffice-*.md`, `mockups/*.html`, `todos/*.json`).
  - *Chưa có thư mục `docs/` theo cấu trúc Bước 0.*
- **Frontend (`src/`):**
  - `src/main.tsx`, `src/App.tsx`, `src/components/treemap/TreemapCanvas.tsx`, `src/styles/fluent.css`, `src/SPEC.md`
- **Backend Tauri (`src-tauri/`):**
  - `Cargo.toml`, `Cargo.lock` (126,768 bytes, `2026-11-10`), `build.rs`, `tauri.conf.json`, `vite.config.ts`, `capabilities/`, `icons/`, `gen/`, `target/`
  - `src-tauri/src/main.rs` — đăng ký `pub mod cleanup; pub mod core; mod commands;` và `tauri::generate_handler![...]` (20 commands).
  - `src-tauri/src/commands.rs` — Tauri command handlers.
  - `src-tauri/src/cleanup/`: `mod.rs`, `duplicates.rs`, `safety_shield.rs`, `windows.rs`, `wsl_docker.rs`
  - `src-tauri/src/core/`: `mod.rs`, `cleaner/` (`mod.rs`, `scanner.rs`, `executor.rs`, `rules.rs`, `data/builtin_rules.json`, `data/app_knowledge_rules.json`), `developer/mod.rs`, `doc/` (`mod.rs`, `models.rs`, `reader.rs`, `proofreader.rs`, `writer.rs`), `leftovers/mod.rs`, `license/mod.rs`, `scanner/` (`mod.rs`, `walker.rs`), `storage/` (`mod.rs`, `db.rs`, `SPEC.md`)
  - `src-tauri/src/utilities/`: `mod.rs`, `scheduler.rs`

### 1.2 Trạng thái Git & Remote
- Có thư mục `.git/` tại `D:\SEMAS\myoffice\.git`.
- `.git/HEAD` trỏ tới `ref: refs/heads/main`, nhưng `.git/refs/heads/main` và `.git/logs/HEAD` **chưa tồn tại** (repository đã `git init` nhưng chưa có commit nào — trạng thái unborn).
- `.git/config` chỉ có mục `[core]` (`bare = false`, `ignorecase = true`), **chưa có `[remote "origin"]`** (chưa nối GitHub hoặc remote nào).
- Công cụ `gh` CLI chưa được cài trên máy (`Get-Command gh` không tìm thấy); `git` cài sẵn là `git version 2.53.0.windows.2`.

---

## 2. Cargo Workspace & Build Hiện tại

- **Chưa có `Cargo.toml` ở gốc repo** (`D:\SEMAS\myoffice\Cargo.toml` không tồn tại).
- Crate Rust duy nhất hiện tại nằm tại `D:\SEMAS\myoffice\src-tauri\Cargo.toml`:
  - `name = "myoffice"`, `version = "1.0.0"`, `edition = "2021"`
- Đang tồn tại **2 tệp `Cargo.lock`** khác nhau:
  - `D:\SEMAS\myoffice\Cargo.lock` (118,491 bytes, `2026-09-08`) — bản cũ hơn.
  - `D:\SEMAS\myoffice\src-tauri\Cargo.lock` (126,768 bytes, `2026-11-10`) — bản mới hơn khớp `src-tauri/Cargo.toml`.
- `Run_MyOffice.bat` ưu tiên chạy `src-tauri\target\release\myoffice.exe`, fallback `MyOffice.exe` tại gốc. `omni.bat` là script cũ còn trỏ `omnicleaner.exe` và `CARGO_TARGET_DIR=D:\cargo_omnicleaner_build`.
- Chạy `cargo check --manifest-path "D:\SEMAS\myoffice\src-tauri\Cargo.toml"` trong sandbox bị `Access is denied. (os error 5)` khi tạo `src-tauri\target\debug` vì chưa đặt `D:\SEMAS\myoffice` làm active workspace trong phiên.

---

## 3. Phiên bản Rust / Tauri / Dependencies

### 3.1 Toolchain hệ thống
- `rustc`: `1.98.1 (48a229cea 2026-09-01)`
- `cargo`: `1.98.1 (797e8a9bc 2026-08-05)`
- `rustup`: toolchain active mặc định `stable-x86_64-pc-windows-msvc`, target `x86_64-pc-windows-msvc`
- Chưa có `rust-toolchain.toml` ở gốc repo.

### 3.2 Frontend (`package.json`)
- `@tauri-apps/api`: `^2.0.0`
- `@tauri-apps/cli`: `^2.11.4`
- `react`: `^18.3.1`
- `vite`: `^5.4.1`
- `typescript`: `^5.5.4`

### 3.3 Backend Rust (`src-tauri/Cargo.toml` & `src-tauri/Cargo.lock`)
- **Khớp với ADR-002 allowlist (đã khai báo trong `src-tauri/Cargo.toml`):**
  - `tauri = "2.0"` (locked `2.11.5`), `tauri-plugin-shell = "2.0"`, `tauri-build = "2.0"`
  - `serde = "1.0"` (`features = ["derive"]`, locked `1.0.229`)
  - `serde_json = "1.0"`
  - `rayon = "1.10"` (locked `1.12.0`)
  - `blake3 = "1.5"` (locked `1.8.7`)
  - `rusqlite = "0.32"` (`features = ["bundled"]`, locked `0.32.1`)
- **Chưa khai báo trong `src-tauri/Cargo.toml`** (chờ thêm cho crate mới `storage-core` / `xtask` theo ADR-002):
  - `thiserror`, `anyhow`, `tracing`, `tracing-subscriber`, `xxhash-rust` (`xxh3`).
  - *(Lưu ý: `anyhow 1.0.104`, `thiserror 1.0.69 / 2.0.20`, `tracing 0.1.44` đã xuất hiện như transitive dependencies trong `src-tauri/Cargo.lock`).*
- **Dependencies khác đang dùng ở crate cũ `src-tauri`:**
  - `walkdir = "2.5"` (locked `2.5.0`), `winreg = "0.52"`, `zip = "2.2"`, `quick-xml = "0.37"`, `ed25519-dalek = "2.1"`, `hex = "0.4"`, `base64 = "0.22"`, `sha2 = "0.10"`, `chrono = "0.4"`, `regex = "1.10"`, `windows-sys = "0.52"` (`Win32_Foundation`, `Win32_Storage_FileSystem`, `Win32_System_Threading`, `Win32_Security`, `Win32_UI_Shell`).

---

## 4. Vị trí Code Quét Đĩa & Xóa Tệp Hiện tại

| Chức năng | Tệp nguồn | Ký hiệu & Hành vi quan sát | Khoảng cách so với Charter/Conventions |
|---|---|---|---|
| Quét cây thư mục (Treemap) | `src-tauri/src/core/scanner/walker.rs` | `scan_directory_tree`, `FolderNode` dùng `fs::read_dir` + `rayon::into_par_iter()`, bỏ `file_type.is_symlink()`, quá `max_depth` gọi `calculate_dir_size` | Chưa có index DB, mỗi lần mở là traversal lại; `FolderNode.path` dùng `String` thay `PathBuf`; `App.tsx:219` hardcode `"C:\\"` |
| Tính dung lượng & Xóa / Thùng rác | `src-tauri/src/cleanup/windows.rs` | `get_disk_space_bytes` (`GetDiskFreeSpaceExW`), `calculate_dir_size`, `send_to_recycle_bin` (`SHFileOperationW` với `FOF_ALLOWUNDO`) | Chưa có module quarantine với manifest JSON hoàn tác riêng; chưa xử lý đường dẫn dài `\\?\` đồng nhất |
| Smart Clean (quét & thực thi) | `src-tauri/src/core/cleaner/scanner.rs`, `executor.rs`, `rules.rs` | `scan_smart_clean_candidates`, `execute_smart_cleanup` kiểm `SafetyShield::is_system_protected` rồi gọi `send_to_recycle_bin` và ghi SQLite | Dry-run và đối chiếu sai số byte <= 1% chưa chuẩn hóa thành hợp đồng |
| Quét dự án lập trình | `src-tauri/src/core/developer/mod.rs` | `scan_developer_projects` duyệt đệ quy tối đa độ sâu 4, tìm `target/`, `node_modules/`, `.venv/`, `.gradle/` | Không dùng index sẵn |
| Quét App Leftovers | `src-tauri/src/core/leftovers/mod.rs` | `scan_application_leftovers` đối chiếu Registry `Uninstall` với `LOCALAPPDATA`, `APPDATA`, `PROGRAMDATA` | Quét trực tiếp `fs::read_dir` |
| Quét tệp trùng | `src-tauri/src/cleanup/duplicates.rs` | `scan_duplicates` nhóm theo size -> `hash_first_4kb` (`blake3`) -> `hash_full_file` (`blake3`) | Chưa phải băm 3 tầng `xxh3` + `blake3`; có `.unwrap()` tại dòng 72 và 79 |
| Lưới bảo vệ hệ thống | `src-tauri/src/cleanup/safety_shield.rs` | `SafetyShield::is_system_protected` chặn gốc ổ, tên thư mục Windows/System32/Program Files | Chưa kiểm tra tệp OneDrive cloud-only và network path rõ ràng |
| WSL / Docker | `src-tauri/src/cleanup/wsl_docker.rs` | `find_active_wsl_distros`, `configure_wsl_config` (ghi `.wslconfig`), `shrink_wsl_distro` | `scan_wsl_distros` gọi `configure_wsl_config` (ghi file trong bước quét) |

### Vi phạm lint dự kiến nếu áp lên crate cũ (xác nhận lý do chỉ lint crate mới ở B0)
Kết quả tìm kiếm trên `src-tauri/src/*.rs` cho thấy crate cũ đang có `.expect` / `.unwrap`:
- `src-tauri/src/main.rs:33`: `.expect("Lỗi khi khởi chạy hệ thống ứng dụng MyOffice")`
- `src-tauri/src/cleanup/duplicates.rs:72, 79`: `final_duplicates.lock().unwrap()`
- `src-tauri/src/core/license/mod.rs:165, 170`: `.unwrap()`
- `src-tauri/build.rs:3`: `.expect(...)`

---

## 5. Cách Lưu Cache / Database Hiện có

- Triển khai tại `src-tauri/src/core/storage/db.rs` dùng `rusqlite 0.32` (`bundled`).
- **Đường dẫn DB:** `%LOCALAPPDATA%\MyOffice\myoffice.db` (fallback `C:\Temp\MyOffice\myoffice.db`) — **1 file DB chung cho mọi ổ**, chưa có quy tắc chia index per-volume, chưa có kiểm tra từ chối đường dẫn mạng (`UNC` / mapped network drive).
- **Cấu hình SQLite:** `PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA temp_store = MEMORY;`.
- **Schema hiện có (chỉ 2 bảng):**
  1. `snapshots(id, drive_letter, total_bytes, used_bytes, free_bytes, tree_json, created_at)` — lưu toàn bộ cây thư mục dưới dạng 1 chuỗi JSON (`tree_json`). Hàm `get_snapshots(drive)` chỉ trả metadata tổng hợp (`LIMIT 50`).
  2. `cleanup_history(id, session_id, timestamp, total_freed_bytes, items_count, category, details_json)` — lưu lịch sử phiên dọn.
- **Định dạng thời gian:** Dùng chuỗi `RFC3339` (`chrono::Utc::now().to_rfc3339()`), chưa dùng `i64` giây Unix UTC theo `docs/07-conventions.md`.
- **Khoảng trống:** Chưa có bảng index từng `entry`/`dir`, chưa có `cursor` đồng bộ MFT/USN, chưa có quarantine manifest.

---

## 6. Spec Questions (Cần Bùi xác nhận tại cổng G3 trước B0-T02)

1. **SQ-01 — Tạo `Cargo.toml` workspace ở gốc repo:**
   Repo hiện chỉ có `src-tauri/Cargo.toml` và có 2 `Cargo.lock` (`Cargo.lock` cũ ở gốc + `src-tauri/Cargo.lock` mới). Để tạo `crates/storage-core`, `xtask`, `[workspace.lints.clippy]` (mục 4.9), ta cần **tạo mới `Cargo.toml` ở gốc** (`members = ["src-tauri", "crates/storage-core", "xtask"]`, `resolver = "2"`) và hợp nhất về một `Cargo.lock` workspace ở gốc, giữ nguyên nội dung dependencies của `src-tauri/Cargo.toml`. Có đồng ý phương án này không?
2. **SQ-02 — Trạng thái Git chưa có commit & chưa có GitHub remote (ảnh hưởng `step/B0-foundation` và `B0-AC-02`):**
   - Thư mục `.git/` trong `D:\SEMAS\myoffice` hiện chưa có commit nào (unborn `main`) và chưa có remote GitHub.
   - (a) Antigravity có được tạo 1 **commit baseline** của trạng thái repo hiện có trên `main` trước, rồi mới `git checkout -b step/B0-foundation` (để `git diff --stat main...step/B0-foundation` chứng minh được B0-AC-06 không sửa code cũ) không?
   - (b) Vì chưa có GitHub remote (Mục 5.1 chưa rõ), Antigravity sẽ tạo `.github/workflows/ci.yml` theo mẫu 4.12 nhưng **`B0-AC-02` (CI xanh trên runner Windows + liên kết lần chạy CI)** sẽ chưa thể tự kích hoạt cho tới khi repo được đẩy lên GitHub (hoặc có nền tảng CI thay thế). Bùi muốn đẩy repo lên GitHub ở bước này, hay chấp nhận đánh dấu `B0-AC-02` chờ đẩy remote ở G4?
3. **SQ-03 — Tài liệu draft cũ vs Charter Bước 0:**
   Repo hiện có `goal-and-requirements.md`, `architecture.md`, `src-tauri/SPEC.md`, `src-tauri/src/core/storage/SPEC.md`, `src/SPEC.md` ghi định hướng *"chỉ báo cáo, không hash trùng"* từ phiên trước; trong khi Charter B0 (`4.2`) ghi *"quarantine + hoàn tác + dry-run; băm ba tầng + dọn trùng an toàn"*. Theo quy tắc không sửa/xóa tệp cũ, Antigravity sẽ giữ nguyên các tệp ngoài `docs/` đó và tạo bộ `docs/` mới đúng nguyên văn Bước 0 — xác nhận `docs/` là chuẩn duy nhất từ B0/S00 trở đi?
4. **SQ-04 — Quyết định Mục 5 & thông tin `<...>`:**
   - Mục 5.1: Repo MyOffice có nằm trên GitHub không?
   - Mục 5.2: Có chấp nhận chế độ quy trình **Gọn / Đầy đủ** trong `docs/00-charter.md` không?
   - Mục 4.3 `docs/STATE.md`: Trường `Chủ khóa (owner): <công cụ/mô hình>` điền là gì (đề xuất: `Antigravity (Gemini)` )?
5. **SQ-05 — Quyền chạy lệnh build/git trong `D:\SEMAS\myoffice`:**
   Trong sandbox mặc định (khi `D:\SEMAS\myoffice` chưa phải active workspace), `cargo check` và `git -C` bị `Access is denied` / `Permission denied`. Ở bước thực thi B0-T02..T10, sẽ cần chạy `git` và `cargo xtask check` ngoài sandbox (hoặc đặt `D:\SEMAS\myoffice` làm active workspace).

