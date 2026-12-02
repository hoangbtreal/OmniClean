use crate::core::doc::models::{DocxDocument, DocxParagraph};
use quick_xml::events::Event;
use quick_xml::reader::Reader;
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub fn read_docx_file(path: &Path) -> Result<DocxDocument, String> {
    if !path.exists() {
        return Err("Tệp tài liệu không tồn tại".to_string());
    }

    let file = File::open(path).map_err(|e| format!("Không thể mở file DOCX: {}", e))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Lỗi định dạng ZIP/DOCX: {}", e))?;

    // Đọc word/document.xml vào bộ nhớ
    let mut doc_xml_file = archive
        .by_name("word/document.xml")
        .map_err(|_| "Tài liệu DOCX không chứa word/document.xml hợp lệ".to_string())?;

    let mut xml_content = String::new();
    doc_xml_file
        .read_to_string(&mut xml_content)
        .map_err(|e| format!("Lỗi đọc nội dung XML: {}", e))?;

    // Phân tích XML bóc tách các đoạn văn (Paragraphs)
    let mut reader = Reader::from_str(&xml_content);
    reader.config_mut().trim_text(false);

    let mut paragraphs = Vec::new();
    let mut current_p_text = String::new();
    let mut in_text_node = false;
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let name = e.name();
                if name.as_ref() == b"w:p" {
                    current_p_text.clear();
                } else if name.as_ref() == b"w:t" {
                    in_text_node = true;
                }
            }
            Ok(Event::Text(ref e)) => {
                if in_text_node {
                    if let Ok(text) = e.unescape() {
                        current_p_text.push_str(&text);
                    }
                }
            }
            Ok(Event::End(ref e)) => {
                let name = e.name();
                if name.as_ref() == b"w:t" {
                    in_text_node = false;
                } else if name.as_ref() == b"w:p" {
                    let trimmed = current_p_text.trim();
                    if !trimmed.is_empty() {
                        paragraphs.push(DocxParagraph {
                            id: paragraphs.len(),
                            text: trimmed.to_string(),
                        });
                    }
                    current_p_text.clear();
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("Lỗi khi phân tích cú pháp XML: {}", e)),
            _ => (),
        }
        buf.clear();
    }

    let word_count = paragraphs
        .iter()
        .map(|p| p.text.split_whitespace().count())
        .sum();
    let char_count = paragraphs.iter().map(|p| p.text.chars().count()).sum();
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document.docx".to_string());

    Ok(DocxDocument {
        path: path.to_string_lossy().into_owned(),
        file_name,
        paragraphs,
        word_count,
        char_count,
    })
}
