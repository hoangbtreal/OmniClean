# Tổng hợp Thực chiến Dọn Rác Vibecode từ `D:\SEMAS` cho Omniclean (`S06 DevClean` + `S16 Vibe Code Orphan Cleaner`)

**Ngày lập:** 2026-12-01  
**Đích nhận:** `D:\SEMAS\omnicleaner` (tham chiếu `ADR-008-devclean.md`, `ADR-005-action-engine.md`, `CURRENT_STATE.md` mục `orphan/ S16`)  
**Nguồn dữ liệu thực nghiệm:** Chiến dịch dọn dẹp `D:\SEMAS\` Pha 0–5 (giảm root **237 → 29 file**, giải phóng **~2.61 GB** mà 0 mất mát WIP/tài liệu).

---

## 1. Bối cảnh & Khoảng trống từ `S06 DevClean` hiện tại

`S06 DevClean` (được ghi nhận trong `docs/01-decisions/ADR-008-devclean.md` và `docs/STATE.md`) đã xử lý tốt 10 hệ sinh thái truyền thống (`node_modules`, `target`, `.venv` với `pyvenv.cfg`, `__pycache__`, `.NET`, Maven, Gradle, Flutter) cùng an toàn Git và S04 Action Engine Vault.

Tuy nhiên, thực chiến tại `D:\SEMAS` cho thấy **rác lập trình thời AI/Vibecode (~2.61 GB)** phát sinh từ agent và quy trình đa repo/worktree có các mẫu hình mà bộ luật S06 cũ chưa nhận diện hoặc nếu xóa theo luật filesystem thô sẽ gây mất dữ liệu nghiêm trọng.

---

## 2. Sáu Nhóm Luật & Cổng An Toàn Mới Đề Xuất cho Omniclean (`S06+` / `S16`)

### Nhóm 1 — AI Knowledge Graph & Indexer Caches
- **Mẫu thực tế:** `graphify-out/` (6,211 files, **296.07 MB**), `.thinkrail-graphify-backups/`, `.thinkrail-graphify-staging/`, `.pytest_cache` đứng độc lập ngoài dự án chuẩn.
- **Quy tắc đề xuất:** Nhận diện nhóm `ai_indexers` (Confidence: High nếu có thể tái tạo; đặt ngưỡng bảo vệ nếu nằm trong đường dẫn canonical `tools/graphify/reports/`).

### Nhóm 2 — Git Worktree Safe Harvester (Quan trọng nhất)
- **Mẫu thực tế:** `.worktrees/p0` (**1.22 GB**, 6,431 files) tưởng là rác cũ (`0` commit ahead/behind `main`), nhưng khi kiểm tra lại chứa **3 file WIP chưa commit** (`+387/-44` dòng) khác hash với workspace chính; `.worktrees/tin-tuc-t0-1` thuộc **nested sub-git repo** (`D:\SEMAS\Tin_tuc`) chứa commit mới chưa merge.
- **Quy tắc đề xuất:**
  1. Cấm xóa trực tiếp thư mục `.worktrees/*` bằng filesystem walk.
  2. Kiểm tra `git worktree list` + `git status --short` + `git branch --contains <HEAD>` (hỗ trợ cả nested sub-repos).
  3. Nếu worktree có WIP chưa commit hoặc commit chưa merge: chuyển sang luồng **Auto-Patch Backup** (xuất `git diff` + copy untracked vào S04 Vault/Archive) rồi mới gọi `git worktree remove` + `git worktree prune`.

### Nhóm 3 — Content-Before-Name Gate (Chống xóa nhầm file tên lỗi)
- **Mẫu thực tế:**
  - 2 file 0 bytes ở root mang tên lỗi redirect shell (`, req=+str(...)`, `, resolved)...`), `.tmp` (0B), Office lock `~$*.docx` (162B) → **Rác 0% rủi ro**.
  - File `` (code point `U+F05C`, 7,408 B) nhìn tên như ký tự rác, nhưng kiểm tra nội dung lại là **git diff/patch 177 dòng** của `omnichannel_chat.js`.
- **Quy tắc đề xuất:**
  - File `0 bytes` tên lỗi / lock `~$*` → xóa vào Vault hoặc purge ngay.
  - File `> 0 bytes` có tên bất thường hoặc không phần mở rộng → sniff magic bytes & đếm dòng; nếu là text/diff/code `> 100` dòng → **Archive vào Vault** thay vì xóa thẳng.

### Nhóm 4 — Floating One-off Scripts & Quarantine TTL ("Scream Test")
- **Mẫu thực tế:** 188 script `v16_*`, `check_*.sh`, `patch*.py`, `update_m*.py` ở root; `scratch/` (91 files); `tmp/` (844 MB); `.m08`–`.m12-staging/`.
- **Quy tắc đề xuất:** Phân tầng Confidence Medium qua S04 Vault với chính sách **Quarantine + TTL**:
  - `tmp/`, log tunnel (`ngrok`, `cloudflared`): TTL **7 ngày**.
  - Task drafts / one-off vibecode scripts: Quarantine **14–30 ngày** (kèm manifest SHA-256).
  - Archive / legacy module backups: TTL **90 ngày** (`trade.rar` 194.9 MB, `knorm_V1_ARCHIVE_20260712`, `SCIENCE_BACKUP_20260613`).

### Nhóm 5 — Canonical Dedupe bằng SHA-256
- **Mẫu thực tế:** `D:\SEMAS\v16_seed_phase3.py`, `v16_danh_muc_xe.json`, `v16_loai_dich_vu.json` trùng SHA-256 100% với bản chuẩn bên trong `products/Gara_V16/scripts/` và `data/`.
- **Quy tắc đề xuất:** Tận dụng engine băm BLAKE3/SHA-256 của S05/S05b: nếu phát hiện file ngoài thư mục chuẩn trùng hash 100% với bản nằm trong thư mục canonical của dự án → đề xuất xóa bản thừa ở root.

### Nhóm 6 — Secret, Symlink & Registry Reference Guard
- **Mẫu thực tế:** `AgnesAPIKeys.py` (chứa key pattern), `.env`, `D:\SEMAS\skills\` (đang được `nexus\REGISTRY.json` trỏ tới), WSL symlink `apps/channel_hub -> /mnt/d/SEMAS/products/Gara_V16/channel_hub`.
- **Quy tắc đề xuất:** Trước khi đưa đường dẫn vào `BatchKind::Devclean` / `S16`:
  1. Quét regex secret (`sk-`, `AIza`, `TOKEN`, `.env*`) → **BLOCK mặc định**.
  2. Quét JSON/YAML registry hoặc `package.json`/symlink đích để tránh gán nhãn "orphan" cho thư mục đang được tham chiếu gián tiếp.

---

## 3. Khung Pipeline 4 Tầng Đề Xuất cho `omniclean`

```text
[Tầng 0: Pre-Flight]  Git + Nested Repo + Worktree + Secret/Registry Guard
         │
         ├──► [Tầng 1: Instant Safe]     0B mangled files, ~$* locks, *.rdb, sai-OS *.deb, cache tái tạo, SHA trùng canonical
         ├──► [Tầng 2: Vault Quarantine] Floating vibecode scripts, .m*-staging, .bak, logs/tasks theo TTL 7/30/90 ngày
         └──► [Tầng 3: Worktree Harvest] Backup WIP patch + untracked -> git worktree remove + prune
```
