export const vi = {
  badge_pro: "Bản Pro",
  storage_free: "trống",
  nav_cat_overview: "TỔNG QUAN & ĐIỀU HÀNH",
  nav_cat_cleanup: "DỌN RÁC & BẢO TRÌ",
  nav_cat_dev: "LẬP TRÌNH & CÔNG CỤ AI",
  nav_cat_files: "TỆP TIN & DỮ LIỆU",
  nav_cat_system: "AN TOÀN & HỆ THỐNG",
  nav_dashboard: "Trung Tâm Điều Hành",
  nav_treemap: "Cây Phân Bổ Dung Lượng",
  nav_smart_clean: "Dọn Dẹp Hệ Thống",
  nav_uninstaller: "Gỡ Cài Đặt & Tàn Dư",
  nav_startup: "Khởi Động & Tối Ưu",
  nav_orphan: "Dọn Tệp Dư Thừa Cũ",
  nav_dev_clean: "Dọn Dự Án Lập Trình",
  nav_wsl: "Thu Gọn Đĩa Ảo Linux",
  nav_duplicates: "Dò Tìm Tệp Trùng Lặp",
  nav_history: "Nhật Ký & Khôi Phục",
  nav_settings: "Cài Đặt & Bản Quyền",
} as const;

export type TranslationKey = keyof typeof vi;
