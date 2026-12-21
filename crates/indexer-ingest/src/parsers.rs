//! Stage-1 Fast-Path Document Parsers (< 5 ms), OCR-Escalation Detector, and Split-Context Chunker.
//!
//! Supported without external processes or network calls:
//! - Plaintext, Markdown, Source Code, Configs (UTF-8 + Latin-1/CP1252 fallback, NUL-byte guard)
//! - HTML / XHTML (zero-DOM `<script>`/`<style>` removal + entity decoding)
//! - Office OpenXML `.docx`, `.pptx`, `.xlsx` (streaming `zip` + `quick-xml`)
//! - Digital PDFs via `lopdf` with per-page `< 50` char & garbled-encoding OCR-escalation check
//! - Deterministic multilingual (`de`/`en`/`es`/`pt`) language & Page-1 `event_date` extraction

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::sync::OnceLock;

use anyhow::{Context, Result};
use quick_xml::events::Event;
use quick_xml::Reader;
use regex::Regex;
use serde::{Deserialize, Serialize};
use zip::ZipArchive;

const MAX_TEXT_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// Notebooks embed base64 outputs, so they are larger than their source; parse up to 64 MiB.
const MAX_NOTEBOOK_BYTES: u64 = 64 * 1024 * 1024;
const OCR_MIN_ALPHANUM_CHARS_PER_PAGE: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileModality {
    FastPathDocument,
    PdfDocument,
    ImageOrPhoto,
    Unsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedPage {
    pub page_number: u32,
    pub text: String,
    pub alphanum_chars: usize,
    pub needs_ocr: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreparedChunk {
    pub chunk_index: u32,
    pub page_number: Option<u32>,
    pub token_count: u32,
    pub text_body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FastParseOutput {
    pub mime_type: &'static str,
    pub pages: Vec<ParsedPage>,
    pub full_text: String,
    pub language: String,
    pub event_date: Option<String>,
    pub identity_header: String,
    pub chunks: Vec<PreparedChunk>,
    pub needs_ocr_escalation: bool,
}

pub fn classify_modality(path: &Path) -> FileModality {
    let fname_low = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(fname_low.as_str(), "makefile" | "dockerfile" | "justfile") {
        return FileModality::FastPathDocument;
    }

    let Some(ext) = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
    else {
        return FileModality::Unsupported;
    };

    match ext.as_str() {
        "pdf" => FileModality::PdfDocument,
        "jpg" | "jpeg" | "png" | "heic" | "heif" | "webp" | "tif" | "tiff" | "bmp" => {
            FileModality::ImageOrPhoto
        }
        "txt" | "md" | "markdown" | "rst" | "org" | "tex" | "csv" | "tsv" | "json" | "jsonl"
        | "toml" | "yaml" | "yml" | "ini" | "cfg" | "conf" | "xml" | "html" | "htm" | "xhtml"
        | "docx" | "pptx" | "xlsx" | "ipynb" | "rs" | "py" | "ts" | "tsx" | "js" | "jsx" | "mjs"
        | "cjs" | "go" | "c" | "h" | "cpp" | "hpp" | "cc" | "java" | "kt" | "swift" | "cs"
        | "rb" | "php" | "sh" | "zsh" | "bash" | "sql" | "css" | "scss" | "vue" | "svelte" => {
            FileModality::FastPathDocument
        }
        _ => FileModality::Unsupported,
    }
}

/// Parses a local document on the Stage-1 Fast-Path (< 5 ms typical).
/// Caller MUST check cloud-stub & Layer-1 path secret rules before invoking!
pub fn parse_fast_path_document(path: &Path) -> Result<FastParseOutput> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    let (mime_type, pages, pdf_cdate) = match ext.as_str() {
        "pdf" => {
            let (p, cdate) = parse_pdf_pages(path)?;
            ("application/pdf", p, cdate)
        }
        "docx" => (
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            vec![single_text_page(parse_docx_xml(path)?)],
            None,
        ),
        "pptx" => (
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            parse_pptx_slides(path)?,
            None,
        ),
        "xlsx" => (
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            vec![single_text_page(parse_xlsx_sheets(path)?)],
            None,
        ),
        "ipynb" => ("application/x-ipynb+json", vec![single_text_page(parse_ipynb(path)?)], None),
        "html" | "htm" | "xhtml" => {
            let raw = read_bounded_text(path)?;
            ("text/html", vec![single_text_page(strip_html_fast(&raw))], None)
        }
        _ => {
            let raw = read_bounded_text(path)?;
            ("text/plain", vec![single_text_page(raw)], None)
        }
    };

    let needs_ocr_escalation = pages.iter().any(|p| p.needs_ocr);
    let mut full_text = String::new();
    for p in &pages {
        let trimmed = p.text.trim();
        if !trimmed.is_empty() {
            if !full_text.is_empty() {
                full_text.push_str("\n\n");
            }
            full_text.push_str(trimmed);
        }
    }

    let page1_text = pages.first().map(|p| p.text.as_str()).unwrap_or("");
    let language = detect_language_deterministic(&full_text).to_string();
    let event_date = extract_content_event_date(page1_text, pdf_cdate.as_deref());
    let (identity_header, chunks) =
        build_identity_header_and_chunks(&pages, &language, event_date.as_deref());

    Ok(FastParseOutput {
        mime_type,
        pages,
        full_text,
        language,
        event_date,
        identity_header,
        chunks,
        needs_ocr_escalation,
    })
}

/// Jupyter: markdown + code cell sources only; outputs (base64 plots, data dumps) are skipped.
fn parse_ipynb(path: &Path) -> Result<String> {
    let len = std::fs::metadata(path)?.len();
    anyhow::ensure!(len <= MAX_NOTEBOOK_BYTES, "notebook too large ({len} bytes)");
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)
        .with_context(|| format!("Invalid notebook JSON {}", path.display()))?;
    let mut out = String::new();
    for cell in v["cells"].as_array().into_iter().flatten() {
        match &cell["source"] {
            serde_json::Value::String(s) => out.push_str(s),
            serde_json::Value::Array(lines) => {
                lines.iter().filter_map(serde_json::Value::as_str).for_each(|l| out.push_str(l));
            }
            _ => {}
        }
        out.push_str("\n\n");
    }
    Ok(out)
}

fn single_text_page(text: String) -> ParsedPage {
    let alphanum_chars = text.chars().filter(|c| c.is_alphanumeric()).count();
    ParsedPage {
        page_number: 1,
        text,
        alphanum_chars,
        needs_ocr: false,
    }
}

fn read_bounded_text(path: &Path) -> Result<String> {
    let file = File::open(path)
        .with_context(|| format!("Failed to open text file {}", path.display()))?;
    let mut buf = Vec::new();
    file.take(MAX_TEXT_FILE_BYTES).read_to_end(&mut buf)?;

    // Reject misnamed binary files containing NUL bytes in the first 8 KiB.
    let probe_len = buf.len().min(8192);
    if buf[..probe_len].contains(&0) {
        anyhow::bail!("Binary NUL byte detected in text candidate {}", path.display());
    }

    match String::from_utf8(buf) {
        Ok(s) => Ok(s),
        Err(err) => {
            // Lossless ISO-8859-1 / Windows-1252 fallback for legacy Western European text files.
            let bytes = err.into_bytes();
            Ok(bytes.into_iter().map(char::from).collect())
        }
    }
}

fn parse_pdf_pages(path: &Path) -> Result<(Vec<ParsedPage>, Option<String>)> {
    let doc = lopdf::Document::load(path)
        .with_context(|| format!("Failed to load PDF {}", path.display()))?;

    let pdf_creation_date = extract_pdf_info_creation_date(&doc);
    let page_map = doc.get_pages();
    if page_map.is_empty() {
        return Ok((
            vec![ParsedPage {
                page_number: 1,
                text: String::new(),
                alphanum_chars: 0,
                needs_ocr: true,
            }],
            pdf_creation_date,
        ));
    }

    let mut pages = Vec::with_capacity(page_map.len());
    for (&page_num, _) in &page_map {
        let extracted = doc.extract_text(&[page_num]).unwrap_or_default();
        let cleaned = normalize_whitespace_lines(&extracted);

        let mut alphanum = 0usize;
        let mut non_ws = 0usize;
        let mut garbled = 0usize;
        for ch in cleaned.chars() {
            if !ch.is_whitespace() {
                non_ws += 1;
            }
            if ch.is_alphanumeric() {
                alphanum += 1;
            } else if ch == '\u{FFFD}' || (ch.is_control() && ch != '\n' && ch != '\t') {
                garbled += 1;
            }
        }

        let broken_encoding = non_ws >= 20 && (garbled * 100 / non_ws) > 18;
        let needs_ocr = alphanum < OCR_MIN_ALPHANUM_CHARS_PER_PAGE || broken_encoding;

        pages.push(ParsedPage {
            page_number: page_num,
            text: if broken_encoding { String::new() } else { cleaned },
            alphanum_chars: alphanum,
            needs_ocr,
        });
    }

    Ok((pages, pdf_creation_date))
}

fn extract_pdf_info_creation_date(doc: &lopdf::Document) -> Option<String> {
    let info_ref = doc.trailer.get(b"Info").ok()?.as_reference().ok()?;
    let info_dict = doc.get_object(info_ref).ok()?.as_dict().ok()?;
    let raw_bytes = info_dict.get(b"CreationDate").ok()?.as_str().ok()?;
    let s = String::from_utf8_lossy(raw_bytes);
    let digits: String = s
        .trim_start_matches("D:")
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.len() >= 8 {
        let y: i32 = digits[0..4].parse().ok()?;
        let m: u32 = digits[4..6].parse().ok()?;
        let d: u32 = digits[6..8].parse().ok()?;
        if (1990..=2035).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d) {
            return Some(format!("{y:04}-{m:02}-{d:02}"));
        }
    }
    None
}

