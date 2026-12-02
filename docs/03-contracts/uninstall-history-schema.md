# Contract Schema Nhật Ký Gỡ Cài Đặt (`uninstall-history.json`)

- **Đường dẫn lưu trữ:** `<data_dir>/uninstall-history.json`
- **Cơ chế ghi:** Ghi nguyên tử qua tệp tạm `.tmp` + `rename`, giới hạn tối đa **1.000 bản ghi** mới nhất.
- **Lưu ý hoàn tác:** Việc gỡ cài đặt ứng dụng không thể hoàn tác. Chỉ các tệp tàn dư được chuyển vào Kho Cách Ly (S04) mới có thể khôi phục.

```typescript
export interface UninstallHistoryRecord {
  id: string;
  timestamp: number; // Unix seconds UTC
  app_name: string;
  version: string;
  publisher: string;
  full_command: string;
  result: "done" | "not_completed" | "failed_to_start";
  note: string;
}
```
