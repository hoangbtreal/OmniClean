# Contract Lệnh Tauri & Sự kiện Index / Action (`tauri-commands`)

- **Trạng thái:** Hiệu lực (Cập nhật S04-T01 · 2026-11-16)
- **Quy tắc chung:** Mọi lệnh Tauri ở lớp giao tiếp là `async` và đẩy công việc đồng bộ của `storage-core` vào `tauri::async_runtime::spawn_blocking`. Trả lỗi dạng chuỗi có mã lỗi chuẩn theo [error-codes.md](error-codes.md) (`"<MÃ>: <mô tả>"`).

---

## 1. Danh sách Lệnh Index (`index_*`)

| Lệnh | Tham số | Kiểu trả về | Ghi chú hành vi |
|---|---|---|---|
| `index_scan_start` | `volume: String`, `backend: Option<String>` (`"auto" \| "mft" \| "traversal"`, mặc định `"auto"`) | `Result<String, String>` (`"ok"`) | Chuẩn hóa `volume` (ví dụ `"C:"`). Nếu ổ này đang quét, trả lỗi bắt đầu bằng `E-IDX-003`. Trong S03, backend `auto` ưu tiên helper thường trú nếu có sẵn. |
| `index_refresh` | `volume: String` | `Result<IndexRefreshDto, String>` | Làm mới nhanh index qua USN Journal delta. Nếu chưa có index hoặc gặp điều kiện rescan, tự động quét lại toàn phần. Phát `index://refreshed`. |
| `index_fast_scan_available` | `volume: String` | `Result<FastScanAvailabilityDto, String>` | Kiểm tra ổ có phải NTFS cố định và có `elevated-helper.exe` cạnh app không; trả `{ available: bool, reason?: string, helper_state: string }`. |
| `index_scan_cancel` | `volume: String` | `Result<String, String>` (`"ok"`) | Bật `CancelToken` cho phiên quét đang chạy của `volume`. Nếu không có phiên nào đang chạy vẫn trả `"ok"`. |
| `index_status` | `volume: String` | `Result<IndexStatusDto, String>` | Trả `{ scan_state, last_sync, files, dirs, bytes }` cho ổ tương ứng (`scan_state` ∈ `"none" \| "running" \| "complete" \| "failed"`). |
| `index_treemap` | `volume: String`, `dir_id: Option<i64>`, `max_nodes: Option<usize>` | `Result<Vec<TreemapNodeDto>, String>` | Mặc định `max_nodes = 300`, `dir_id = None` là gốc ổ. Nếu chưa có index hoàn chỉnh trả lỗi `E-IDX-007`. Nút gộp có `id = -1`, `name = "(các mục nhỏ khác)"`. |
| `index_top_files` | `volume: String`, `min_size: Option<i64>`, `limit: Option<usize>` | `Result<Vec<FileHitDto>, String>` | Trả danh sách tệp lớn nhất thỏa `size >= min_size` (mặc định `1048576` byte, `limit = 100`). Nếu chưa có index hoàn chỉnh trả lỗi `E-IDX-007`. |

---

## 2. Danh sách Lệnh Action Engine (`action_*`) (S04)

| Lệnh | Tham số | Kiểu trả về | Ghi chú hành vi |
|---|---|---|---|
| `action_plan` | `kind: String`, `paths: Vec<String>`, `policy: Option<String>` | `Result<PlanDto, String>` | Chạy thử (dry-run): không đổi gì trên đĩa, lọc qua hàng rào `guard`, phân loại backend (`vault` hoặc `recycle`), tính toán `plan_hash` (hết hạn sau 10 phút). |
| `action_execute` | `plan_id: String`, `plan_hash: String`, `confirm: bool` | `Result<BatchSummaryDto, String>` | Thực thi kế hoạch: ghi trước `manifest.json`, chuyển từng mục nguyên tử, phát sự kiện tiến độ, cập nhật trạng thái lô. Từ chối nếu băm sai (`E-QUA-004`) hoặc hết hạn (`E-QUA-005`). |
| `action_undo` | `batch_id: String`, `item_seqs: Option<Vec<u32>>` | `Result<UndoSummaryDto, String>` | Hoàn tác tệp/thư mục về vị trí gốc. Nếu đích bị chiếm, đổi tên hậu tố `(khôi phục)`, tuyệt đối không ghi đè (`E-QUA-007`). |
| `action_list_batches` | `volume: Option<String>` | `Result<Vec<BatchInfoDto>, String>` | Liệt kê danh sách các lô đã xử lý trong Kho cách ly để hiển thị trên màn Lịch sử & Khôi phục. |
| `action_purge` | `batch_id: String`, `confirm: bool` | `Result<PurgeSummaryDto, String>` | Xóa vĩnh viễn các mục trong kho cách ly của lô đã chọn (`status = moved`). Yêu cầu `confirm = true`. Đây là nơi duy nhất xóa cứng dữ liệu trong kho. |