fn parse_docx_xml(path: &Path) -> Result<String> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(BufReader::new(file))?;
    let Ok(xml_file) = archive.by_name("word/document.xml") else {
        return Ok(String::new());
    };
    extract_xml_text_streaming(BufReader::new(xml_file), &[b"t"], &[b"p", b"tr", b"br"])
}

fn parse_pptx_slides(path: &Path) -> Result<Vec<ParsedPage>> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(BufReader::new(file))?;

    let mut slide_names: Vec<(u32, String)> = Vec::new();
    for i in 0..archive.len() {
        if let Ok(f) = archive.by_index(i) {
            let name = f.name().to_string();
            if let Some(rest) = name.strip_prefix("ppt/slides/slide") {
                if let Some(num_str) = rest.strip_suffix(".xml") {
                    if let Ok(num) = num_str.parse::<u32>() {
                        slide_names.push((num, name));
                    }
                }
            }
        }
    }
    slide_names.sort_by_key(|(n, _)| *n);

    let mut pages = Vec::with_capacity(slide_names.len().max(1));
    for (num, entry_name) in slide_names {
        if let Ok(zf) = archive.by_name(&entry_name) {
            let txt = extract_xml_text_streaming(BufReader::new(zf), &[b"t"], &[b"p", b"br"])?;
            let alphanum_chars = txt.chars().filter(|c| c.is_alphanumeric()).count();
            pages.push(ParsedPage {
                page_number: num,
                text: txt,
                alphanum_chars,
                needs_ocr: false,
            });
        }
    }
    if pages.is_empty() {
        pages.push(single_text_page(String::new()));
    }
    Ok(pages)
}

