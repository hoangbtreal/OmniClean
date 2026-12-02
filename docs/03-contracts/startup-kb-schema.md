# Hợp Đồng Dữ Liệu: Bảng Tri Thức Ứng Dụng Khởi Động (`startup-kb-schema.md`)

- **Tệp nguồn:** `crates/storage-core/src/startup/data/startup-kb.json`
- **Phương thức nhúng:** Nhúng trực tiếp vào binary lúc biên dịch bằng `include_str!`.
- **Nguyên tắc so khớp:** So khớp theo tên tệp thực thi (`exe`), không phân biệt hoa thường, sau khi đã bóc tách đường dẫn thư mục và tham số dòng lệnh.

---

## 1. Schema JSON Chi Tiết

```json
{
  "$schema": "http://json-schema.org/draft-07/schema#",
  "title": "StartupKnowledgeBase",
  "type": "array",
  "items": {
    "type": "object",
    "required": ["exe", "title_vi", "description_vi", "advice", "impact", "source"],
    "properties": {
      "exe": {
        "type": "string",
        "description": "Tên tệp thực thi viết thường (ví dụ: spotify.exe)"
      },
      "title_vi": {
        "type": "string",
        "description": "Tên ứng dụng dễ hiểu bằng tiếng Việt (ví dụ: Ứng dụng nghe nhạc Spotify)"
      },
      "description_vi": {
        "type": "string",
        "description": "Giải thích chức năng bình dân và hậu quả cụ thể khi tắt"
      },
      "advice": {
        "type": "string",
        "enum": ["safe", "tradeoff", "keep", "unknown"],
        "description": "Khuyến nghị xử lý: safe (tắt an toàn), tradeoff (cân nhắc đánh đổi), keep (bắt buộc giữ, cấm tắt), unknown (chưa rõ)"
      },
      "impact": {
        "type": "string",
        "enum": ["low", "medium", "high", "unknown"],
        "description": "Mức độ ảnh hưởng đến thời gian khởi động máy tính"
      },
      "source": {
        "type": "string",
        "description": "Nguồn gốc thông tin tri thức (ví dụ: builtin_seed, community, microsoft)"
      }
    }
  }
}
```

---

## 2. Bảng Hạt Giống Ban Đầu (Seed Entries)