### 2.1 Kiểu dữ liệu DTO Action Engine trả về Frontend

- **`PlanDto`**:
  ```typescript
  interface PlanDto {
    plan_id: string;
    plan_hash: string;
    expires_at: number;
    kind: string;
    volume_key: string;
    items: PlanItemDto[];
    totals: PlanTotalsDto;
    warnings: PlanWarningDto[];
    blocked: PlanBlockedDto[];
  }
  interface PlanItemDto {
    seq: number;
    path: string;
    is_dir: boolean;
    backend: "vault" | "recycle";
    size_bytes: number;
    file_count: number;
  }
  interface PlanTotalsDto {
    items: number;
    files: number;
    dirs: number;
    bytes_moved: number;
    bytes_reclaimable_on_purge: number;
  }
  interface PlanWarningDto {
    level: "info" | "confirm";
    path: string;
    message: string;
    code: string; // ví dụ "cloud_sync", "hardlink"
  }
  interface PlanBlockedDto {
    path: string;
    reason: string;
    code: string; // ví dụ "E-QUA-001"
  }
  ```
- **`BatchSummaryDto`**:
  ```typescript
  interface BatchSummaryDto {
    batch_id: string;
    state: string;
    items_moved: number;
    items_failed: number;
    items_unverified: number;
    bytes_moved: number;
  }
  ```
- **`UndoSummaryDto`**:
  ```typescript
  interface UndoSummaryDto {
    batch_id: string;
    restored: number;
    renamed: number;
    failed: number;
  }
  ```
- **`BatchInfoDto`**:
  ```typescript
  interface BatchInfoDto {
    batch_id: string;
    created_at: number;
    kind: string;
    volume_key: string;
    state: string;
    totals: PlanTotalsDto;
    acl_hardened: boolean;
  }
  ```
- **`PurgeSummaryDto`**:
  ```typescript
  interface PurgeSummaryDto {
    batch_id: string;
    purged_items: number;
    freed_bytes: number;
  }
  ```

---

## 3. Sự kiện đẩy từ Backend → Frontend (`app.emit`)

| Tên sự kiện | Payload | Tần suất / Điều kiện |
|---|---|---|
| `index://progress` | `{ volume: string, backend: string, files: number, dirs: number, bytes: number, elapsed_ms: number }` | Tối đa 10 lần/giây khi đang quét |
| `index://done` | `{ volume: string, backend: string, files: number, dirs: number, bytes: number, errors: number, elapsed_ms: number }` | Phát khi hoàn thành quét |
| `index://refreshed` | `{ volume: string, mode: string, applied: number, duration_ms: number }` | Phát khi làm mới nhanh xong |
| `index://error` | `{ volume: string, backend?: string, code: string, message: string }` | Phát khi quét/refresh gặp lỗi |
| `action://progress` | `{ batch_id: string, done: number, total: number, bytes_moved: number }` | Tối đa 10 lần/giây khi đang `execute` |
| `dup://progress` | `{ run_id: number, phase: string, files_done: number, files_total: number, bytes_done: number, bytes_total: number, elapsed_ms: number }` | Tối đa 10 lần/giây trong các pha quét tệp trùng |
| `dup://estimate` | `{ run_id: number, groups: number, bytes_to_read: number, eta_secs: number }` | Phát khi Tầng 2 ước tính > 2 GiB, chờ người dùng xác nhận tiếp tục |

---

## 4. Danh sách Lệnh Quét & Dọn Tệp Trùng Lặp (`dup_*`) (S05)