fn parse_xlsx_sheets(path: &Path) -> Result<String> {
    let file = File::open(path)?;
    let mut archive = ZipArchive::new(BufReader::new(file))?;

    // 1. Load optional sharedStrings.xml table
    let mut shared_strings: Vec<String> = Vec::new();
    if let Ok(ss_file) = archive.by_name("xl/sharedStrings.xml") {
        let mut reader = Reader::from_reader(BufReader::new(ss_file));
        reader.config_mut().trim_text(false);
        let mut buf = Vec::with_capacity(1024);
        let mut in_si = false;
        let mut in_t = false;
        let mut current = String::new();
        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(e)) => match e.local_name().as_ref() {
                    b"si" => {
                        in_si = true;
                        current.clear();
                    }
                    b"t" if in_si => in_t = true,
                    _ => {}
                },
                Ok(Event::Text(t)) if in_t => {
                    if let Ok(s) = t.unescape() {
                        current.push_str(&s);
                    }
                }
                Ok(Event::End(e)) => match e.local_name().as_ref() {
                    b"t" => in_t = false,
                    b"si" => {
                        in_si = false;
                        shared_strings.push(std::mem::take(&mut current));
                    }
                    _ => {}
                },
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
            buf.clear();
        }
    }

    // 2. Stream worksheets in order
    let mut sheet_names: Vec<String> = (0..archive.len())
        .filter_map(|i| archive.by_index(i).ok().map(|f| f.name().to_string()))
        .filter(|n| n.starts_with("xl/worksheets/sheet") && n.ends_with(".xml"))
        .collect();
    sheet_names.sort();

    let mut out = String::new();
    let mut buf = Vec::with_capacity(1024);
    for sname in sheet_names {
        let Ok(zf) = archive.by_name(&sname) else {
            continue;
        };
        let mut reader = Reader::from_reader(BufReader::new(zf));
        let mut cell_is_shared = false;
        let mut in_val_or_t = false;
        let mut cell_text = String::new();
        let mut row_cells: Vec<String> = Vec::new();

        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(e)) => match e.local_name().as_ref() {
                    b"row" => row_cells.clear(),
                    b"c" => {
                        cell_is_shared = false;
                        cell_text.clear();
                        for attr in e.attributes().flatten() {
                            if attr.key.local_name().as_ref() == b"t" && attr.value.as_ref() == b"s"
                            {
                                cell_is_shared = true;
                            }
                        }
                    }
                    b"v" | b"t" => in_val_or_t = true,
                    _ => {}
                },
                Ok(Event::Text(t)) if in_val_or_t => {
                    if let Ok(s) = t.unescape() {
                        cell_text.push_str(&s);
                    }
                }
                Ok(Event::End(e)) => match e.local_name().as_ref() {
                    b"v" | b"t" => in_val_or_t = false,
                    b"c" => {
                        let resolved = if cell_is_shared {
                            cell_text
                                .trim()
                                .parse::<usize>()
                                .ok()
                                .and_then(|idx| shared_strings.get(idx).cloned())
                                .unwrap_or_default()
                        } else {
                            std::mem::take(&mut cell_text)
                        };
                        let trimmed = resolved.trim();
                        if !trimmed.is_empty() {
                            row_cells.push(trimmed.to_string());
                        }
                    }
                    b"row" => {
                        if !row_cells.is_empty() {
                            out.push_str(&row_cells.join(" | "));
                            out.push('\n');
                            row_cells.clear();
                        }
                    }
                    _ => {}
                },
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
            buf.clear();
        }
    }
    Ok(out)
}