```json
[
  {
    "exe": "spotify.exe",
    "title_vi": "Spotify",
    "description_vi": "Ứng dụng nghe nhạc trực tuyến. Tắt mục này giúp máy khởi động nhanh hơn; khi cần nghe nhạc bạn vẫn có thể mở thủ công bình thường.",
    "advice": "safe",
    "impact": "high",
    "source": "builtin_seed"
  },
  {
    "exe": "discord.exe",
    "title_vi": "Discord",
    "description_vi": "Ứng dụng trò chuyện và gọi nhóm. Tắt mục này không ảnh hưởng đến dữ liệu; Discord chỉ chạy khi bạn tự bấm mở.",
    "advice": "safe",
    "impact": "high",
    "source": "builtin_seed"
  },
  {
    "exe": "steam.exe",
    "title_vi": "Steam",
    "description_vi": "Nền tảng quản lý và chơi game Steam. Có thể tắt để giải phóng RAM lúc mở máy; các game vẫn hoạt động bình thường khi mở Steam.",
    "advice": "safe",
    "impact": "high",
    "source": "builtin_seed"
  },
  {
    "exe": "epicgameslauncher.exe",
    "title_vi": "Epic Games Launcher",
    "description_vi": "Trình khởi chạy game của Epic Games. Tắt an toàn để rút ngắn thời gian khởi động.",
    "advice": "safe",
    "impact": "high",
    "source": "builtin_seed"
  },
  {
    "exe": "skype.exe",
    "title_vi": "Skype",
    "description_vi": "Ứng dụng nhắn tin và gọi thoại Skype. Tắt an toàn nếu bạn không cần trực cuộc gọi liên tục.",
    "advice": "safe",
    "impact": "medium",
    "source": "builtin_seed"
  },
  {
    "exe": "onedrive.exe",
    "title_vi": "Microsoft OneDrive",
    "description_vi": "Dịch vụ đồng bộ tệp đám mây của Microsoft. Nếu tắt, tệp trên máy sẽ không tự động đồng bộ lên đám mây cho đến khi bạn mở OneDrive.",
    "advice": "tradeoff",
    "impact": "medium",
    "source": "builtin_seed"
  },
  {
    "exe": "dropbox.exe",
    "title_vi": "Dropbox",
    "description_vi": "Ứng dụng đồng bộ tệp Dropbox. Nếu tắt, quá trình sao lưu tự động sẽ tạm ngừng khi vừa bật máy.",
    "advice": "tradeoff",
    "impact": "medium",
    "source": "builtin_seed"
  },
  {
    "exe": "googledrivefs.exe",
    "title_vi": "Google Drive",
    "description_vi": "Ứng dụng đồng bộ Google Drive. Tắt thì ổ đĩa Google Drive trên máy sẽ không xuất hiện cho đến khi chạy ứng dụng.",
    "advice": "tradeoff",
    "impact": "medium",
    "source": "builtin_seed"
  },
  {
    "exe": "teams.exe",
    "title_vi": "Microsoft Teams",
    "description_vi": "Ứng dụng làm việc nhóm và họp trực tuyến. Nếu tắt, bạn sẽ không nhận được thông báo tin nhắn và cuộc gọi cho đến khi chủ động mở Teams.",
    "advice": "tradeoff",
    "impact": "high",
    "source": "builtin_seed"
  },
  {
    "exe": "ms-teams.exe",
    "title_vi": "Microsoft Teams (Mới)",
    "description_vi": "Phiên bản Teams hiện đại. Nếu tắt, thông báo cuộc họp và tin nhắn sẽ không tự nhận khi vừa bật máy.",
    "advice": "tradeoff",
    "impact": "medium",
    "source": "builtin_seed"
  },
  {
    "exe": "zoom.exe",
    "title_vi": "Zoom Workplace",
    "description_vi": "Ứng dụng hội nghị truyền hình Zoom. Tắt thì Zoom không chạy ngầm, bạn mở họp thủ công khi cần.",
    "advice": "tradeoff",
    "impact": "medium",
    "source": "builtin_seed"
  },
  {
    "exe": "jusched.exe",
    "title_vi": "Bộ Cập Nhật Java",
    "description_vi": "Trình kiểm tra bản vá bảo mật cho môi trường Java. Nếu tắt, các bản vá bảo mật Java sẽ không được nhắc nhở kịp thời.",
    "advice": "tradeoff",
    "impact": "low",
    "source": "builtin_seed"
  },
  {
    "exe": "ituneshelper.exe",
    "title_vi": "iTunes Helper",
    "description_vi": "Dịch vụ phát hiện thiết bị iPhone/iPad cắm vào máy tính. Tắt thì iTunes sẽ không tự mở khi bạn cắm cáp kết nối thiết bị Apple.",
    "advice": "tradeoff",
    "impact": "low",
    "source": "builtin_seed"
  },
  {
    "exe": "securityhealthsystray.exe",
    "title_vi": "Bảo Mật Windows (Windows Security)",
    "description_vi": "Biểu tượng khay hệ thống của Windows Security (Antivirus / Firewall). BẮT BUỘC GIỮ LẠI để bảo vệ an toàn cho máy tính.",
    "advice": "keep",
    "impact": "low",
    "source": "builtin_seed"
  },
  {
    "exe": "rtkauduservice64.exe",
    "title_vi": "Dịch Vụ Âm Thanh Realtek",
    "description_vi": "Trình điều khiển và xử lý âm thanh Realtek Audio. BẮT BUỘC GIỮ LẠI để tránh mất âm thanh hoặc lỗi nhận tai nghe/loa ngoài.",
    "advice": "keep",
    "impact": "low",
    "source": "builtin_seed"
  },
  {
    "exe": "ctfmon.exe",
    "title_vi": "Bộ Gõ & Bàn Phím Windows",
    "description_vi": "Tiến trình điều khiển bộ gõ tiếng Việt, bàn phím ảo và ngôn ngữ nhập liệu. BẮT BUỘC GIỮ LẠI để không bị lỗi gõ phím.",
    "advice": "keep",
    "impact": "low",
    "source": "builtin_seed"
  }
]
```
