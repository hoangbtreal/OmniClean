import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  // Cấu hình cổng cố định để Tauri V2 nạp giao diện không bị lệch pha
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"], // Bỏ qua thư mục Rust để tránh lặp chu kỳ hot-reload
    },
  },
});