fn extract_xml_text_streaming<R: std::io::BufRead>(
    reader_src: R,
    text_local_tags: &[&[u8]],
    newline_local_tags: &[&[u8]],
) -> Result<String> {
    let mut reader = Reader::from_reader(reader_src);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::with_capacity(1024);
    let mut out = String::new();
    let mut capture = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let ln = e.local_name();
                if text_local_tags.contains(&ln.as_ref()) {
                    capture = true;
                } else if ln.as_ref() == b"tab" {
                    out.push('\t');
                } else if ln.as_ref() == b"br" {
                    out.push('\n');
                }
            }
            Ok(Event::Empty(e)) => {
                let ln = e.local_name();
                if ln.as_ref() == b"tab" {
                    out.push('\t');
                } else if newline_local_tags.contains(&ln.as_ref()) {
                    out.push('\n');
                }
            }
            Ok(Event::Text(t)) if capture => {
                if let Ok(s) = t.unescape() {
                    out.push_str(&s);
                }
            }
            Ok(Event::End(e)) => {
                let ln = e.local_name();
                if text_local_tags.contains(&ln.as_ref()) {
                    capture = false;
                } else if newline_local_tags.contains(&ln.as_ref()) && !out.ends_with('\n') {
                    out.push('\n');
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    Ok(normalize_whitespace_lines(&out))
}

/// Fast single-pass HTML tag & `<script>`/`<style>` stripper with entity decoding.
pub fn strip_html_fast(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let bytes = html.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            let tag_start = i + 1;
            let Some(rel_end) = bytes[tag_start..].iter().position(|&b| b == b'>') else {
                break;
            };
            let tag_end = tag_start + rel_end;
            let tag_raw = &html[tag_start..tag_end];
            let tag_name = tag_raw
                .trim_start_matches('/')
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let is_closing = tag_raw.trim_start().starts_with('/');

            if !is_closing && matches!(tag_name.as_str(), "script" | "style" | "svg" | "noscript") {
                let close_needle = format!("</{tag_name}");
                let rest_lower = html[tag_end + 1..].to_ascii_lowercase();
                if let Some(close_pos) = rest_lower.find(&close_needle) {
                    let after_close = tag_end + 1 + close_pos;
                    if let Some(gt) = bytes[after_close..].iter().position(|&b| b == b'>') {
                        i = after_close + gt + 1;
                        continue;
                    }
                }
            }

            if matches!(
                tag_name.as_str(),
                "p" | "div" | "br" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                    | "title" | "section" | "article" | "header"
            ) {
                out.push('\n');
            } else {
                out.push(' ');
            }
            i = tag_end + 1;
        } else if bytes[i] == b'&' {
            if let Some(semi) = bytes[i + 1..bytes.len().min(i + 12)]
                .iter()
                .position(|&b| b == b';')
            {
                let entity = &html[i + 1..i + 1 + semi];
                if let Some(decoded) = decode_html_entity(entity) {
                    out.push(decoded);
                    i += semi + 2;
                    continue;
                }
            }
            out.push('&');
            i += 1;
        } else {
            let ch = html[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }

    normalize_whitespace_lines(&out)
}

fn decode_html_entity(ent: &str) -> Option<char> {
    if let Some(dec) = ent.strip_prefix('#') {
        let code = if let Some(hex_s) = dec.strip_prefix('x').or_else(|| dec.strip_prefix('X')) {
            u32::from_str_radix(hex_s, 16).ok()?
        } else {
            dec.parse::<u32>().ok()?
        };
        return char::from_u32(code);
    }
    match ent {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        "auml" => Some('ä'),
        "ouml" => Some('ö'),
        "uuml" => Some('ü'),
        "Auml" => Some('Ä'),
        "Ouml" => Some('Ö'),
        "Uuml" => Some('Ü'),
        "szlig" => Some('ß'),
        "eacute" => Some('é'),
        "ntilde" => Some('ñ'),
        "ccedil" => Some('ç'),
        _ => None,
    }
}

fn normalize_whitespace_lines(input: &str) -> String {
    let mut lines = Vec::new();
    let mut last_empty = true;
    for raw_line in input.lines() {
        let collapsed = raw_line.split_whitespace().collect::<Vec<_>>().join(" ");
        if collapsed.is_empty() {
            if !last_empty {
                lines.push(String::new());
                last_empty = true;
            }
        } else {
            lines.push(collapsed);
            last_empty = false;
        }
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

/// Deterministic stopword-profile language detector across `de`, `en`, `es`, `pt`.
pub fn detect_language_deterministic(text: &str) -> &'static str {
    const DE_MARKERS: &[&str] = &[
        "der", "die", "das", "und", "für", "fuer", "mit", "von", "auf", "ist", "nicht", "wird",
        "dem", "den", "im", "aus", "über", "ueber", "oder", "nach", "bei", "einer", "einem",
    ];
    const EN_MARKERS: &[&str] = &[
        "the", "and", "for", "with", "from", "that", "this", "are", "was", "have", "will",
        "your", "which", "into", "while", "without", "between", "during",
    ];
    const ES_MARKERS: &[&str] = &[
        "del", "los", "las", "para", "con", "por", "una", "este", "esta", "como", "más", "mas",
        "pero", "sobre", "durante", "mediante", "fecha", "certificado", "universidad",
    ];
    const PT_MARKERS: &[&str] = &[
        "dos", "das", "uma", "com", "para", "pelo", "pela", "não", "nao", "são", "sao", "aos",
        "freguesia", "imovel", "arrendamento", "data", "através", "atraves",
    ];

    let mut scores = [0usize; 4]; // de, en, es, pt
    for word in text
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| w.len() >= 2)
        .take(350)
    {
        let low = word.to_lowercase();
        if DE_MARKERS.contains(&low.as_str()) {
            scores[0] += 1;
        }
        if EN_MARKERS.contains(&low.as_str()) {
            scores[1] += 1;
        }
        if ES_MARKERS.contains(&low.as_str()) {
            scores[2] += 1;
        }
        if PT_MARKERS.contains(&low.as_str()) {
            scores[3] += 1;
        }
    }

    let (best_idx, &best_val) = scores
        .iter()
        .enumerate()
        .max_by_key(|(_, &v)| v)
        .unwrap_or((0, &0));
    if best_val == 0 {
        return "unknown";
    }
    ["de", "en", "es", "pt"][best_idx]
}

/// Deterministically extracts true document content date (`event_date`, PLAN.md §7.1)
/// from Page-1 header lines in DE/EN/ES/PT, falling back to PDF `/CreationDate`.
pub fn extract_content_event_date(
    page1_text: &str,
    pdf_creation_fallback: Option<&str>,
) -> Option<String> {
    static ISO_RE: OnceLock<Regex> = OnceLock::new();
    static DMY_NUM_RE: OnceLock<Regex> = OnceLock::new();
    static WRITTEN_RE: OnceLock<Regex> = OnceLock::new();
    static EN_MDY_RE: OnceLock<Regex> = OnceLock::new();

    let probe: String = page1_text.lines().take(16).collect::<Vec<_>>().join("\n");

    let iso = ISO_RE.get_or_init(|| {
        Regex::new(r"\b(199\d|20[0-3]\d)-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])\b").unwrap()
    });
    if let Some(c) = iso.captures(&probe) {
        return Some(format!("{}-{}-{}", &c[1], &c[2], &c[3]));
    }

    let dmy = DMY_NUM_RE.get_or_init(|| {
        Regex::new(r"\b(0?[1-9]|[12]\d|3[01])[./](0?[1-9]|1[0-2])[./](199\d|20[0-3]\d)\b").unwrap()
    });
    if let Some(c) = dmy.captures(&probe) {
        let d: u32 = c[1].parse().ok()?;
        let m: u32 = c[2].parse().ok()?;
        return Some(format!("{}-{m:02}-{d:02}", &c[3]));
    }

    // Written dates in DE ("15. März 2024"), ES ("19 de agosto de 2024"), PT ("01 de setembro de 2023"), EN ("12 April 2024")
    let written = WRITTEN_RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(0?[1-9]|[12]\d|3[01])\.?\s+(?:de\s+)?([a-zäöüßç]+)\s+(?:de\s+)?(199\d|20[0-3]\d)\b",
        )
        .unwrap()
    });
    for c in written.captures_iter(&probe) {
        if let Some(month_num) = parse_multilingual_month(&c[2]) {
            let d: u32 = c[1].parse().unwrap_or(1);
            return Some(format!("{}-{month_num:02}-{d:02}", &c[3]));
        }
    }

    // English Month-Day-Year ("July 20, 2020")
    let mdy = EN_MDY_RE.get_or_init(|| {
        Regex::new(r"(?i)\b([a-z]+)\s+(0?[1-9]|[12]\d|3[01]),?\s+(199\d|20[0-3]\d)\b").unwrap()
    });
    for c in mdy.captures_iter(&probe) {
        if let Some(month_num) = parse_multilingual_month(&c[1]) {
            let d: u32 = c[2].parse().unwrap_or(1);
            return Some(format!("{}-{month_num:02}-{d:02}", &c[3]));
        }
    }

    pdf_creation_fallback.map(ToString::to_string)
}

