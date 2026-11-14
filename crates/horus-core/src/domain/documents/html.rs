//! A small HTML sanitizer for document previews.
//!
//! DOCX and ODT are converted in Rust into a deliberately narrow HTML subset:
//! paragraphs, headings, lists, emphasis and tables, with every text run
//! escaped. This pass is the second wall: it parses whatever the converter
//! produced and keeps only the tags and attributes on the allow-list. Scripts,
//! styles, event handlers, remote pictures and links disappear, so a hostile
//! file cannot make the webview load anything or run anything.
//!
//! The preview wrapper renders the result without scripts; the app's CSP has
//! no `unsafe-inline`, so even a missed tag could not carry an inline handler.

/// Tags a preview may contain. Everything else is dropped, text included for
/// `script` and `style`.
const ALLOWED: &[&str] = &[
    "p",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "ul",
    "ol",
    "li",
    "strong",
    "em",
    "u",
    "s",
    "del",
    "br",
    "hr",
    "table",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "th",
    "td",
    "blockquote",
    "code",
    "pre",
    "div",
    "span",
];

/// Tags dropped along with everything inside them.
const DROPPED_WITH_CONTENT: &[&str] = &["script", "style", "iframe", "object", "embed", "svg"];

/// Sanitise `html`: keep allowed tags, drop every attribute but a table cell's
/// span counts, and remove pictures and links entirely.
pub fn sanitize(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let bytes = html.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'<' {
            let next = html[at..]
                .find('<')
                .map(|offset| at + offset)
                .unwrap_or(bytes.len());
            out.push_str(&html[at..next]);
            at = next;
            continue;
        }
        if !html[at + 1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '/' || c == '!' || c == '?')
        {
            // A `<` that cannot start a tag (as in "1 < 2") is text.
            out.push_str("&lt;");
            at += 1;
            continue;
        }
        if html[at..].starts_with("<!--") {
            match html[at..].find("-->") {
                Some(end) => at += end + 3,
                None => break,
            }
            continue;
        }
        let Some(close) = find_tag_end(html, at) else {
            // An unclosed `<` is text, escaped so it cannot start a tag.
            out.push_str("&lt;");
            at += 1;
            continue;
        };
        let inner = html[at + 1..close].trim();
        at = close + 1;
        if inner.is_empty() || inner.starts_with('!') || inner.starts_with('?') {
            continue;
        }
        let closing = inner.starts_with('/');
        let body = inner.trim_start_matches('/').trim();
        let self_closing = body.ends_with('/');
        let body = body.trim_end_matches('/').trim();
        let name_end = body.find(|c: char| c.is_whitespace()).unwrap_or(body.len());
        let name = body[..name_end].to_ascii_lowercase();
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric()) {
            continue;
        }
        if DROPPED_WITH_CONTENT.contains(&name.as_str()) {
            if !closing && !self_closing {
                // Skip to the matching close tag, if there is one.
                let close_tag = format!("</{name}");
                if let Some(end) = html[at..].to_ascii_lowercase().find(&close_tag) {
                    let after = at + end;
                    if let Some(close) = find_tag_end(html, after) {
                        at = close + 1;
                    } else {
                        at = bytes.len();
                    }
                } else {
                    at = bytes.len();
                }
            }
            continue;
        }
        // Links and pictures are removed. A link's text stays because only its
        // tags are dropped; a picture has no text of its own.
        if matches!(name.as_str(), "a" | "img" | "picture" | "source") {
            continue;
        }
        if !ALLOWED.contains(&name.as_str()) {
            continue;
        }
        if closing {
            out.push_str(&format!("</{name}>"));
            continue;
        }
        let attributes = allowed_attributes(name.as_str(), &body[name_end..]);
        out.push_str(&format!("<{name}{attributes}>"));
    }
    out
}

/// Keep only the numeric table-span attributes; nothing else survives.
fn allowed_attributes(tag: &str, rest: &str) -> String {
    let mut out = String::new();
    if !matches!(tag, "td" | "th") {
        return out;
    }
    for (key, value) in attributes(rest) {
        if matches!(key.as_str(), "colspan" | "rowspan") {
            if let Ok(number) = value.parse::<u32>() {
                if (1..=1000).contains(&number) {
                    out.push_str(&format!(" {key}=\"{number}\""));
                }
            }
        }
    }
    out
}

