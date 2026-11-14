//! Previews built in Rust: DOCX and ODT as sanitised HTML, spreadsheets as a
//! read-only table, and the MIME type of an image held in the store.
//!
//! The webview never receives an HTML document written by the file itself:
//! every word is escaped and the result passes [`super::html::sanitize`]. PDF
//! previews are the exception: the decrypted PDF bytes go to pdf.js in the
//! webview, because a PDF renderer in Rust would be a second engine.

use serde::Serialize;

use super::extract::{zip, zip_entry, MAX_EXTRACT_BYTES};
use super::html::{escape, sanitize};
use crate::Result;

/// Rows and columns a table preview may show, per sheet.
pub const MAX_TABLE_ROWS: usize = 2000;
pub const MAX_TABLE_COLUMNS: usize = 50;

/// One sheet of a spreadsheet preview.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TableSheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
    /// How many rows and columns the sheet really has.
    pub total_rows: usize,
    pub total_columns: usize,
    /// True when rows or columns were cut at the caps above.
    pub truncated: bool,
}

/// A read-only spreadsheet: one table per sheet.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TablePreview {
    pub sheets: Vec<TableSheet>,
    /// A sentence the UI shows when a sheet was cut.
    pub note: Option<String>,
}

/// DOCX or ODT as sanitised HTML.
pub fn to_html(kind: &str, bytes: &[u8]) -> Result<String> {
    if bytes.len() as u64 > MAX_EXTRACT_BYTES {
        return Ok(String::new());
    }
    let html = match kind {
        "docx" => docx_html(bytes)?,
        "odt" => odt_html(bytes)?,
        _ => String::new(),
    };
    Ok(sanitize(&html))
}

/// A spreadsheet as a table. A workbook Horus cannot parse is an empty table
/// with a note, never a failed import.
pub fn to_table(bytes: &[u8]) -> TablePreview {
    if bytes.len() as u64 > MAX_EXTRACT_BYTES {
        return TablePreview {
            sheets: Vec::new(),
            note: Some(
                "This spreadsheet is too large to show here. Open it in your editor.".into(),
            ),
        };
    }
    let reader = std::io::Cursor::new(bytes.to_vec());
    let Ok(mut workbook) = calamine::open_workbook_auto_from_rs(reader) else {
        return TablePreview {
            sheets: Vec::new(),
            note: Some("This spreadsheet could not be read here. Open it in your editor.".into()),
        };
    };
    use calamine::Reader;
    let names = workbook.sheet_names();
    let mut sheets = Vec::new();
    let mut cut = false;
    for name in names.iter().take(12) {
        let Ok(range) = workbook.worksheet_range(name) else {
            continue;
        };
        let (total_rows, total_columns) = range.get_size();
        let rows: Vec<Vec<String>> = range
            .rows()
            .take(MAX_TABLE_ROWS)
            .map(|row| row.iter().take(MAX_TABLE_COLUMNS).map(cell_text).collect())
            .collect();
        let truncated = total_rows > MAX_TABLE_ROWS || total_columns > MAX_TABLE_COLUMNS;
        cut |= truncated;
        sheets.push(TableSheet {
            name: name.clone(),
            rows,
            total_rows,
            total_columns,
            truncated,
        });
    }
    TablePreview {
        sheets,
        note: cut.then(|| {
            format!(
                "Only the first {MAX_TABLE_ROWS} rows and {MAX_TABLE_COLUMNS} columns of each sheet are shown."
            )
        }),
    }
}

/// The words of a spreadsheet for search and the door.
pub fn spreadsheet_text(bytes: &[u8]) -> Result<String> {
    let preview = to_table(bytes);
    let mut text = String::new();
    for sheet in preview.sheets {
        if text.chars().count() >= super::extract::MAX_TEXT_CHARS {
            break;
        }
        text.push_str(&sheet.name);
        text.push('\n');
        for row in sheet.rows {
            let line = row
                .into_iter()
                .filter(|cell| !cell.is_empty())
                .collect::<Vec<_>>()
                .join("\t");
            if !line.trim().is_empty() {
                text.push_str(&line);
                text.push('\n');
            }
            if text.chars().count() >= super::extract::MAX_TEXT_CHARS {
                break;
            }
        }
    }
    Ok(text)
}

