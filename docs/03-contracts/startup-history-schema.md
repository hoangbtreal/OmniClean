# Hợp Đồng Dữ Liệu: Nhật Ký Lịch Sử Khởi Động (`startup-history-schema.md`)

- **Tệp lưu trữ:** `$APPDATA/myoffice/startup-history.json` (hoặc thư mục dữ liệu ứng dụng tương ứng)
- **Giới hạn lưu trữ:** Tối đa 1.000 bản ghi gần nhất (FIFO xoay vòng khi vượt quá).
- **Cơ chế ghi:** Ghi nguyên tử Write-Ahead: ghi ra tệp tạm `.tmp` trong cùng thư mục rồi đổi tên (`atomic rename`).

---

## 1. Schema JSON Chi Tiết

```json
{
  "$schema": "http://json-schema.org/draft-07/schema#",
  "title": "StartupHistory",
  "type": "object",
  "required": ["version", "changes"],
  "properties": {
    "version": {
      "type": "integer",
      "enum": [1]
    },
    "changes": {
      "type": "array",
      "items": {
        "type": "object",
        "required": [
          "change_id",
          "at",
          "item_id",
          "source",
          "name",
          "registry_key",
          "value_name",
          "new_bytes",
          "action"
        ],
        "properties": {
          "change_id": {
            "type": "string",
            "description": "UUID v4 hoặc chuỗi băm duy nhất định danh thao tác thay đổi"
          },
          "at": {
            "type": "integer",
            "description": "Mốc thời gian Unix Epoch tính bằng giây (UTC)"
          },
          "item_id": {
            "type": "string",
            "description": "Mã băm ổn định định danh mục khởi động (kết hợp source và name)"
          },
          "source": {
            "type": "string",
            "enum": ["hkcu_run", "hklm_run", "hklm_run32", "folder_user", "folder_common"]
          },
          "name": {
            "type": "string",
            "description": "Tên giá trị trong Run hoặc tên tệp .lnk trong Startup folder"
          },
          "registry_key": {
            "type": "string",
            "description": "Đường dẫn khóa StartupApproved đã ghi cờ (ví dụ: HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run)"
          },
          "value_name": {
            "type": "string",
            "description": "Tên giá trị cờ nhị phân (trùng tên mục hoặc tên tệp .lnk)"
          },
          "old_bytes": {
            "type": ["string", "null"],
            "description": "Chuỗi Hex 24 ký tự (12 byte) của cờ trước khi thay đổi, hoặc null nếu trước đó chưa từng có cờ"
          },
          "new_bytes": {
            "type": "string",
            "description": "Chuỗi Hex 24 ký tự (12 byte) của cờ sau khi thay đổi"
          },
          "action": {
            "type": "string",
            "enum": ["disable", "enable", "undo"]
          }
        }
      }
    }
  }
}
```

---

## 2. Ví Dụ Bản Ghi

```json
{
  "version": 1,
  "changes": [
    {
      "change_id": "chg-7f9a1c2d3e4b5a6c",
      "at": 1732000000,
      "item_id": "item-hkcu_run-spotify",
      "source": "hkcu_run",
      "name": "Spotify",
      "registry_key": "HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
      "value_name": "Spotify",
      "old_bytes": "020000000000000000000000",
      "new_bytes": "03000000a0b1c2d3e4f50607",
      "action": "disable"
    }
  ]
}
```