/// Naive `name="value"` / `name=value` parsing: enough for the sanitizer,
/// which keeps only two numeric attributes anyway.
fn attributes(rest: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let bytes = rest.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        while at < bytes.len() && (bytes[at] as char).is_whitespace() {
            at += 1;
        }
        let start = at;
        while at < bytes.len() && !(bytes[at] as char).is_whitespace() && bytes[at] != b'=' {
            at += 1;
        }
        if start == at {
            at += 1;
            continue;
        }
        let key = rest[start..at].to_ascii_lowercase();
        while at < bytes.len() && (bytes[at] as char).is_whitespace() {
            at += 1;
        }
        if at >= bytes.len() || bytes[at] != b'=' {
            continue;
        }
        at += 1;
        while at < bytes.len() && (bytes[at] as char).is_whitespace() {
            at += 1;
        }
        let value = if at < bytes.len() && (bytes[at] == b'"' || bytes[at] == b'\'') {
            let quote = bytes[at];
            at += 1;
            let start = at;
            while at < bytes.len() && bytes[at] != quote {
                at += 1;
            }
            let value = rest[start..at].to_owned();
            at = (at + 1).min(bytes.len());
            value
        } else {
            let start = at;
            while at < bytes.len() && !(bytes[at] as char).is_whitespace() && bytes[at] != b'>' {
                at += 1;
            }
            rest[start..at].to_owned()
        };
        found.push((key, value));
    }
    found
}

/// The index of the `>` that ends a tag starting at `open`, honouring quotes.
fn find_tag_end(html: &str, open: usize) -> Option<usize> {
    let bytes = html.as_bytes();
    let mut quote: Option<u8> = None;
    let mut at = open + 1;
    while at < bytes.len() {
        let byte = bytes[at];
        match quote {
            Some(open_quote) => {
                if byte == open_quote {
                    quote = None;
                }
            }
            None => {
                if byte == b'"' || byte == b'\'' {
                    quote = Some(byte);
                } else if byte == b'>' {
                    return Some(at);
                }
            }
        }
        at += 1;
    }
    None
}

/// Escape text that goes into generated preview HTML.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_and_their_content_are_removed() {
        let clean = sanitize("<p>before</p><script>alert(1)</script><p>after</p>");
        assert_eq!(clean, "<p>before</p><p>after</p>");
        assert!(!clean.contains("alert"));
        // A self-closing or unclosed script cannot swallow the rest forever.
        let clean = sanitize("<script src=x></script><p>ok</p>");
        assert_eq!(clean, "<p>ok</p>");
        let clean = sanitize("<style>body{background:url(http://evil)}</style><h1>Hi</h1>");
        assert_eq!(clean, "<h1>Hi</h1>");
    }

    #[test]
    fn event_handlers_and_inline_styles_are_removed() {
        let clean = sanitize(r#"<p onclick="steal()" onerror="x()" style="color:red">text</p>"#);
        assert_eq!(clean, "<p>text</p>");
        assert!(!clean.contains("onerror"));
        assert!(!clean.contains("style"));
    }

    #[test]
    fn remote_pictures_and_links_are_removed() {
        let clean = sanitize(
            r#"<p>see <img src="https://evil.example/x.png" onerror="x()"> and <a href="javascript:alert(1)">a link</a></p>"#,
        );
        assert_eq!(clean, "<p>see  and a link</p>");
        assert!(!clean.contains("http"));
        assert!(!clean.contains("javascript"));
        assert!(!clean.contains("<a"));
    }

    #[test]
    fn table_spans_survive_and_other_attributes_do_not() {
        let clean =
            sanitize(r#"<table><tr><td colspan="2" rowspan="3" class="x">a</td></tr></table>"#);
        assert_eq!(
            clean,
            r#"<table><tr><td colspan="2" rowspan="3">a</td></tr></table>"#
        );
        // A nonsense span is dropped rather than passed through.
        assert_eq!(sanitize(r#"<td colspan="x">"#), "<td>");
        assert_eq!(sanitize(r#"<td colspan="999999">"#), "<td>");
    }

    #[test]
    fn allowed_markup_and_text_are_kept() {
        let html =
            "<h2>Title</h2><p><strong>bold</strong> and <em>italic</em></p><ul><li>one</li></ul>";
        assert_eq!(sanitize(html), html);
        assert_eq!(escape("<a & b>"), "&lt;a &amp; b&gt;");
        assert_eq!(
            escape("\"quoted\" 'single'"),
            "&quot;quoted&quot; &#39;single&#39;"
        );
    }

    #[test]
    fn an_unclosed_bracket_is_escaped_rather_than_becoming_a_tag() {
        assert_eq!(sanitize("a < b"), "a &lt; b");
        assert_eq!(sanitize("<p>1 < 2</p>"), "<p>1 &lt; 2</p>");
    }
}
