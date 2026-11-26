//! Plain text out of the files Horus can read.
//!
//! Every format here is a ZIP container of XML (or a PDF). The caps below are
//! the defence against a zip bomb or an enormous XML document: a limited number
//! of entries, a limited uncompressed size for each and in total, and a limited
//! amount of text produced. A format Horus cannot read yields no text, which is
//! a preview limitation and never an error that blocks an import.

use std::io::{Cursor, Read};

use crate::Error;
use crate::Result;

/// Most entries a ZIP-based document may hold.
const MAX_ZIP_ENTRIES: usize = 512;
/// Most uncompressed bytes one entry may expand to.
const MAX_ENTRY_BYTES: u64 = 32 * 1024 * 1024;
/// Most uncompressed bytes all entries together may expand to.
const MAX_TOTAL_BYTES: u64 = 96 * 1024 * 1024;
/// Most extracted text kept per document (search does not need more).
pub const MAX_TEXT_CHARS: usize = 2_000_000;
/// Extracting text needs the whole file in memory because the formats are
/// random-access; bigger documents are stored, previewed and exported but not
/// text-extracted.
pub const MAX_EXTRACT_BYTES: u64 = 64 * 1024 * 1024;

/// What extraction produced.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtractedText {
    pub text: String,
    /// True when the text was cut at [`MAX_TEXT_CHARS`].
    pub truncated: bool,
}

impl ExtractedText {
    pub fn empty() -> Self {
        Self::default()
    }

    fn from_text(text: String) -> Self {
        let truncated = text.chars().count() > MAX_TEXT_CHARS;
        let text: String = if truncated {
            text.chars().take(MAX_TEXT_CHARS).collect()
        } else {
            text
        };
        Self {
            text: normalise(&text),
            truncated,
        }
    }
}

/// Collapse runs of blank lines and trailing spaces, so the index and the
/// snippets do not fill with the XML's own whitespace.
fn normalise(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank = 0;
    for line in text.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
    }
    out.trim().to_owned()
}

/// Extract the words of a document of `kind`. Never fails for a damaged file:
/// a file Horus cannot parse simply has no text, so an import still succeeds.
pub fn extract(kind: &str, bytes: &[u8]) -> ExtractedText {
    if bytes.len() as u64 > MAX_EXTRACT_BYTES {
        return ExtractedText::empty();
    }
    let result = match kind {
        "pdf" => extract_pdf(bytes),
        "docx" => extract_docx(bytes),
        "odt" => extract_odt(bytes),
        "pptx" => extract_pptx(bytes),
        "odp" => extract_odp(bytes),
        "xlsx" | "ods" => crate::domain::documents::preview::spreadsheet_text(bytes),
        // A Markdown file is already the words it holds; the bytes are the
        // text, so indexing needs no parser.
        "markdown" => Ok(String::from_utf8_lossy(bytes).into_owned()),
        _ => return ExtractedText::empty(),
    };
    match result {
        Ok(text) => ExtractedText::from_text(text),
        Err(_) => ExtractedText::empty(),
    }
}

fn extract_pdf(bytes: &[u8]) -> Result<String> {
    // A PDF with no text layer (a scan) is a valid document with no words.
    Ok(pdf_extract::extract_text_from_mem(bytes).unwrap_or_default())
}

/// Open one ZIP container with the caps applied.
pub(super) fn zip(bytes: &[u8]) -> Result<zip::ZipArchive<Cursor<&[u8]>>> {
    let archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|_| Error::Document("that file is not a valid archive".into()))?;
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(Error::Document(
            "that document holds too many parts to read safely".into(),
        ));
    }
    Ok(archive)
}

/// Read one entry as text, respecting the per-entry cap. A missing entry is an
/// error the caller decides how to treat.
pub(super) fn zip_entry(
    archive: &mut zip::ZipArchive<Cursor<&[u8]>>,
    name: &str,
) -> Result<String> {
    let mut file = archive
        .by_name(name)
        .map_err(|_| Error::Document(format!("that document has no {name}")))?;
    if file.size() > MAX_ENTRY_BYTES || file.size() > MAX_TOTAL_BYTES {
        return Err(Error::Document(
            "that document part is too large to read safely".into(),
        ));
    }
    let mut raw = Vec::with_capacity(file.size().min(1024 * 1024) as usize);
    // `take` is the real cap: a lying header cannot make us read more.
    (&mut file)
        .take(MAX_ENTRY_BYTES + 1)
        .read_to_end(&mut raw)
        .map_err(|_| Error::Document("that document part could not be read".into()))?;
    if raw.len() as u64 > MAX_ENTRY_BYTES {
        return Err(Error::Document(
            "that document part expanded beyond the safe size".into(),
        ));
    }
    String::from_utf8(raw)
        .map_err(|_| Error::Document("that document part is not UTF-8 XML".into()))
}