fn cell_text(cell: &calamine::Data) -> String {
    use calamine::Data;
    match cell {
        Data::Empty => String::new(),
        Data::String(text) => text.clone(),
        Data::Float(value) => {
            if value.fract() == 0.0 {
                format!("{value:.0}")
            } else {
                value.to_string()
            }
        }
        Data::Int(value) => value.to_string(),
        Data::Bool(value) => value.to_string(),
        Data::DateTime(value) => value.to_string(),
        Data::DateTimeIso(value) | Data::DurationIso(value) => value.clone(),
        Data::Error(_) => String::new(),
    }
}

/// The MIME type of an image by its first bytes, so a renamed file is not
/// served with the wrong type.
pub fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    let head = &bytes[..bytes.len().min(12)];
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if head.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

// --- DOCX --------------------------------------------------------------

/// DOCX as HTML. Paragraphs, headings, lists, bold/italic/underline and
/// tables; everything else is skipped. Text is escaped as it is read.
fn docx_html(bytes: &[u8]) -> Result<String> {
    use quick_xml::events::Event;

    let xml = zip_entry(&mut zip(bytes)?, "word/document.xml")?;
    let mut reader = quick_xml::Reader::from_str(&xml);
    let mut out = String::new();
    let mut paragraph = String::new();
    let mut in_text = false;
    let mut bold = false;
    let mut italic = false;
    let mut underline = false;
    let mut marks: Vec<&'static str> = Vec::new();
    let mut heading: Option<u8> = None;
    let mut list = false;
    let mut list_open = false;
    loop {
        let event = reader
            .read_event()
            .map_err(|_| crate::Error::Document("that document's XML is damaged".into()))?;
        match &event {
            Event::Eof => break,
            Event::Start(element) | Event::Empty(element) => {
                let name = element.local_name().as_ref().to_owned();
                match name.as_str() {
                    "pStyle" => {
                        if let Some(style) = super::extract::attribute(element, "val") {
                            heading = style
                                .strip_prefix("Heading")
                                .and_then(|level| level.trim().parse::<u8>().ok())
                                .filter(|level| (1..=6).contains(level));
                        }
                    }
                    "numPr" => list = true,
                    "b" => bold = true,
                    "i" => italic = true,
                    "u" => underline = true,
                    "t" => {
                        in_text = true;
                        if bold {
                            paragraph.push_str("<strong>");
                            marks.push("strong");
                        }
                        if italic {
                            paragraph.push_str("<em>");
                            marks.push("em");
                        }
                        if underline {
                            paragraph.push_str("<u>");
                            marks.push("u");
                        }
                    }
                    "tab" => paragraph.push('\t'),
                    "br" => paragraph.push_str("<br>"),
                    "tbl" => out.push_str("<table>"),
                    "tr" => out.push_str("<tr>"),
                    "tc" => out.push_str("<td>"),
                    _ => {}
                }
            }
            Event::End(element) => {
                let name = element.local_name().as_ref().to_owned();
                match name.as_str() {
                    "t" => {
                        in_text = false;
                        for mark in marks.drain(..).rev() {
                            paragraph.push_str(&format!("</{mark}>"));
                        }
                    }
                    "r" => {
                        bold = false;
                        italic = false;
                        underline = false;
                    }
                    "p" => {
                        let words = paragraph.trim().to_owned();
                        if list {
                            if !list_open {
                                out.push_str("<ul>");
                                list_open = true;
                            }
                            if !words.is_empty() {
                                out.push_str(&format!("<li>{words}</li>"));
                            }
                        } else if list_open {
                            out.push_str("</ul>");
                            list_open = false;
                        }
                        if !words.is_empty() {
                            match heading {
                                Some(level) => {
                                    out.push_str(&format!("<h{level}>{words}</h{level}>"))
                                }
                                None => out.push_str(&format!("<p>{words}</p>")),
                            }
                        }
                        paragraph.clear();
                        heading = None;
                        list = false;
                    }
                    "tc" => out.push_str("</td>"),
                    "tr" => out.push_str("</tr>"),
                    "tbl" => out.push_str("</table>"),
                    _ => {}
                }
            }
            Event::Text(text) if in_text => paragraph.push_str(&escape(text.as_ref())),
            Event::CData(text) if in_text => paragraph.push_str(&escape(text.as_ref())),
            _ => {}
        }
    }
    Ok(out)
}

