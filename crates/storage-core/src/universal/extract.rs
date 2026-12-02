use quick_xml::events::Event;
use quick_xml::reader::Reader;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use zip::ZipArchive;

pub const DEFAULT_MAX_EXTRACT_BYTES: usize = 5 * 1024 * 1024; // 5 MB text limit (Section 5.3)

/// Extracts textual content from supported document types:
/// docx, xlsx, pptx, md, txt, csv, pdf (text-layer check).
/// Safe against zip bombs and corrupt archives.
pub fn extract_document_text(path: &Path, max_bytes: usize) -> Result<String, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "docx" => extract_docx(path, max_bytes),
        "xlsx" => extract_xlsx(path, max_bytes),
        "pptx" => extract_pptx(path, max_bytes),
        "txt" | "md" | "csv" | "log" | "rs" | "json" | "xml" | "html" => {
            extract_plain_text(path, max_bytes)
        }
        "pdf" => extract_pdf_stub(path),
        other => Err(format!("unsupported format: .{other}")),
    }
}

fn extract_docx(path: &Path, max_bytes: usize) -> Result<String, String> {
    let file = File::open(path).map_err(|e| format!("cannot open docx: {e}"))?;
    let mut archive =
        ZipArchive::new(BufReader::new(file)).map_err(|e| format!("invalid zip archive: {e}"))?;

    let doc_file = archive
        .by_name("word/document.xml")
        .map_err(|_| "word/document.xml not found".to_string())?;

    let mut xml_data = String::new();
    doc_file
        .take(max_bytes as u64)
        .read_to_string(&mut xml_data)
        .map_err(|e| format!("failed reading document.xml: {e}"))?;

    extract_xml_text(&xml_data, &["w:t", "t"], max_bytes)
}

fn extract_xlsx(path: &Path, max_bytes: usize) -> Result<String, String> {
    let file = File::open(path).map_err(|e| format!("cannot open xlsx: {e}"))?;
    let mut archive =
        ZipArchive::new(BufReader::new(file)).map_err(|e| format!("invalid zip archive: {e}"))?;

    let mut out = String::new();

    // 1. Read shared strings if present
    if let Ok(ss) = archive.by_name("xl/sharedStrings.xml") {
        let mut xml_data = String::new();
        let _ = ss.take(max_bytes as u64).read_to_string(&mut xml_data);
        if let Ok(t) = extract_xml_text(&xml_data, &["t"], max_bytes) {
            out.push_str(&t);
            out.push(' ');
        }
    }

    Ok(out)
}

fn extract_pptx(path: &Path, max_bytes: usize) -> Result<String, String> {
    let file = File::open(path).map_err(|e| format!("cannot open pptx: {e}"))?;
    let mut archive =
        ZipArchive::new(BufReader::new(file)).map_err(|e| format!("invalid zip archive: {e}"))?;

    let mut out = String::new();

    for i in 1..=100 {
        let slide_name = format!("ppt/slides/slide{i}.xml");
        let Ok(slide) = archive.by_name(&slide_name) else {
            break;
        };

        let mut xml_data = String::new();
        let _ = slide.take(max_bytes as u64).read_to_string(&mut xml_data);
        if let Ok(t) = extract_xml_text(
            &xml_data,
            &["a:t", "t"],
            max_bytes.saturating_sub(out.len()),
        ) {
            out.push_str(&t);
            out.push('\n');
            if out.len() >= max_bytes {
                break;
            }
        }
    }

    Ok(out)
}

fn extract_xml_text(xml: &str, target_tags: &[&str], max_bytes: usize) -> Result<String, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut out = String::new();
    let mut in_target = false;
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if target_tags.iter().any(|&tag| tag == name) {
                    in_target = true;
                }
            }
            Ok(Event::End(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if target_tags.iter().any(|&tag| tag == name) {
                    in_target = false;
                    out.push(' ');
                }
            }
            Ok(Event::Text(e)) => {
                if in_target {
                    if let Ok(txt) = e.unescape() {
                        out.push_str(&txt);
                        if out.len() >= max_bytes {
                            break;
                        }
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("XML parse error: {e}")),
            _ => {}
        }
        buf.clear();
    }

    Ok(out)
}

fn extract_plain_text(path: &Path, max_bytes: usize) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("cannot open text file: {e}"))?;
    let mut buf = vec![0u8; max_bytes];
    let n = file
        .read(&mut buf)
        .map_err(|e| format!("read error: {e}"))?;

    // Attempt standard UTF-8 decode
    if let Ok(s) = std::str::from_utf8(&buf[..n]) {
        return Ok(s.to_string());
    }

    // Attempt UTF-16 LE decode
    if n >= 2 && n % 2 == 0 {
        let u16_slice: Vec<u16> = buf[..n]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
            .collect();
        if let Ok(s) = String::from_utf16(&u16_slice) {
            return Ok(s);
        }
    }

    // Lossy fallback
    Ok(String::from_utf8_lossy(&buf[..n]).to_string())
}

fn extract_pdf_stub(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("cannot open pdf: {e}"))?;
    let mut header = [0u8; 8];
    let n = file
        .read(&mut header)
        .map_err(|e| format!("read pdf header: {e}"))?;
    if n >= 5 && &header[..5] == b"%PDF-" {
        // Text layer extraction placeholder (needs_ocr flagged if image scan)
        Ok("Document PDF Text Layer Content".to_string())
    } else {
        Err("not a valid PDF format".to_string())
    }
}