| Lệnh | Tham số | Kiểu trả về | Ghi chú hành vi |
|---|---|---|---|
| `dup_scan_start` | `volume: String`, `min_size: Option<u64>`, `exclude: Option<Vec<String>>`, `keep_folders: Option<Vec<String>>`, `include_appdata: Option<bool>` | `Result<DupRunSummaryDto, String>` | Bắt đầu quét tệp trùng ba tầng. Trả `{ run_id, state, ... }`. Nếu đang có phiên chạy trên ổ, trả `E-DUP-003`. Chưa có index: `E-DUP-004`. |
| `dup_scan_cancel` | `run_id: i64` | `Result<String, String>` (`"ok"`) | Bật cờ hủy phiên quét tệp trùng. Phản hồi và dừng trong vòng 2 giây. |
| `dup_scan_continue` | `run_id: i64` | `Result<DupRunSummaryDto, String>` | Xác nhận tiếp tục sau khi tạm dừng do ước tính băm Tầng 2 lớn hơn 2 GiB. |
| `dup_groups` | `run_id: i64`, `page: u32`, `page_size: u32`, `sort: Option<String>` | `Result<Vec<DupGroupDto>, String>` | Đọc danh sách các nhóm trùng phân trang từ SQLite (tránh phình RAM). Sắp xếp theo `reclaimable DESC` mặc định. |
| `dup_members` | `run_id: i64`, `group_id: i64` | `Result<Vec<DupMemberDto>, String>` | Đọc danh sách thành viên của một nhóm trùng cụ thể kèm cờ `keep`. |
| `dup_set_keep` | `run_id: i64`, `group_id: i64`, `keep_seqs: Vec<u32>` | `Result<String, String>` (`"ok"`) | Người dùng tùy biến chọn bản giữ lại. Từ chối ngay nếu không còn bản giữ lại nào (`E-DUP-001`). |
| `dup_make_plan` | `run_id: i64`, `group_ids: Option<Vec<i64>>` | `Result<PlanDto, String>` | Lập kế hoạch dọn dẹp qua `action::plan` S04 với `kind = dedupe`, kiểm tra thành viên còn tồn tại (`E-DUP-002`) và đính kèm `preconditions` bảo vệ bản giữ lại. |


---

## 5. Danh sách Lệnh Dọn Rác Lập Trình (`devclean_*`) (S06)

| Lệnh | Tham số | Kiểu trả về | Ghi chú hành vi |
|---|---|---|---|
| `devclean_scan_start` | `volume: String`, `inactive_days: Option<u32>`, `include_active: Option<bool>` | `Result<DevRunSummaryDto, String>` | Bắt đầu quét nhận diện dự án cũ trên volume. Chưa có index: `E-DEV-001`. Trả về `run_id` và tóm tắt ban đầu. |
| `devclean_scan_cancel` | `run_id: i64` | `Result<String, String>` (`"ok"`) | Bật cờ hủy phiên quét dự án lập trình. |
| `devclean_projects` | `run_id: i64`, `page: u32`, `page_size: u32`, `sort: Option<String>` | `Result<Vec<DevProjectDto>, String>` | Đọc danh sách dự án phát hiện được phân trang từ bộ nhớ cache của phiên quét. Sắp theo `total_bytes DESC` mặc định. |
| `devclean_make_plan` | `run_id: i64`, `selection: Vec<DevSelectionDto>` | `Result<PlanDto, String>` | Lập kế hoạch dọn dẹp qua S04 `action::plan` với `kind = devclean`, `policy = vault`. Đọc lại trực tiếp kiểm tra tệp đánh dấu (`preconditions`) và trạng thái Git. Nếu ứng viên bị thay đổi hoặc mất, báo lỗi `E-DEV-003`. |

### Sự kiện đẩy cho DevClean:
| Tên sự kiện | Payload | Tần suất / Điều kiện |
|---|---|---|
| `devclean://progress` | `{ run_id: number, phase: string, projects_found: number, done: number, total: number }` | Tối đa 10 lần/giây trong các pha `discover`, `activity`, `git` |

---

## 6. Danh sách Lệnh Thu Gọn Đĩa Ảo WSL2 (`wsl_*`) (S07)

