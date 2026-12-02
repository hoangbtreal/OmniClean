# Contract Manifest Schema (`manifest-schema`)

- **Trạng thái:** Hiệu lực (S04-T01 · 2026-11-16)
- **Phiên bản Schema:** `1`
- **Định dạng:** JSON, khóa dạng `snake_case`, lưu tại `<ổ>:/$MyOffice.Quarantine/<batch_id>/manifest.json`

---

## 1. Cấu trúc tổng thể của `manifest.json`

Mỗi lô thao tác (batch) có một tệp `manifest.json` duy nhất đại diện cho toàn bộ các mục được lên kế hoạch và xử lý trong lô.

```json
{
  "schema": 1,
  "batch_id": "20261116-143000-a1b2c3",
  "created_at": 1794801000,
  "app_version": "1.0.0",
  "kind": "user_delete",
  "volume_key": "C:",
  "plan_hash": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
  "acl_hardened": true,
  "state": "complete",
  "totals": {
    "items": 2,
    "files": 10,
    "dirs": 2,
    "bytes_moved": 1048576,
    "bytes_reclaimable_on_purge": 1048576
  },
  "items": [
    {
      "seq": 1,
      "original_path": "C:\\Users\\User\\Downloads\\sample.zip",
      "is_dir": false,
      "backend": "vault",
      "store_name": "1-f4a2b9c0",
      "bin_deleted_at": null,
      "size_bytes": 1048576,
      "file_count": 1,
      "modified_at": 1794700000,
      "attrs": 32,
      "nlink_info": "exact",
      "status": "moved",
      "error_code": null
    }
  ]
}
```

---

## 2. Chi tiết các trường dữ liệu

### 2.1 Cấp Lô (`Batch`)

| Tên trường | Kiểu dữ liệu | Ý nghĩa & Quy tắc |
|---|---|---|
| `schema` | `u32` | Phiên bản schema, cố định là `1`. |
| `batch_id` | `String` | Dạng `YYYYMMDD-HHMMSS-<6 ký tự>`, sinh bằng băm blake3 của thời gian và PID. |
| `created_at` | `i64` | Thời gian tạo lô (giây Unix UTC). |
| `app_version` | `String` | Phiên bản ứng dụng (`1.0.0`). |
| `kind` | `String` | Loại tác vụ: `"user_delete"`, `"dedupe"`, `"devclean"`, `"other"`. |
| `volume_key` | `String` | Khóa phân vùng ổ đĩa (ví dụ `"C:"`). |
| `plan_hash` | `String` | Băm blake3 của kế hoạch đã được người dùng duyệt. |
| `acl_hardened` | `bool` | `true` nếu phân quyền thư mục kho thành công bằng `icacls`, `false` nếu thất bại. |
| `state` | `String` | Trạng thái lô: `"open"`, `"complete"`, `"partially_restored"`, `"restored"`, `"purged"`. |
| `totals` | `Object` | Tổng kết: `items` (u32), `files` (u64), `dirs` (u64), `bytes_moved` (u64), `bytes_reclaimable_on_purge` (u64). |
| `items` | `Array` | Danh sách các mục trong lô (chi tiết bên dưới). |

### 2.2 Cấp Mục (`Item`)

| Tên trường | Kiểu dữ liệu | Ý nghĩa & Quy tắc |
|---|---|---|
| `seq` | `u32` | Thứ tự số tự nhiên từ `1`. |
| `original_path` | `String` | Đường dẫn tuyệt đối ban đầu của mục. |
| `is_dir` | `bool` | `true` nếu là thư mục, `false` nếu là tệp. |
| `backend` | `String` | Backend xử lý: `"vault"` (Kho cách ly) hoặc `"recycle"` (Thùng rác). |
| `store_name` | `Option<String>` | Trong kho: `<seq>-<8 ký tự băm của original_path>`. Trong Thùng rác: ID mục nếu có. |
| `bin_deleted_at` | `Option<i64>` | Thời điểm gửi vào Thùng rác (nếu dùng backend `"recycle"`). |
| `size_bytes` | `u64` | Kích thước dung lượng byte của mục. |
| `file_count` | `u64` | Số tệp chứa bên trong (nếu là thư mục). |
| `modified_at` | `i64` | Thời gian sửa đổi lần cuối (giây Unix UTC). |
| `attrs` | `u32` | Thuộc tính tệp Win32 (`dwFileAttributes`). |
| `nlink_info` | `String` | Độ tin cậy hardlink: `"exact"` hoặc `"unknown"`. |
| `status` | `String` | Trạng thái mục: `"planned"`, `"moved"`, `"failed"`, `"restored"`, `"purged"`, `"unverified"`. |
| `error_code` | `Option<String>` | Mã lỗi chuẩn khi `failed` hoặc `unverified` (ví dụ `"E-QUA-008"`). |

---

## 3. Quy tắc Ghi & Toàn vẹn Nhật ký
1. **Ghi trước (Write-Ahead):** Trước khi di chuyển bất kỳ tệp nào, tệp `manifest.json` phải được ghi với trạng thái lô `"open"` và toàn bộ mục ở trạng thái `"planned"`.
2. **Ghi nguyên tử (Atomic Swap):** Mọi lần cập nhật manifest đều ghi ra `manifest.json.tmp` rồi gọi `rename` ghi đè nguyên tử.
3. **Phục hồi sau sự cố (`recover`):** Khi khởi động, quét các thư mục lô có `state == "open"` để hòa giải trạng thái từng mục.