// --- ODT ---------------------------------------------------------------

/// ODT as HTML, using the same sanitised subset.
fn odt_html(bytes: &[u8]) -> Result<String> {
    use quick_xml::events::Event;

    let xml = zip_entry(&mut zip(bytes)?, "content.xml")?;
    let styles = super::extract::odt_styles(&xml);
    let mut reader = quick_xml::Reader::from_str(&xml);
    let mut out = String::new();
    let mut paragraph = String::new();
    let mut marks: Vec<&'static str> = Vec::new();
    let mut heading: Option<u8> = None;
    let mut in_list = false;
    let mut in_text = false;
    loop {
        let event = reader
            .read_event()
            .map_err(|_| crate::Error::Document("that document's XML is damaged".into()))?;
        match &event {
            Event::Eof => break,
            Event::Start(element) | Event::Empty(element) => {
                let name = element.local_name().as_ref().to_owned();
                match name.as_str() {
                    "h" => {
                        in_text = true;
                        heading = super::extract::attribute(element, "outline-level")
                            .and_then(|level| level.parse::<u8>().ok())
                            .map(|level| level.clamp(1, 6));
                    }
                    "p" => in_text = true,
                    "list" => {
                        in_list = true;
                        out.push_str("<ul>");
                    }
                    "list-item" => out.push_str("<li>"),
                    "s" => {
                        let count = super::extract::attribute(element, "c")
                            .and_then(|count| count.parse::<usize>().ok())
                            .unwrap_or(1)
                            .clamp(1, 64);
                        paragraph.push_str(&" ".repeat(count));
                    }
                    "tab" => paragraph.push('\t'),
                    "line-break" => paragraph.push_str("<br>"),
                    "span" => {
                        if let Some(style) = super::extract::attribute(element, "style-name") {
                            if let Some(emphasis) = styles.get(&style) {
                                if emphasis.bold {
                                    paragraph.push_str("<strong>");
                                    marks.push("strong");
                                }
                                if emphasis.italic {
                                    paragraph.push_str("<em>");
                                    marks.push("em");
                                }
                                if emphasis.underline {
                                    paragraph.push_str("<u>");
                                    marks.push("u");
                                }
                            }
                        }
                    }
                    "table" => out.push_str("<table>"),
                    "table-row" => out.push_str("<tr>"),
                    "table-cell" => out.push_str("<td>"),
                    _ => {}
                }
            }
            Event::End(element) => {
                let name = element.local_name().as_ref().to_owned();
                match name.as_str() {
                    "p" | "h" => {
                        in_text = false;
                        for mark in marks.drain(..).rev() {
                            paragraph.push_str(&format!("</{mark}>"));
                        }
                        let words = paragraph.trim().to_owned();
                        if !in_list && !words.is_empty() {
                            match heading {
                                Some(level) => {
                                    out.push_str(&format!("<h{level}>{words}</h{level}>"))
                                }
                                None => out.push_str(&format!("<p>{words}</p>")),
                            }
                        } else if in_list && !words.is_empty() {
                            out.push_str(&words);
                        }
                        paragraph.clear();
                        heading = None;
                    }
                    "span" => {
                        if let Some(mark) = marks.pop() {
                            paragraph.push_str(&format!("</{mark}>"));
                        }
                    }
                    "list-item" => out.push_str("</li>"),
                    "list" => {
                        in_list = false;
                        out.push_str("</ul>");
                    }
                    "table-cell" => out.push_str("</td>"),
                    "table-row" => out.push_str("</tr>"),
                    "table" => out.push_str("</table>"),
                    _ => {}
                }
            }
            Event::Text(text) if in_text => paragraph.push_str(&escape(text.as_ref())),
            Event::CData(text) if in_text => paragraph.push_str(&escape(text.as_ref())),
            _ => {}
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn build_zip(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut buffer = std::io::Cursor::new(Vec::new());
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

    #[test]
    fn docx_becomes_clean_html() {
        let bytes = build_zip(&[(
            "word/document.xml",
            r#"<w:document xmlns:w="w"><w:body>
                 <w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>Method</w:t></w:r></w:p>
                 <w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Bold</w:t></w:r><w:r><w:t xml:space="preserve"><![CDATA[ <script>alert(1)</script>]]></w:t></w:r></w:p>
               </w:body></w:document>"#,
        )]);
        let html = to_html("docx", &bytes).unwrap();
        assert!(html.contains("<h2>Method</h2>"), "{html}");
        assert!(html.contains("<strong>Bold</strong>"), "{html}");
        assert!(!html.contains("<script>"), "{html}");
        assert!(
            html.contains("&lt;script&gt;"),
            "the words stay, escaped: {html}"
        );
    }

    #[test]
    fn odt_becomes_clean_html_and_lists_survive() {
        let bytes = build_zip(&[(
            "content.xml",
            r#"<office:document-content xmlns:office="o" xmlns:text="t"><office:body><office:text>
                 <text:h text:outline-level="1">Plan</text:h>
                 <text:list><text:list-item><text:p>One</text:p></text:list-item></text:list>
               </office:text></office:body></office:document-content>"#,
        )]);
        let html = to_html("odt", &bytes).unwrap();
        assert!(html.contains("<h1>Plan</h1>"), "{html}");
        assert!(html.contains("<li>One</li>"), "{html}");
    }

    #[test]
    fn a_spreadsheet_becomes_bounded_rows() {
        // Build a tiny ODS is out of scope here; the call must not panic on
        // bytes it cannot parse and must say so.
        let table = to_table(b"not a spreadsheet");
        assert!(table.sheets.is_empty());
        assert!(table.note.is_some());
    }

    #[test]
    fn ods_and_xlsx_sheets_become_tables_and_text() {
        let ods = build_zip(&[
            ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
            (
                "META-INF/manifest.xml",
                r#"<?xml version="1.0"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>"#,
            ),
            (
                "content.xml",
                r#"<office:document-content xmlns:office="o" xmlns:table="t" xmlns:text="x"><office:body><office:spreadsheet><table:table table:name="Budget"><table:table-row><table:table-cell office:value-type="string"><text:p>Item</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>Cost</text:p></table:table-cell></table:table-row><table:table-row><table:table-cell office:value-type="string"><text:p>Paper</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="12"><text:p>12</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"#,
            ),
        ]);
        let table = to_table(&ods);
        assert!(
            !table.sheets.is_empty(),
            "the ODS was not read: {:?}",
            table.note
        );
        assert_eq!(table.sheets[0].name, "Budget");
        assert_eq!(table.sheets[0].rows[0], ["Item", "Cost"]);
        assert_eq!(table.sheets[0].rows[1], ["Paper", "12"]);
        let text = spreadsheet_text(&ods).unwrap();
        assert!(text.contains("Paper"), "{text}");

        let xlsx = build_zip(&[
            (
                "[Content_Types].xml",
                r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#,
            ),
            (
                "_rels/.rels",
                r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
            ),
            (
                "xl/workbook.xml",
                r#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Marks" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
            ),
            (
                "xl/worksheets/sheet1.xml",
                r#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Subject</t></is></c><c r="B1" t="inlineStr"><is><t>Grade</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>Maths</t></is></c><c r="B2"><v>7</v></c></row></sheetData></worksheet>"#,
            ),
        ]);
        let table = to_table(&xlsx);
        assert!(
            !table.sheets.is_empty(),
            "the XLSX was not read: {:?}",
            table.note
        );
        assert_eq!(table.sheets[0].name, "Marks");
        assert_eq!(table.sheets[0].rows[0], ["Subject", "Grade"]);
        assert_eq!(table.sheets[0].rows[1], ["Maths", "7"]);
    }

    #[test]
    fn image_types_are_judged_by_their_bytes() {
        assert_eq!(image_mime(b"\x89PNG\r\n\x1a\nxxxx"), Some("image/png"));
        assert_eq!(image_mime(b"\xff\xd8\xff\xe0"), Some("image/jpeg"));
        assert_eq!(image_mime(b"GIF89a...."), Some("image/gif"));
        assert_eq!(image_mime(b"RIFFxxxxWEBP...."), Some("image/webp"));
        assert_eq!(image_mime(b"not an image"), None);
    }
}