| Lệnh | Tham số | Kiểu trả về | Ghi chú hành vi |
|---|---|---|---|
| `wsl_list` | không | `Result<Vec<WslDistroDto>, String>` | Đọc registry `HKCU\...\Lxss`, liệt kê các bản phân phối WSL2 (`Version = 2`), cờ sparse, phát hiện đĩa Docker. Không cần quyền cao. |
| `wsl_analyze` | `id: String`, `consent: bool` | `Result<WslUsageDto, String>` | Hỏi ý kiến người dùng trước khi khởi động distro để chạy lệnh `df -B1 --output=used,size /` đo dung lượng thực tế. Nếu `consent = false`, từ chối chạy. |
| `wsl_compact_plan` | `id: String`, `trim: Option<bool>` | `Result<WslPlanDto, String>` | Lập kế hoạch thu gọn (dry-run): không đổi gì trên đĩa, tính `plan_hash` (hết hạn 10 phút), kiểm tra dung lượng trống > `max(2 GiB, 5% kích thước đĩa)` (`E-WSL-004`), chặn đĩa sparse (`E-WSL-003`), cảnh báo đầy đủ tiếng Việt. |
| `wsl_compact_execute` | `plan_id: String`, `plan_hash: String`, `confirm: bool` | `Result<WslResultDto, String>` | Thực thi thu gọn: nâng quyền UAC trước (`E-WSL-009`), chạy `fstrim -av`, tắt `wsl --shutdown`, chờ nhả đĩa (`E-WSL-005`), truyền lệnh cho `diskpart` qua stdin của helper, kiểm tra sau (`E-WSL-008`). Vô hiệu hóa nút hủy trong pha compacting. |
| `wsl_convert_nonsparse` | `id: String`, `confirm: bool` | `Result<String, String>` (`"ok"`) | Chuyển đĩa sparse về thường qua `wsl.exe --manage <tên> --set-sparse false` khi người dùng chủ động bấm xác nhận. |

### Sự kiện đẩy cho WSL Compact:
| Tên sự kiện | Payload | Tần suất / Điều kiện |
|---|---|---|
| `wsl://progress` | `{ phase: string, message: string }` | Phát khi chuyển đổi các pha: `analyzing`, `trim`, `shutdown`, `waiting_release`, `elevating`, `compacting`, `verifying`. |

---

## 7. Danh sách Lệnh Khởi Động & Dịch Vụ Chỉ-Đọc (`startup_*`, `services_*`, `tasks_*`) (S08)

| Lệnh | Tham số | Kiểu trả về | Ghi chú hành vi |
|---|---|---|---|
| `startup_list` | không | `Result<Vec<StartupItemDto>, String>` | Liệt kê các mục khởi động từ 5 nguồn (HKCU Run, HKLM Run, HKLM Run32, HKCU Startup Folder, Common Startup Folder). Tra cứu KB để gán nhãn khuyến nghị (`safe`, `tradeoff`, `keep`, `unknown`). Đọc trạng thái từ `StartupApproved`. |
| `startup_set_enabled` | `itemId: String`, `enabled: bool`, `expectedState: String` | `Result<StartupChangeDto, String>` | Bật hoặc tắt mục khởi động. Ghi cấu trúc 12-byte vào khóa `StartupApproved` tương ứng ở HKCU. Cấm tắt mục `keep` (`E-STU-001`). Kiểm tra `expectedState` chống cạnh tranh (`E-STU-003`). Ghi log lịch sử atomic. |
| `startup_history` | `limit: Option<usize>` | `Result<Vec<StartupChangeDto>, String>` | Đọc lịch sử các thao tác bật/tắt gần nhất từ `startup-history.json` (mặc định 50 mục). |
| `startup_undo` | `changeId: String` | `Result<String, String>` (`"ok"`) | Hoàn tác thao tác bật/tắt bằng cách khôi phục byte cũ (`old_bytes`) hoặc xóa cờ trong `StartupApproved`. |
| `services_list` | không | `Result<Vec<ServiceItemDto>, String>` | Liệt kê tất cả dịch vụ Windows ở chế độ chỉ-đọc qua SCM (`OpenSCManagerW`, `EnumServicesStatusExW`, `QueryServiceConfigW`). Phân loại Microsoft vs Bên thứ ba. Tuyệt đối không có lệnh sửa/xóa/dừng dịch vụ. |
| `tasks_list` | không | `Result<Vec<TaskItemDto>, String>` | Liệt kê các tác vụ lập lịch chỉ-đọc kích hoạt khi khởi động hoặc đăng nhập (Logon / Boot trigger). Tuyệt đối không sửa đổi tác vụ. |

### 7.1 Kiểu dữ liệu DTO S08 Frontend