fn parse_multilingual_month(word: &str) -> Option<u32> {
    match word.to_lowercase().as_str() {
        "januar" | "january" | "enero" | "janeiro" | "jan" => Some(1),
        "februar" | "february" | "febrero" | "fevereiro" | "feb" => Some(2),
        "märz" | "maerz" | "march" | "marzo" | "março" | "marco" | "mar" => Some(3),
        "april" | "abril" | "apr" => Some(4),
        "mai" | "may" | "mayo" | "maio" => Some(5),
        "juni" | "june" | "junio" | "junho" | "jun" => Some(6),
        "juli" | "july" | "julio" | "julho" | "jul" => Some(7),
        "august" | "agosto" | "aug" => Some(8),
        "september" | "septiembre" | "setembro" | "sep" | "sept" => Some(9),
        "oktober" | "october" | "octubre" | "outubro" | "oct" | "okt" => Some(10),
        "november" | "noviembre" | "novembro" | "nov" => Some(11),
        "dezember" | "december" | "diciembre" | "dezembro" | "dec" | "dez" => Some(12),
        _ => None,
    }
}

/// Builds the content-invariant Document Identity Header and Split-Context chunks (PLAN.md §3.3).
///
/// - Short docs (`<= 800` estimated tokens) stay 1 single chunk.
/// - Long docs split into `~500`-token chunks with `~50`-token overlap, each prefixed by the header.
pub fn build_identity_header_and_chunks(
    pages: &[ParsedPage],
    language: &str,
    event_date: Option<&str>,
) -> (String, Vec<PreparedChunk>) {
    let title_preview = pages
        .first()
        .map(|p| {
            p.text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .take(2)
                .collect::<Vec<_>>()
                .join(" · ")
        })
        .unwrap_or_default();
    let capped_title: String = title_preview.chars().take(140).collect();
    let date_label = event_date.unwrap_or("undated");
    let header = format!("[{language} | {date_label} | {capped_title}]");

    let mut page_words: Vec<(u32, &str)> = Vec::new();
    for p in pages {
        for w in p.text.split_whitespace() {
            page_words.push((p.page_number, w));
        }
    }

    if page_words.is_empty() {
        return (header, Vec::new());
    }

    let est_total_tokens = ((page_words.len() * 13) / 10).max(1);
    // Short document rule (PLAN.md §3.3): <= 800 tokens remains 1 chunk!
    if est_total_tokens <= 800 {
        let body_text = pages
            .iter()
            .map(|p| p.text.trim())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        let chunk = PreparedChunk {
            chunk_index: 0,
            page_number: pages.first().map(|p| p.page_number),
            token_count: est_total_tokens as u32,
            text_body: format!("{header}\n{body_text}"),
        };
        return (header, vec![chunk]);
    }

    // ~500 tokens ≈ 385 words, overlap ≈ 40 words
    let window_words = 385usize;
    let step_words = 345usize;
    let mut chunks = Vec::new();
    let mut start = 0usize;
    let mut idx = 0u32;

    while start < page_words.len() {
        let end = (start + window_words).min(page_words.len());
        let slice = &page_words[start..end];
        let first_page = slice.first().map(|(p, _)| *p);
        let joined = slice.iter().map(|(_, w)| *w).collect::<Vec<_>>().join(" ");
        let est_tokens = (((slice.len() * 13) / 10) + 12) as u32;
        chunks.push(PreparedChunk {
            chunk_index: idx,
            page_number: first_page,
            token_count: est_tokens,
            text_body: format!("{header}\n{joined}"),
        });
        idx += 1;
        if end == page_words.len() {
            break;
        }
        start += step_words;
    }

    (header, chunks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_html_scripts_and_decodes_entities() {
        let html = "<html><head><title>WireGuard &amp; NAT</title><style>body{color:red}</style></head>\
                    <body><h1>Übersicht</h1><script>alert('secret')</script><p>Port 51820 &uuml;ber UDP.</p></body></html>";
        let plain = strip_html_fast(html);
        assert!(plain.contains("WireGuard & NAT"));
        assert!(plain.contains("Übersicht"));
        assert!(plain.contains("Port 51820 über UDP."));
        assert!(!plain.contains("alert"));
        assert!(!plain.contains("color:red"));
    }

    #[test]
    fn extracts_multilingual_event_dates_and_languages() {
        let es = "UNIVERSIDAD DE GUADALAJARA\nFecha de emision: 19 de agosto de 2024\nEl estudiante para con los creditos del certificado.";
        assert_eq!(detect_language_deterministic(es), "es");
        assert_eq!(
            extract_content_event_date(es, None).as_deref(),
            Some("2024-08-19")
        );

        let pt = "CONTRATO DE ARRENDAMENTO HABITACIONAL\nCelebrado em Lisboa, aos 01 de setembro de 2023\nImovel sito na freguesia com renda mensal para o inquilino.";
        assert_eq!(detect_language_deterministic(pt), "pt");
        assert_eq!(
            extract_content_event_date(pt, None).as_deref(),
            Some("2023-09-01")
        );

        let de = "AUFHEBUNGSVERTRAG\nMünchen, den 15. März 2024\nDas Arbeitsverhältnis wird mit Wirkung zum Monatsende für den Mitarbeiter beendet.";
        assert_eq!(detect_language_deterministic(de), "de");
        assert_eq!(
            extract_content_event_date(de, None).as_deref(),
            Some("2024-03-15")
        );
    }
}
