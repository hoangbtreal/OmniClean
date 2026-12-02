use crate::core::doc::models::TextEdit;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;

pub fn save_docx_copy(
    original_path: &Path,
    edits: &[TextEdit],
    output_path: &Path,
) -> Result<String, String> {
    // 1. Chốt chặn an toàn Zero-Overwrite: Tuyệt đối không cho ghi đè file gốc
    if original_path == output_path {
        return Err(
            "Chốt chặn an toàn Zero-Overwrite: Tuyệt đối không ghi đè lên file DOCX gốc!"
                .to_string(),
        );
    }

    if !original_path.exists() {
        return Err("File DOCX gốc không tồn tại".to_string());
    }

    let orig_file =
        File::open(original_path).map_err(|e| format!("Không thể mở file gốc: {}", e))?;
    let mut orig_archive =
        zip::ZipArchive::new(orig_file).map_err(|e| format!("Lỗi đọc file ZIP: {}", e))?;

    let out_file =
        File::create(output_path).map_err(|e| format!("Không thể tạo file bản sao: {}", e))?;
    let mut zip_writer = zip::ZipWriter::new(out_file);

    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    // Duyệt qua tất cả các file trong archive gốc
    for i in 0..orig_archive.len() {
        let mut entry = orig_archive
            .by_index(i)
            .map_err(|e| format!("Lỗi entry ZIP: {}", e))?;
        let entry_name = entry.name().to_string();

        if entry_name == "word/document.xml" {
            // Đọc toàn bộ nội dung XML gốc
            let mut xml_content = String::new();
            entry
                .read_to_string(&mut xml_content)
                .map_err(|e| format!("Lỗi đọc XML: {}", e))?;

            // Áp dụng các thay đổi văn bản (Patching)
            for edit in edits {
                if !edit.original_text.is_empty() {
                    xml_content = xml_content.replace(&edit.original_text, &edit.replacement_text);
                }
            }

            // Ghi file XML đã vá vào archive mới
            zip_writer
                .start_file(&entry_name, options)
                .map_err(|e| format!("Lỗi tạo entry XML: {}", e))?;
            zip_writer
                .write_all(xml_content.as_bytes())
                .map_err(|e| format!("Lỗi ghi XML: {}", e))?;
        } else {
            // Sao chép nguyên vẹn tất cả các thành phần khác (Styles, Rels, Themes, Media, etc.)
            zip_writer
                .start_file(&entry_name, options)
                .map_err(|e| format!("Lỗi copy entry {}: {}", entry_name, e))?;
            let mut buffer = Vec::new();
            entry
                .read_to_end(&mut buffer)
                .map_err(|e| format!("Lỗi đọc entry: {}", e))?;
            zip_writer
                .write_all(&buffer)
                .map_err(|e| format!("Lỗi ghi entry: {}", e))?;
        }
    }

    zip_writer
        .finish()
        .map_err(|e| format!("Lỗi hoàn tất đóng gói DOCX: {}", e))?;

    Ok(format!(
        "Lưu bản sao thành công tại: {}",
        output_path.to_string_lossy()
    ))
}