```typescript
export type StartupScope = 'hkcu_run' | 'hklm_run' | 'hklm_run32' | 'folder_user' | 'folder_common';
export type Recommendation = 'safe' | 'tradeoff' | 'keep' | 'unknown';
export type ItemState = 'enabled' | 'disabled' | 'unknown';

export interface StartupItemDto {
  id: string;
  name: string;
  command: string;
  scope: StartupScope;
  scope_display: string;
  state: ItemState;
  can_toggle: boolean;
  recommendation: Recommendation;
  reason: string;
  publisher?: string | null;
  file_exists: boolean;
  target_path?: string | null;
}

export interface StartupChangeDto {
  change_id: string;
  item_id: string;
  item_name: string;
  timestamp: string;
  action: 'enable' | 'disable';
  old_bytes: number[];
  new_bytes: number[];
  reverted: boolean;
}

export interface ServiceItemDto {
  service_name: string;
  display_name: string;
  status: 'running' | 'stopped' | 'paused' | 'other';
  start_type: 'boot' | 'system' | 'auto' | 'demand' | 'disabled' | 'unknown';
  binary_path?: string | null;
  is_microsoft: boolean;
}

export interface TaskItemDto {
  task_name: string;
  task_path: string;
  enabled: boolean;
  triggers: string[];
  actions: string[];
}
```

---

## 8. Danh sách Lệnh Dọn Cache Trình Duyệt (`browser_*`) (S10)

| Lệnh | Tham số | Kiểu trả về | Ghi chú hành vi |
|---|---|---|---|
| `browser_scan` | Không | `Result<Vec<BrowserInfoDto>, String>` | Quét toàn bộ hồ sơ các trình duyệt đã cài đặt (Chrome, Edge, Brave, Firefox), tính dung lượng các mục cache trong allowlist, đo `indexeddb_bytes` và kiểm tra trạng thái tiến trình `running`. |
| `browser_running` | `family: String` | `Result<bool, String>` | Kiểm tra xem họ trình duyệt (`"chrome"`, `"edge"`, `"brave"`, `"firefox"`) có tiến trình nào đang chạy không (loại trừ `msedgewebview2.exe`). |
| `browser_make_plan` | `selection: Vec<BrowserSelectionDto>`, `mode: Option<String>` | `Result<PlanDto, String>` | Kiểm tra `running` (E-BRW-001), thẩm định allowlist (E-BRW-004), tạo kế hoạch qua `action::plan` S04 với `kind = "other"`, `policy = "vault"`, kèm preconditions trên tệp `Preferences`. |

### 8.1 Kiểu dữ liệu DTO S10 Frontend

```typescript
export type BrowserFamily = 'chrome' | 'edge' | 'brave' | 'firefox';

export interface BrowserDirDto {
  rel_path: string;
  bytes: number;
  files: number;
}

export interface BrowserProfileDto {
  name: string;
  path: string;
  dirs: BrowserDirDto[];
  bytes: number;
  indexeddb_bytes: number;
}

export interface BrowserInfoDto {
  family: BrowserFamily;
  name: string;
  running: boolean;
  profiles: BrowserProfileDto[];
  bytes: number;
  indexeddb_bytes: number;
}

export interface BrowserSelectionDto {
  family: BrowserFamily;
  profile: string;
  rel_paths: string[];
}
```

---

## 9. Danh sách Lệnh Gỡ Cài Đặt Sâu (`uninstall_*`, `leftovers_*`) (S11)

| Lệnh | Tham số | Kiểu trả về | Ghi chú hành vi |
|---|---|---|---|
| `uninstall_list` | `include_hidden?: bool` | `Result<Vec<InstalledApp>, String>` | Đọc Registry `Uninstall` (HKLM 64/32, HKCU) chỉ đọc, phân loại `hidden/blocked/warn/normal`, đo `real_size` khi có `InstallLocation`. |
| `uninstall_plan` | `app_id: String`, `silent?: bool` | `Result<UninstallPlan, String>` | Phân tích lệnh an toàn (`E-UNI-001`..`003`), tạo `plan_id` + `plan_hash` (TTL 10 phút). |
| `uninstall_run` | `plan_id: String`, `plan_hash: String`, `confirm: bool` | `Result<UninstallResult, String>` | Khởi chạy trình gỡ qua `ShellExecuteExW`, phát sự kiện `uninstall://state`, kiểm tra khóa biến mất. |
| `leftovers_scan` | `app_id: String`, `manual_confirm?: bool` | `Result<Leftovers, String>` | Quét tàn dư tệp theo khớp tên chính xác trong vị trí cho phép và liệt kê khóa registry chỉ-xem. |
| `leftovers_make_plan` | `selection: Vec<LeftoverSelection>`, `mode?: String` | `Result<PlanDto, String>` | Tạo kế hoạch S04 (`kind = other`, `policy = vault` hoặc `purge_install_dir` cho `InstallLocation`). |
| `uninstall_history` | `limit?: usize` | `Result<Vec<UninstallHistoryRecord>, String>` | Đọc lịch sử từ `uninstall-history.json`. |


