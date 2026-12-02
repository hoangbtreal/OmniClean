fn main() {
    tauri_build::try_build(tauri_build::Attributes::new())
        .expect("Không thể kích hoạt trình đóng gói tự động Tauri");
}