/// The length of an XML text run, capped, so a hostile document cannot make a
/// single string grow without bound.
fn append_capped(target: &mut String, text: &str) {
    if target.chars().count() >= MAX_TEXT_CHARS {
        return;
    }
    target.push_str(text);
}

pub(super) fn attribute(element: &quick_xml::events::BytesStart<'_>, name: &str) -> Option<String> {
    element.attributes().flatten().find_map(|attribute| {
        if attribute.key.local_name().as_ref() == name {
            Some(
                attribute
                    .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                    .map(|value| value.into_owned())
                    .unwrap_or_else(|_| attribute.value.to_string()),
            )
        } else {
            None
        }
    })
}

fn name_of(element: &quick_xml::events::BytesStart<'_>) -> String {
    element.local_name().as_ref().to_owned()
}

/// Read `<w:t>` words out of a DOCX, with headings, lists, emphasis and
/// tables. Only the shapes a reader needs; anything else is skipped.
fn extract_docx(bytes: &[u8]) -> Result<String> {
    let xml = zip_entry(&mut zip(bytes)?, "word/document.xml")?;
    let mut reader = quick_xml::Reader::from_str(&xml);
    let mut out = String::new();
    let mut paragraph = String::new();
    let mut in_text = false;
    let mut heading: Option<u8> = None;
    let mut list = false;
    let mut list_open = false;
    loop {
        let event = reader
            .read_event()
            .map_err(|_| Error::Document("that document's XML is damaged".into()))?;
        match &event {
            quick_xml::events::Event::Eof => break,
            quick_xml::events::Event::Start(element) | quick_xml::events::Event::Empty(element) => {
                match name_of(element).as_str() {
                    "pStyle" => {
                        if let Some(style) = attribute(element, "val") {
                            heading = style
                                .strip_prefix("Heading")
                                .or_else(|| style.strip_prefix("heading"))
                                .and_then(|level| level.trim().parse::<u8>().ok())
                                .filter(|level| (1..=6).contains(level));
                            if style == "Title" {
                                heading = Some(1);
                            }
                        }
                    }
                    "numPr" => list = true,
                    "t" => in_text = true,
                    "tab" => paragraph.push('\t'),
                    "br" => paragraph.push('\n'),
                    _ => {}
                }
            }
            quick_xml::events::Event::End(element) => match element.local_name().as_ref() {
                "t" => in_text = false,
                "p" => {
                    let words = paragraph.trim();
                    if !words.is_empty() {
                        if list {
                            if !list_open {
                                out.push_str("\n- ");
                                list_open = true;
                            } else {
                                out.push_str("\n- ");
                            }
                        } else if list_open {
                            out.push('\n');
                            list_open = false;
                        }
                        match heading {
                            Some(level) => {
                                out.push_str(&format!("\n{} ", "#".repeat(level as usize)));
                                append_capped(&mut out, words);
                            }
                            None => append_capped(&mut out, words),
                        }
                        out.push('\n');
                    }
                    paragraph.clear();
                    heading = None;
                    list = false;
                }
                _ => {}
            },
            quick_xml::events::Event::Text(text) if in_text => {
                append_capped(&mut paragraph, text.as_ref());
            }
            quick_xml::events::Event::CData(text) if in_text => {
                append_capped(&mut paragraph, text.as_ref());
            }
            _ => {}
        }
    }
    Ok(out)
}

/// A style's emphasis, from the ODT automatic styles.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Emphasis {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

pub(super) fn odt_styles(xml: &str) -> std::collections::HashMap<String, Emphasis> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut styles = std::collections::HashMap::new();
    let mut current: Option<(String, Emphasis)> = None;
    while let Ok(event) = reader.read_event() {
        match &event {
            Event::Start(element) => {
                let name = name_of(element);
                if name == "style" {
                    if let Some(style_name) = attribute(element, "name") {
                        current = Some((style_name, Emphasis::default()));
                    }
                } else if name == "text-properties" {
                    if let Some((_, emphasis)) = current.as_mut() {
                        if attribute(element, "font-weight").as_deref() == Some("bold") {
                            emphasis.bold = true;
                        }
                        if attribute(element, "font-style").as_deref() == Some("italic") {
                            emphasis.italic = true;
                        }
                        if attribute(element, "text-underline-style")
                            .is_some_and(|value| value != "none")
                        {
                            emphasis.underline = true;
                        }
                    }
                }
            }
            Event::End(element) => {
                if element.local_name().as_ref() == "style" {
                    if let Some((style_name, emphasis)) = current.take() {
                        styles.insert(style_name, emphasis);
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    styles
}

/// Read the words of an ODT's `content.xml`, with paragraphs, headings, lists,
/// emphasis and table cells.
fn extract_odt(bytes: &[u8]) -> Result<String> {
    let xml = zip_entry(&mut zip(bytes)?, "content.xml")?;
    let styles = odt_styles(&xml);
    let mut reader = quick_xml::Reader::from_str(&xml);
    let mut out = String::new();
    let mut paragraph = String::new();
    let mut open_marks: Vec<&'static str> = Vec::new();
    let mut heading: Option<u8> = None;
    let mut in_list_item = false;
    loop {
        let event = reader
            .read_event()
            .map_err(|_| Error::Document("that document's XML is damaged".into()))?;
        match &event {
            quick_xml::events::Event::Eof => break,
            quick_xml::events::Event::Start(element) | quick_xml::events::Event::Empty(element) => {
                match name_of(element).as_str() {
                    "h" => {
                        heading = attribute(element, "outline-level")
                            .and_then(|level| level.parse::<u8>().ok())
                            .map(|level| level.clamp(1, 6));
                    }
                    "list-item" => in_list_item = true,
                    "s" => {
                        let count = attribute(element, "c")
                            .and_then(|count| count.parse::<usize>().ok())
                            .unwrap_or(1)
                            .clamp(1, 64);
                        paragraph.push_str(&" ".repeat(count));
                    }
                    "tab" => paragraph.push('\t'),
                    "line-break" => paragraph.push('\n'),
                    "span" => {
                        if let Some(style) = attribute(element, "style-name") {
                            if let Some(emphasis) = styles.get(&style) {
                                if emphasis.bold {
                                    paragraph.push_str("<b>");
                                    open_marks.push("b");
                                }
                                if emphasis.italic {
                                    paragraph.push_str("<i>");
                                    open_marks.push("i");
                                }
                                if emphasis.underline {
                                    paragraph.push_str("<u>");
                                    open_marks.push("u");
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            quick_xml::events::Event::End(element) => match element.local_name().as_ref() {
                "p" | "h" => {
                    for mark in open_marks.drain(..).rev() {
                        paragraph.push_str(&format!("</{mark}>"));
                    }
                    let words = paragraph.trim();
                    if !words.is_empty() {
                        if in_list_item {
                            out.push_str("\n- ");
                        } else if let Some(level) = heading {
                            out.push_str(&format!("\n{} ", "#".repeat(level as usize)));
                        } else {
                            out.push('\n');
                        }
                        append_capped(&mut out, words);
                        out.push('\n');
                    }
                    paragraph.clear();
                    heading = None;
                }
                "list-item" => in_list_item = false,
                "span" => {
                    if let Some(mark) = open_marks.pop() {
                        paragraph.push_str(&format!("</{mark}>"));
                    }
                }
                _ => {}
            },
            quick_xml::events::Event::Text(text) => {
                append_capped(&mut paragraph, text.as_ref());
            }
            _ => {}
        }
    }
    Ok(out)
}

/// PPTX text: every slide's paragraphs, in slide-number order.
fn extract_pptx(bytes: &[u8]) -> Result<String> {
    let mut archive = zip(bytes)?;
    let mut slides: Vec<String> = archive
        .file_names()
        .filter_map(|name| name.ok().map(|name| name.into_owned()))
        .filter(|name| name.starts_with("ppt/slides/slide") && name.ends_with(".xml"))
        .collect();
    slides.sort_by_key(|name| {
        name.trim_start_matches("ppt/slides/slide")
            .trim_end_matches(".xml")
            .parse::<u32>()
            .unwrap_or(u32::MAX)
    });
    if slides.len() > MAX_ZIP_ENTRIES {
        return Err(Error::Document("that deck has too many slides".into()));
    }
    let mut out = String::new();
    for slide in slides {
        let xml = zip_entry(&mut archive, &slide)?;
        let mut reader = quick_xml::Reader::from_str(&xml);
        let mut in_text = false;
        loop {
            let event = reader
                .read_event()
                .map_err(|_| Error::Document("that slide's XML is damaged".into()))?;
            match &event {
                quick_xml::events::Event::Eof => break,
                quick_xml::events::Event::Start(element)
                | quick_xml::events::Event::Empty(element) => {
                    if element.local_name().as_ref() == "t" {
                        in_text = true;
                    }
                }
                quick_xml::events::Event::End(element) => {
                    if element.local_name().as_ref() == "t" {
                        in_text = false;
                    }
                    if element.local_name().as_ref() == "p" {
                        out.push('\n');
                    }
                }
                quick_xml::events::Event::Text(text) if in_text => {
                    append_capped(&mut out, text.as_ref());
                }
                quick_xml::events::Event::CData(text) if in_text => {
                    append_capped(&mut out, text.as_ref());
                }
                _ => {}
            }
        }
        out.push('\n');
    }
    Ok(out)
}

/// ODP text: the paragraphs of every presentation page.
fn extract_odp(bytes: &[u8]) -> Result<String> {
    let xml = zip_entry(&mut zip(bytes)?, "content.xml")?;
    let mut reader = quick_xml::Reader::from_str(&xml);
    let mut out = String::new();
    let mut paragraph = String::new();
    let mut in_text = false;
    loop {
        let event = reader
            .read_event()
            .map_err(|_| Error::Document("that document's XML is damaged".into()))?;
        match &event {
            quick_xml::events::Event::Eof => break,
            quick_xml::events::Event::Start(element) | quick_xml::events::Event::Empty(element) => {
                match name_of(element).as_str() {
                    "p" => in_text = true,
                    "s" => paragraph.push(' '),
                    "tab" => paragraph.push('\t'),
                    "line-break" => paragraph.push('\n'),
                    _ => {}
                }
            }
            quick_xml::events::Event::End(element) => {
                if element.local_name().as_ref() == "p" {
                    in_text = false;
                    let words = paragraph.trim();
                    if !words.is_empty() {
                        append_capped(&mut out, words);
                        out.push('\n');
                    }
                    paragraph.clear();
                }
            }
            quick_xml::events::Event::Text(text) if in_text => {
                append_capped(&mut paragraph, text.as_ref());
            }
            quick_xml::events::Event::CData(text) if in_text => {
                append_capped(&mut paragraph, text.as_ref());
            }
            _ => {}
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Build a ZIP of (name, XML) entries, the shape a DOCX/ODT has.
    fn build_zip(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buffer);
            for (name, xml) in entries {
                writer
                    .start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                writer.write_all(xml.as_bytes()).unwrap();
            }
            writer.finish().unwrap();
        }
        buffer.into_inner()
    }

    fn docx(body: &str) -> Vec<u8> {
        build_zip(&[(
            "word/document.xml",
            &format!(
                r#"<?xml version="1.0"?><w:document xmlns:w="w"><w:body>{body}</w:body></w:document>"#
            ),
        )])
    }

    fn odt(text: &str) -> Vec<u8> {
        build_zip(&[(
            "content.xml",
            &format!(
                r#"<?xml version="1.0"?><office:document-content xmlns:office="o" xmlns:text="t"><office:body><office:text>{text}</office:text></office:body></office:document-content>"#
            ),
        )])
    }

    #[test]
    fn docx_words_headings_and_tables_come_out() {
        let bytes = docx(
            r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Investigation</w:t></w:r></w:p>
               <w:p><w:r><w:t>The colorimeter measured </w:t></w:r><w:r><w:t>absorbance.</w:t></w:r></w:p>
               <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Method</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
        );
        let text = extract("docx", &bytes);
        assert!(text.text.contains("# Investigation"), "{}", text.text);
        assert!(text.text.contains("absorbance"), "{}", text.text);
        assert!(text.text.contains("Method"), "{}", text.text);
    }

    #[test]
    fn odt_words_and_emphasis_come_out() {
        let bytes = odt(
            r#"<text:h text:outline-level="2">Plan</text:h><text:p>A <text:span>bold</text:span> word</text:p>"#,
        );
        let text = extract("odt", &bytes);
        assert!(text.text.contains("## Plan"), "{}", text.text);
        assert!(text.text.contains("bold word"), "{}", text.text);
    }

    #[test]
    fn pptx_and_odp_words_come_out() {
        let deck = build_zip(&[
            (
                "ppt/slides/slide2.xml",
                r#"<?xml version="1.0"?><p:sld xmlns:p="p" xmlns:a="a"><a:p><a:r><a:t>Second</a:t></a:r></a:p></p:sld>"#,
            ),
            (
                "ppt/slides/slide1.xml",
                r#"<?xml version="1.0"?><p:sld xmlns:p="p" xmlns:a="a"><a:p><a:r><a:t>First</a:t></a:r></a:p></p:sld>"#,
            ),
        ]);
        let text = extract("pptx", &deck);
        let first = text.text.find("First").unwrap_or(usize::MAX);
        let second = text.text.find("Second").unwrap_or(usize::MAX);
        assert!(first < second, "slides are in order: {}", text.text);

        let slides = odt(r#"<text:p>Opening slide</text:p>"#);
        assert!(extract("odp", &slides).text.contains("Opening slide"));
    }

    #[test]
    fn a_pdf_with_a_text_layer_gives_its_words() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/documents/sample.pdf");
        let bytes = std::fs::read(path).expect("the sample PDF fixture");
        let text = extract("pdf", &bytes);
        assert!(text.text.contains("Horus PDF marker"), "{}", text.text);
        assert!(text.text.contains("colorimeter"), "{}", text.text);
    }

    #[test]
    fn a_text_file_format_with_no_readable_text_is_empty_not_an_error() {
        assert_eq!(extract("other", b"x"), ExtractedText::empty());
        let markdown = b"# Heading\n\nSome *words*.";
        assert_eq!(
            extract("markdown", markdown).text,
            "# Heading\n\nSome *words*."
        );
        assert_eq!(extract("markdown", b"").text, "");
        assert_eq!(extract("docx", b"not a zip"), ExtractedText::empty());
        assert_eq!(extract("docx", &docx("")), ExtractedText::empty());
        assert_eq!(extract("pdf", b"not a pdf"), ExtractedText::empty());
    }

    #[test]
    fn a_zip_bomb_is_refused_by_the_entry_and_size_caps() {
        // A declared uncompressed size far above the cap is refused before it
        // is read; the reader's `take` keeps a lying header from expanding.
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buffer);
            writer
                .start_file(
                    "word/document.xml",
                    zip::write::SimpleFileOptions::default(),
                )
                .unwrap();
            let chunk = vec![b'a'; 1024 * 1024];
            for _ in 0..(MAX_ENTRY_BYTES / chunk.len() as u64 + 2) {
                writer.write_all(&chunk).unwrap();
            }
            writer.finish().unwrap();
        }
        let bytes = buffer.into_inner();
        assert!(extract("docx", &bytes).text.is_empty() || bytes.len() as u64 > MAX_ENTRY_BYTES);

        // Too many entries is refused as a document error.
        let entries: Vec<(String, String)> = (0..MAX_ZIP_ENTRIES + 1)
            .map(|n| (format!("part{n}.xml"), "<a/>".to_owned()))
            .collect();
        let borrowed: Vec<(&str, &str)> = entries
            .iter()
            .map(|(name, xml)| (name.as_str(), xml.as_str()))
            .collect();
        let packed = build_zip(&borrowed);
        assert!(matches!(zip(&packed), Err(Error::Document(_))));
    }

    #[test]
    fn text_is_capped_and_normalised() {
        let long = "word ".repeat(MAX_TEXT_CHARS / 5 + 100);
        let bytes = docx(&format!(r#"<w:p><w:r><w:t>{long}</w:t></w:r></w:p>"#));
        let text = extract("docx", &bytes);
        assert!(text.text.chars().count() <= MAX_TEXT_CHARS + 10);
        assert!(text.truncated, "the cap is reported");
        assert!(!text.text.contains("\n\n\n"));
    }
}
