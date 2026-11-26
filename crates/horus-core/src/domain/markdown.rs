//! Pages as Markdown, and Markdown as pages.
//!
//! This is the Rust twin of `apps/desktop/src/lib/markdown.ts`: it reads the
//! same Yjs document the editor writes (Tiptap through y-prosemirror) and
//! produces the same bytes. The two are kept honest by a shared fixture test:
//! `fixtures/markdown/*.json` is converted by both and compared with the
//! committed `*.md` files, so a drift in either one fails CI.
//!
//! Reading walks the XML fragment into a small tree, then renders it with the
//! same rules as the TypeScript file (blocks, inline runs, lists, tables and
//! quotes). Anything the renderer does not know keeps its text, so a page never
//! loses words on the way out.
//!
//! Writing parses CommonMark with GFM tables, task lists and strikethrough
//! (`pulldown-cmark`) plus the two marks CommonMark lacks that Horus uses:
//! `==highlight==` and `<u>underline</u>`. It builds the element names and
//! attribute shapes the editor schema expects, so an imported page opens and
//! edits normally.

use std::collections::BTreeMap;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use uuid::Uuid;
use yrs::types::text::YChange;
use yrs::types::xml::XmlElementPrelim;
use yrs::types::xml::XmlTextPrelim;
use yrs::updates::decoder::Decode;
use yrs::{
    Any, Doc, Number, Out, ReadTxn, StateVector, Text, Transact, Update, Xml, XmlFragment, XmlOut,
};

use crate::{Error, Result};

/// The Yjs fragment the editor (Tiptap's Collaboration extension) writes to.
pub const FRAGMENT: &str = "default";

/// Marks nest in this order, the ProseMirror schema's own rank order, so
/// `==*note*==` comes out the same way whichever order the document stored
/// them in. The Yjs document holds marks in a hash map, so this ordering has to
/// be fixed here rather than read from it.
const MARK_ORDER: [&str; 7] = [
    "bold",
    "code",
    "italic",
    "strike",
    "underline",
    "highlight",
    "link",
];

/// Where a picture was written, relative to the page being written: it takes
/// the picture's source and its name.
pub type ImageResolver<'a> = &'a dyn Fn(&str, &str) -> Option<String>;

/// What a link's target means: the page a `[[wiki link]]` or a relative `.md`
/// path stands for, if one exists.
pub type LinkResolver<'a> = &'a dyn Fn(&str) -> Option<Uuid>;

/// The ways an import can turn something it reads into a page or a picture.
/// Every one of them is optional: without them, `[[links]]` stay unresolved
/// and pictures keep an empty address, which is what the simple entry point
/// does.
#[derive(Default, Clone, Copy)]
pub struct Resolvers<'a> {
    /// A `[[wiki link]]` target to the page it means.
    pub link: Option<LinkResolver<'a>>,
    /// A relative `.md` link destination (as an export writes) to its page.
    pub path: Option<LinkResolver<'a>>,
    /// A picture named by a local path, read into the page.
    pub image: Option<ImageResolver<'a>>,
}

/// What a link to a page the reader may not see says instead of its label.
/// The stored label is the target's title when the link was made, so showing it
/// would disclose that title.
pub const HIDDEN_PAGE_TEXT: &str = "Private page";

/// The same placeholder for a link to a Private document.
pub const HIDDEN_DOCUMENT_TEXT: &str = "Private document";

/// How page links and pictures come out. The defaults reproduce
/// `lib/markdown.ts` exactly; an export passes resolvers that turn them into
/// links to the files it wrote.
#[derive(Default, Clone, Copy)]
pub struct MarkdownOptions<'a> {
    /// The current title of a page, for `[[Title]]`.
    pub titles: Option<&'a dyn Fn(Uuid) -> Option<String>>,
    /// Where an exported page lives, relative to the page being written. When
    /// set, a page link becomes `[Title](path)`.
    pub page_link: Option<&'a dyn Fn(Uuid) -> Option<String>>,
    /// Where a picture was written, relative to the page. When set, an image
    /// becomes `![name](path)`.
    pub image_src: Option<ImageResolver<'a>>,
    /// Which link targets the reader may name at all. A door serving one app
    /// passes its visibility here: a link to a page the app may not see renders
    /// as [`HIDDEN_PAGE_TEXT`], never its stored label. Left unset, every link
    /// is named, which is what an export wants.
    pub link_visible: Option<&'a dyn Fn(Uuid) -> bool>,
    /// The current name of a document, for `[[document]]` links.
    pub document_titles: Option<&'a dyn Fn(Uuid) -> Option<String>>,
    /// Which documents the reader may name. A link to a Private document
    /// renders as [`HIDDEN_DOCUMENT_TEXT`].
    pub document_visible: Option<&'a dyn Fn(Uuid) -> bool>,
    /// The current title of a schedule event, for `[[event]]` links.
    pub event_titles: Option<&'a dyn Fn(Uuid) -> Option<String>>,
}

impl<'a> MarkdownOptions<'a> {
    /// Just the page titles: the shape `lib/markdown.ts` uses.
    pub fn titles(titles: &'a dyn Fn(Uuid) -> Option<String>) -> Self {
        MarkdownOptions {
            titles: Some(titles),
            ..MarkdownOptions::default()
        }
    }
}

// --- Reading a page -----------------------------------------------------

/// One node of a page, as read out of the Yjs document.
#[derive(Debug, Clone, PartialEq)]
enum Node {
    Element {
        tag: String,
        attrs: BTreeMap<String, Value>,
        children: Vec<Node>,
    },
    /// A run of text with the marks that apply to it.
    Chunk {
        text: String,
        marks: BTreeMap<String, Value>,
    },
}

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Str(String),
    Int(i64),
    Bool(bool),
    /// A mark's attributes (a map), or any other structured value.
    Map(BTreeMap<String, Value>),
    Other,
}

impl Value {
    fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(text) => Some(text),
            _ => None,
        }
    }

    fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(n) => Some(*n),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(value) => Some(*value),
            _ => None,
        }
    }
}

impl Node {
    fn attr(&self, name: &str) -> Option<&Value> {
        match self {
            Node::Element { attrs, .. } => attrs.get(name),
            Node::Chunk { .. } => None,
        }
    }

    fn children(&self) -> &[Node] {
        match self {
            Node::Element { children, .. } => children,
            Node::Chunk { .. } => &[],
        }
    }

    fn tag(&self) -> Option<&str> {
        match self {
            Node::Element { tag, .. } => Some(tag),
            Node::Chunk { .. } => None,
        }
    }
}

/// Read a page's full Yjs state into the fragment's children.
fn read(state: &[u8]) -> Result<Vec<Node>> {
    let doc = Doc::new();
    let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
    {
        let update = Update::decode_v1(state)
            .map_err(|e| Error::Document(format!("stored state is corrupt: {e}")))?;
        doc.transact_mut()
            .apply_update(update)
            .map_err(|e| Error::Document(format!("cannot apply state: {e}")))?;
    }
    let txn = doc.transact();
    Ok(fragment
        .children(&txn)
        .map(|child| convert(&child, &txn))
        .collect())
}

fn convert<T: ReadTxn>(node: &XmlOut, txn: &T) -> Node {
    match node {
        XmlOut::Element(element) => Node::Element {
            tag: element.tag().to_string(),
            attrs: element
                .attributes(txn)
                .map(|(key, value)| (key.to_owned(), value_of(value)))
                .collect(),
            children: element
                .children(txn)
                .map(|child| convert(&child, txn))
                .collect(),
        },
        XmlOut::Text(text) => Node::Element {
            // The runs of text inside one element are siblings, kept in order
            // under a wrapper the renderer flattens.
            tag: "#text".to_owned(),
            attrs: BTreeMap::new(),
            children: text
                .diff(txn, YChange::identity)
                .into_iter()
                .filter_map(|chunk| match chunk.insert {
                    Out::Any(Any::String(text)) => Some(Node::Chunk {
                        text: text.to_string(),
                        marks: chunk
                            .attributes
                            .map(|attrs| {
                                attrs
                                    .iter()
                                    .map(|(key, value)| (mark_name(key), value_of_any(value)))
                                    .collect()
                            })
                            .unwrap_or_default(),
                    }),
                    _ => None,
                })
                .collect(),
        },
        XmlOut::Fragment(fragment) => Node::Element {
            tag: "#fragment".to_owned(),
            attrs: BTreeMap::new(),
            children: fragment
                .children(txn)
                .map(|child| convert(&child, txn))
                .collect(),
        },
    }
}

/// y-prosemirror appends a hash to marks that can overlap themselves, as in
/// `link--Ab3dEf9h`. The hash says nothing about the mark itself.
fn mark_name(key: &str) -> String {
    match key.rsplit_once("--") {
        Some((name, hash))
            if hash.len() == 8
                && hash
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')) =>
        {
            name.to_owned()
        }
        _ => key.to_owned(),
    }
}

fn value_of(value: Out) -> Value {
    match value {
        Out::Any(any) => value_of_any(&any),
        _ => Value::Other,
    }
}

fn value_of_any(value: &Any) -> Value {
    match value {
        Any::String(text) => Value::Str(text.to_string()),
        Any::Number(Number::Int(n)) => Value::Int(*n),
        Any::Number(Number::Float(f)) => Value::Int(*f as i64),
        Any::Bool(value) => Value::Bool(*value),
        Any::Map(map) => Value::Map(
            map.iter()
                .map(|(key, value)| (key.clone(), value_of_any(value)))
                .collect(),
        ),
        _ => Value::Other,
    }
}

/// The rendered body of a page held as its full Yjs state.
pub fn page_to_markdown(state: &[u8], options: &MarkdownOptions) -> Result<String> {
    let nodes = read(state)?;
    Ok(blocks(&nodes, "\n\n", options))
}

/// The whole page: `# Title`, then the body. This is `toMarkdown` in
/// `lib/markdown.ts`, byte for byte.
pub fn page_markdown(title: &str, state: &[u8], options: &MarkdownOptions) -> Result<String> {
    let nodes = read(state)?;
    Ok(render_page(title, &nodes, options))
}

/// The same as [`page_markdown`], for a document already open.
pub fn page_markdown_doc(title: &str, doc: &Doc, options: &MarkdownOptions) -> String {
    let txn = doc.transact();
    let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
    let nodes: Vec<Node> = fragment
        .children(&txn)
        .map(|child| convert(&child, &txn))
        .collect();
    render_page(title, &nodes, options)
}

fn render_page(title: &str, nodes: &[Node], options: &MarkdownOptions) -> String {
    let body = blocks(nodes, "\n\n", options);
    let name = if title.trim().is_empty() {
        "Untitled"
    } else {
        title
    };
    let page = if body.is_empty() {
        format!("# {name}\n")
    } else {
        format!("# {name}\n\n{body}\n")
    };
    // No line ends in a space: a hard break is a backslash, not two spaces.
    page.split('\n')
        .map(|line| line.trim_end_matches([' ', '\t']))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The visible words of a page, with the Markdown taken out. `options` decides
/// how a link to a page the reader may not see is named, exactly as for the
/// Markdown.
pub fn page_plain_text(state: &[u8], options: &MarkdownOptions) -> Result<String> {
    let nodes = read(state)?;
    Ok(render_plain(&nodes, options).trim_end().to_owned())
}

fn render_plain(nodes: &[Node], options: &MarkdownOptions) -> String {
    let mut out = String::new();
    for node in nodes {
        match node {
            Node::Chunk { text, .. } => out.push_str(text),
            Node::Element { tag, children, .. } => {
                if tag == "mathInline" || tag == "mathBlock" {
                    // The LaTeX is the page's words, so search can find a
                    // topic by the symbols it is written with.
                    out.push_str(math_latex(node));
                    if tag == "mathBlock" && !out.ends_with('\n') {
                        out.push('\n');
                    }
                    continue;
                }
                if tag == "pageLink" {
                    // A link stands for the page, document or event it names,
                    // unless the reader may not see it: then its title stays
                    // out of the text.
                    let document = node
                        .attr("documentId")
                        .and_then(Value::as_str)
                        .filter(|id| !id.is_empty())
                        .and_then(|id| Uuid::parse_str(id).ok());
                    if let Some(document) = document {
                        let hidden = options
                            .document_visible
                            .is_some_and(|visible| !visible(document));
                        if hidden {
                            out.push_str(HIDDEN_DOCUMENT_TEXT);
                        } else {
                            let label = options
                                .document_titles
                                .and_then(|titles| titles(document))
                                .or_else(|| {
                                    node.attr("label")
                                        .and_then(Value::as_str)
                                        .map(str::to_owned)
                                })
                                .unwrap_or_else(|| "Untitled".to_owned());
                            out.push_str(&label);
                        }
                        continue;
                    }
                    let event = node
                        .attr("eventId")
                        .and_then(Value::as_str)
                        .filter(|id| !id.is_empty())
                        .and_then(|id| Uuid::parse_str(id).ok());
                    if let Some(event) = event {
                        let label = options
                            .event_titles
                            .and_then(|titles| titles(event))
                            .or_else(|| {
                                node.attr("label")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned)
                            })
                            .unwrap_or_else(|| "Untitled".to_owned());
                        out.push_str(&label);
                        continue;
                    }
                    let id = node
                        .attr("pageId")
                        .and_then(Value::as_str)
                        .and_then(|id| Uuid::parse_str(id).ok());
                    let hidden = match (id, options.link_visible) {
                        (Some(id), Some(visible)) => !visible(id),
                        _ => false,
                    };
                    if hidden {
                        out.push_str(HIDDEN_PAGE_TEXT);
                    } else {
                        let label = node
                            .attr("label")
                            .and_then(Value::as_str)
                            .unwrap_or("Untitled");
                        out.push_str(label);
                    }
                    continue;
                }
                out.push_str(&render_plain(children, options));
                // Blocks end a line, so words of neighbouring blocks stay apart.
                if !is_inline(tag) && !out.ends_with('\n') {
                    out.push('\n');
                }
            }
        }
    }
    out
}

fn is_inline(tag: &str) -> bool {
    matches!(
        tag,
        "#text" | "#fragment" | "hardBreak" | "pageLink" | "image" | "mathInline"
    )
}

/// The source of a math node, whichever kind it is.
fn math_latex(node: &Node) -> &str {
    node.attr("latex").and_then(Value::as_str).unwrap_or("")
}

// --- Rendering ---------------------------------------------------------

fn inline(nodes: &[Node], options: &MarkdownOptions) -> String {
    let mut out = String::new();
    for node in nodes {
        match node {
            Node::Chunk { text, marks } => out.push_str(&text_with_marks(text, marks)),
            Node::Element { tag, children, .. } => match tag.as_str() {
                "hardBreak" => out.push_str("\\\n"),
                "pageLink" => out.push_str(&page_link(node, options)),
                "image" => out.push_str(&image(node, options)),
                "mathInline" => out.push_str(&format!("${}$", math_latex(node))),
                _ => out.push_str(&inline(children, options)),
            },
        }
    }
    out
}

/// One run of text: escape it, wrap it in its marks, then in its link.
fn text_with_marks(text: &str, marks: &BTreeMap<String, Value>) -> String {
    let mut ordered: Vec<&String> = marks.keys().collect();
    ordered.sort_by_key(|name| mark_rank(name));

    if ordered.iter().any(|name| name.as_str() == "code") {
        return format!("`{text}`");
    }
    let escaped = escape(text);
    let trimmed = escaped.trim();
    // A run of nothing but spaces keeps every one of them: joining it up
    // would quietly change the words around it.
    let (lead, trail) = if trimmed.is_empty() {
        (escaped.as_str(), "")
    } else {
        let lead = &escaped[..escaped.find(trimmed).unwrap_or(0)];
        let trail = &escaped[escaped
            .rfind(trimmed)
            .map_or(escaped.len(), |at| at + trimmed.len())..];
        (lead, trail)
    };
    let core = trimmed;
    let mut wrapped = core.to_owned();
    for name in &ordered {
        if wrapped.is_empty() {
            break;
        }
        if let Some((open, close)) = mark_wrap(name) {
            wrapped = format!("{open}{wrapped}{close}");
        }
    }
    let body = format!("{lead}{wrapped}{trail}");
    match marks.get("link") {
        Some(value) => format!("[{body}]({})", href_of(value)),
        None => body,
    }
}

fn mark_rank(name: &str) -> usize {
    MARK_ORDER
        .iter()
        .position(|known| *known == name)
        .unwrap_or(MARK_ORDER.len())
}

fn mark_wrap(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "bold" => Some(("**", "**")),
        "italic" => Some(("*", "*")),
        "strike" => Some(("~~", "~~")),
        "highlight" => Some(("==", "==")),
        "underline" => Some(("<u>", "</u>")),
        _ => None,
    }
}

/// The address a link mark points at.
fn href_of(value: &Value) -> String {
    match value {
        Value::Map(attrs) => attrs
            .get("href")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        Value::Str(href) => href.clone(),
        _ => String::new(),
    }
}

/// Escape what would otherwise turn into formatting. A lone `$` is escaped
/// too, so it comes back as text instead of becoming an equation.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(ch, '\\' | '`' | '*' | '_' | '[' | ']' | '$') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn page_link(node: &Node, options: &MarkdownOptions) -> String {
    // A `[[document]]` link carries the document's id. Exports write its
    // current name; a reader who may not see it gets the placeholder.
    let document = node
        .attr("documentId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .and_then(|id| Uuid::parse_str(id).ok());
    if let Some(document) = document {
        if options
            .document_visible
            .is_some_and(|visible| !visible(document))
        {
            return format!("[[{HIDDEN_DOCUMENT_TEXT}]]");
        }
        let label = options
            .document_titles
            .and_then(|titles| titles(document))
            .or_else(|| {
                node.attr("label")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "Untitled".to_owned());
        return format!("[[{label}]]");
    }
    let event = node
        .attr("eventId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .and_then(|id| Uuid::parse_str(id).ok());
    if let Some(event) = event {
        let label = options
            .event_titles
            .and_then(|titles| titles(event))
            .or_else(|| {
                node.attr("label")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "Untitled".to_owned());
        return format!("[[{label}]]");
    }
    let id = node
        .attr("pageId")
        .and_then(Value::as_str)
        .and_then(|id| Uuid::parse_str(id).ok());
    // A link to a page the reader may not see is named by nothing at all: the
    // stored label is the target's title when the link was made, so it would
    // disclose a title the reader is not allowed to know.
    if let (Some(id), Some(visible)) = (id, options.link_visible) {
        if !visible(id) {
            return format!("[[{HIDDEN_PAGE_TEXT}]]");
        }
    }
    let label = id
        .and_then(|id| options.titles.and_then(|titles| titles(id)))
        .or_else(|| {
            node.attr("label")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "Untitled".to_owned());
    match (id, options.page_link) {
        (Some(id), Some(resolve)) => match resolve(id) {
            Some(href) => format!("[{label}]({href})"),
            None => format!("[[{label}]]"),
        },
        _ => format!("[[{label}]]"),
    }
}

fn image(node: &Node, options: &MarkdownOptions) -> String {
    let name = node.attr("name").and_then(Value::as_str).unwrap_or("image");
    let src = node.attr("src").and_then(Value::as_str).unwrap_or("");
    let path = options.image_src.and_then(|resolve| resolve(src, name));
    // A destination with a space is not a valid link at all, so the path is
    // percent-encoded; the importer decodes it again. Brackets in the alt text
    // would end it early, so they are escaped.
    let alt = escape_alt(name);
    match path {
        Some(path) => format!("![{alt}]({})", encode_path(&path)),
        None => format!("![{alt}]()"),
    }
}

/// Escape what would end an image's alt text early.
fn escape_alt(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(ch, '\\' | '[' | ']') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Percent-encode the bytes of a link or picture destination that would
/// otherwise end it or break it: spaces, `#`, `?`, `%` and the brackets.
pub(crate) fn encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        match byte {
            b' ' => out.push_str("%20"),
            b'#' => out.push_str("%23"),
            b'?' => out.push_str("%3F"),
            b'%' => out.push_str("%25"),
            b'[' => out.push_str("%5B"),
            b']' => out.push_str("%5D"),
            b'(' => out.push_str("%28"),
            b')' => out.push_str("%29"),
            _ => out.push(byte as char),
        }
    }
    out
}

/// Undo the percent-encoding an export puts in a destination.
pub(crate) fn decode_path(dest: &str) -> String {
    let bytes = dest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
            if let Some(value) = hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                out.push(value);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| dest.to_owned())
}

/// Prefixes every line; blank lines get `blank` (nothing, or a bare ">").
fn indent(text: &str, prefix: &str, first: &str, blank: &str) -> String {
    text.split('\n')
        .enumerate()
        .map(|(index, line)| {
            let lead = if index == 0 {
                first
            } else if line.is_empty() {
                blank
            } else {
                prefix
            };
            format!("{lead}{line}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn quote(text: &str) -> String {
    indent(text, "> ", "> ", ">")
}

fn list(node: &Node, options: &MarkdownOptions) -> String {
    let start = node.attr("start").and_then(Value::as_int).unwrap_or(1);
    node.children()
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let marker = match node.tag() {
                Some("orderedList") => format!("{}. ", start + index as i64),
                Some("taskList") => {
                    let checked = item
                        .attr("checked")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    format!("- [{}] ", if checked { "x" } else { " " })
                }
                _ => "- ".to_owned(),
            };
            // Blocks inside one item are separated by a single newline; a
            // nested list then keeps its place.
            let body = blocks(item.children(), "\n", options);
            indent(&body, &" ".repeat(marker.len()), &marker, "")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn cell_text(cell: &Node, options: &MarkdownOptions) -> String {
    blocks(cell.children(), " ", options)
        .replace('\n', " ")
        .replace('|', "\\|")
        .trim()
        .to_owned()
}

fn table(node: &Node, options: &MarkdownOptions) -> String {
    let rows: Vec<Vec<String>> = node
        .children()
        .iter()
        .map(|row| {
            row.children()
                .iter()
                .map(|cell| cell_text(cell, options))
                .collect()
        })
        .collect();
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 {
        return String::new();
    }
    let line = |cells: &[String]| {
        let padded = (0..width)
            .map(|index| cells.get(index).cloned().unwrap_or_default())
            .collect::<Vec<_>>()
            .join(" | ");
        format!("| {padded} |")
    };
    let empty = Vec::new();
    let head = rows.first().unwrap_or(&empty);
    let mut lines = vec![line(head), line(&vec!["---".to_owned(); width])];
    lines.extend(rows.iter().skip(1).map(|row| line(row)));
    lines.join("\n")
}

fn block(node: &Node, options: &MarkdownOptions) -> String {
    match node {
        Node::Chunk { .. } => inline(std::slice::from_ref(node), options),
        Node::Element { tag, children, .. } => match tag.as_str() {
            "paragraph" => inline(children, options),
            "heading" => {
                let level = node
                    .attr("level")
                    .and_then(Value::as_int)
                    .unwrap_or(1)
                    .clamp(1, 6);
                format!(
                    "{} {}",
                    "#".repeat(level as usize),
                    inline(children, options)
                )
            }
            "bulletList" | "orderedList" | "taskList" => list(node, options),
            "blockquote" => quote(&blocks(children, "\n\n", options)),
            "callout" => {
                let tone = node
                    .attr("tone")
                    .and_then(Value::as_str)
                    .unwrap_or("note")
                    .to_uppercase();
                quote(&format!(
                    "**{tone}**\n\n{}",
                    blocks(children, "\n\n", options)
                ))
            }
            "codeBlock" => {
                let language = node.attr("language").and_then(Value::as_str).unwrap_or("");
                let code = text_of(children);
                format!("```{language}\n{code}\n```")
            }
            "horizontalRule" => "---".to_owned(),
            "table" => table(node, options),
            "image" => image(node, options),
            "mathBlock" => format!("$$\n{}\n$$", math_latex(node)),
            "#text" | "#fragment" => blocks(children, "\n\n", options),
            _ => {
                if children.is_empty() {
                    inline(std::slice::from_ref(node), options)
                } else {
                    blocks(children, "\n\n", options)
                }
            }
        },
    }
}

fn text_of(nodes: &[Node]) -> String {
    let mut out = String::new();
    for node in nodes {
        match node {
            Node::Chunk { text, .. } => out.push_str(text),
            Node::Element { children, .. } => out.push_str(&text_of(children)),
        }
    }
    out
}

fn blocks(nodes: &[Node], separator: &str, options: &MarkdownOptions) -> String {
    nodes
        .iter()
        .map(|node| block(node, options))
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(separator)
}

// --- Markdown to a page ------------------------------------------------

/// Markdown becomes the Yjs state of a page. The result opens in the editor as
/// it is: same fragment, same node and mark names, same attribute shapes.
///
/// `resolve_link` turns a `[[target]]` into the page it means, if one exists.
pub fn markdown_to_page(
    markdown: &str,
    resolve_link: &dyn Fn(&str) -> Option<Uuid>,
) -> Result<Vec<u8>> {
    markdown_to_page_with(
        markdown,
        &Resolvers {
            link: Some(resolve_link),
            ..Resolvers::default()
        },
    )
}

/// The same as [`markdown_to_page`], with a way to read a picture a page
/// refers to into the page itself. The resolver takes the address as written
/// and the file name, and returns a `data:` URL (or nothing, which leaves the
/// picture with an empty address).
pub fn markdown_to_page_with(markdown: &str, resolvers: &Resolvers<'_>) -> Result<Vec<u8>> {
    let blocks = parse(markdown, *resolvers);
    let doc = Doc::new();
    write_blocks(&doc, &blocks);
    let txn = doc.transact();
    Ok(txn.encode_state_as_update_v1(&StateVector::default()))
}

/// Replace a page's whole body with `markdown`, expressed as one normal Yjs
/// update against its current state. Applying it to the stored state removes
/// the old blocks and inserts the new ones, so history and the index see an
/// ordinary change rather than a rewritten document.
pub fn replace_page_markdown(
    state: &[u8],
    markdown: &str,
    resolve_link: &dyn Fn(&str) -> Option<Uuid>,
) -> Result<Vec<u8>> {
    let doc = Doc::new();
    if !state.is_empty() {
        let update = Update::decode_v1(state)
            .map_err(|e| Error::Document(format!("stored update is corrupt: {e}")))?;
        doc.transact_mut()
            .apply_update(update)
            .map_err(|e| Error::Document(format!("cannot apply update: {e}")))?;
    }
    let blocks = parse(
        markdown,
        Resolvers {
            link: Some(resolve_link),
            ..Resolvers::default()
        },
    );
    let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
    let mut txn = doc.transact_mut();
    let len = fragment.len(&txn);
    if len > 0 {
        fragment.remove_range(&mut txn, 0, len);
    }
    for block in &blocks {
        write_block(&fragment, &mut txn, block);
    }
    Ok(txn.encode_update_v1())
}

#[derive(Debug, Clone, PartialEq)]
enum Block {
    Paragraph(Vec<Inline>),
    Heading {
        level: u8,
        content: Vec<Inline>,
    },
    Code {
        language: String,
        code: String,
    },
    Rule,
    Quote(Vec<Block>),
    /// A quote whose first line is a bold tone (`> **WARNING**`) is how a
    /// callout exports; this puts the callout back.
    Callout {
        tone: String,
        content: Vec<Block>,
    },
    List {
        ordered: bool,
        start: i64,
        task: bool,
        items: Vec<ListItem>,
    },
    Table {
        head: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    Picture {
        src: String,
        name: String,
    },
    DisplayMath {
        latex: String,
    },
}

/// A math run carved out before CommonMark parsing; `$...$` and `$$...$$`.
#[derive(Debug, Clone, PartialEq)]
enum Equation {
    Inline(String),
    Block(String),
}

#[derive(Debug, Clone, PartialEq)]
struct ListItem {
    checked: Option<bool>,
    blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq)]
enum Inline {
    Text {
        text: String,
        marks: Vec<Mark>,
        /// The address when the run carries a link mark.
        link: Option<String>,
    },
    HardBreak,
    PageLink {
        page_id: Option<Uuid>,
        label: String,
    },
    Picture {
        src: String,
        name: String,
    },
    Math {
        latex: String,
    },
}

/// Ordered the way the schema ranks them, so a written document matches what
/// the editor itself would have produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Mark {
    Bold,
    Code,
    Italic,
    Strike,
    Underline,
    Highlight,
    Link,
}

impl Mark {
    fn name(self) -> &'static str {
        match self {
            Mark::Bold => "bold",
            Mark::Code => "code",
            Mark::Italic => "italic",
            Mark::Strike => "strike",
            Mark::Underline => "underline",
            Mark::Highlight => "highlight",
            Mark::Link => "link",
        }
    }
}

/// A `[[Page]]` reference, swapped for a placeholder before parsing and put
/// back where the placeholder lands.
const LINK_TAG: &str = "horus-page-link";

/// An Obsidian-style `![[picture.png]]` embed, swapped for a placeholder the
/// same way and turned back into an image node.
const IMAGE_TAG: &str = "horus-image-embed";

/// `$...$` and `$$...$$` are not CommonMark either. They become placeholders
/// the builder turns into math nodes, so the LaTeX never passes through the
/// Markdown parser (which would eat backslashes and underscores).
const MATH_TAG: &str = "horus-math";

fn parse(markdown: &str, resolvers: Resolvers<'_>) -> Vec<Block> {
    // `$...$`, `$$...$$`, `[[Page]]` and `![[picture]]` are not CommonMark, so
    // they are carved out first: each becomes an HTML placeholder that the
    // builder turns back into a math node, page link or picture.
    let (markdown, maths) = replace_math(markdown);
    let mut links: Vec<(String, Option<Uuid>)> = Vec::new();
    let mut embeds: Vec<String> = Vec::new();
    let replaced = replace_links(&markdown, resolvers.link, &mut links, &mut embeds);

    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_STRIKETHROUGH);

    let mut builder = Builder::new(links, embeds, maths, resolvers);
    for event in Parser::new_ext(&replaced, options) {
        builder.event(event);
    }
    builder.finish()
}

/// Carve `$...$` and `$$...$$` out of the Markdown.
///
/// Inline math needs no space right inside its dollars, so prices such as
/// `$5 and $10` do not turn into equations. A backslash before a dollar keeps
/// it a dollar. Block math keeps its own line.
fn replace_math(markdown: &str) -> (String, Vec<Equation>) {
    let bytes = markdown.as_bytes();
    let mut out = String::with_capacity(markdown.len());
    let mut maths = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'\\' && bytes.get(at + 1) == Some(&b'$') {
            out.push_str("\\$");
            at += 2;
            continue;
        }
        if bytes[at] != b'$' {
            let ch = markdown[at..].chars().next().unwrap_or('\0');
            out.push(ch);
            at += ch.len_utf8();
            continue;
        }
        // Block math: `$$ ... $$`, possibly over several lines.
        if bytes.get(at + 1) == Some(&b'$') {
            if let Some(end) = markdown[at + 2..].find("$$").map(|offset| at + 2 + offset) {
                let latex = markdown[at + 2..end].trim().to_owned();
                let index = maths.len();
                maths.push(Equation::Block(latex));
                if !out.ends_with('\n') && !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&format!("<{MATH_TAG}-block-{index}>"));
                out.push('\n');
                at = end + 2;
                continue;
            }
        }
        if let Some((close, latex)) = inline_math(markdown, at) {
            let index = maths.len();
            maths.push(Equation::Inline(latex.to_owned()));
            out.push_str(&format!("<{MATH_TAG}-inline-{index}>"));
            at = close + 1;
            continue;
        }
        out.push('$');
        at += 1;
    }
    (out, maths)
}

/// The closing dollar of an inline equation starting at `open`, and its LaTeX.
///
/// An escaped `\$` is never the closing dollar, so `$5 and \$10` stays text
/// instead of becoming an equation that runs across the escape.
fn inline_math(markdown: &str, open: usize) -> Option<(usize, &str)> {
    let rest = markdown.get(open + 1..)?;
    let first = rest.chars().next()?;
    if first.is_whitespace() || first == '$' {
        return None;
    }
    let mut escaped = false;
    for (offset, ch) in rest.char_indices() {
        if ch == '\n' {
            return None;
        }
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '$' {
            if offset == 0 {
                return None;
            }
            let before = rest[..offset].chars().next_back()?;
            if before.is_whitespace() {
                return None;
            }
            return Some((open + 1 + offset, &rest[..offset]));
        }
    }
    None
}

/// Swap `[[target]]` and `[[target|alias]]` for a placeholder tag, recording
/// what each one resolves to; `![[target]]` and `![[target|300]]` become
/// embedded-picture placeholders.
fn replace_links(
    markdown: &str,
    resolve_link: Option<LinkResolver<'_>>,
    links: &mut Vec<(String, Option<Uuid>)>,
    embeds: &mut Vec<String>,
) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut rest = markdown;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else {
            break;
        };
        let inner = &after[..end];
        // A nested bracket or a newline means this was not a page link.
        if inner.contains('[') || inner.contains('\n') {
            out.push_str(&rest[..start + 2]);
            rest = after;
            continue;
        }
        let (target, alias) = match inner.split_once('|') {
            Some((target, alias)) => (target.trim(), alias.trim()),
            None => (inner.trim(), inner.trim()),
        };
        if target.is_empty() {
            out.push_str(&rest[..start + 2]);
            rest = after;
            continue;
        }
        // A `!` right before the brackets embeds the target, as Obsidian
        // writes a picture; an escaped `\!` stays literal text.
        let embedded = start > 0
            && rest.as_bytes()[start - 1] == b'!'
            && (start < 2 || rest.as_bytes()[start - 2] != b'\\');
        if embedded {
            out.push_str(&rest[..start - 1]);
            let index = embeds.len();
            embeds.push(target.to_owned());
            out.push_str(&format!("<{IMAGE_TAG}-{index}>"));
        } else {
            let label = if alias.is_empty() { target } else { alias };
            let index = links.len();
            links.push((
                label.to_owned(),
                resolve_link.and_then(|resolve| resolve(target)),
            ));
            out.push_str(&rest[..start]);
            out.push_str(&format!("<{LINK_TAG}-{index}>"));
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

/// One open container while the event stream is read.
enum Frame {
    Blocks(Vec<Block>),
    Quote(Vec<Block>),
    List {
        ordered: bool,
        start: i64,
        items: Vec<ListItem>,
    },
    Item {
        checked: Option<bool>,
        blocks: Vec<Block>,
    },
    Table {
        head: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
        in_head: bool,
    },
    Row(Vec<Vec<Inline>>),
    Cell(Vec<Inline>),
}

struct Builder<'a> {
    stack: Vec<Frame>,
    /// The block being filled with inline runs, if any.
    inlines: Vec<Inline>,
    marks: Vec<Mark>,
    /// The address of the link being read, from its start event.
    link_dest: Option<String>,
    /// The code of a code block, collected one event at a time.
    code: Option<(String, String)>,
    /// The level of the heading being read, from its start event.
    heading: Option<u8>,
    /// The address of the picture being read, and its alt text.
    picture: Option<(String, String)>,
    /// Whether the run being read sits between two `==` markers. It carries
    /// over between text events, so `**==x==**` keeps its one highlight.
    in_highlight: bool,
    /// The page a local `.md` link resolved to, filled by its start event and
    /// used by its end.
    pending_page_link: Option<Uuid>,
    links: Vec<(String, Option<Uuid>)>,
    /// The picture each `![[embed]]` placeholder stands for.
    embeds: Vec<String>,
    /// The LaTeX each math placeholder stands for.
    maths: Vec<Equation>,
    /// Reads a picture this page refers to into the page.
    resolvers: Resolvers<'a>,
}

impl<'a> Builder<'a> {
    fn new(
        links: Vec<(String, Option<Uuid>)>,
        embeds: Vec<String>,
        maths: Vec<Equation>,
        resolvers: Resolvers<'a>,
    ) -> Self {
        Builder {
            stack: vec![Frame::Blocks(Vec::new())],
            inlines: Vec::new(),
            marks: Vec::new(),
            link_dest: None,
            code: None,
            heading: None,
            picture: None,
            in_highlight: false,
            pending_page_link: None,
            links,
            embeds,
            maths,
            resolvers,
        }
    }

    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(chunk) if self.code.is_some() => {
                if let Some((_, code)) = self.code.as_mut() {
                    code.push_str(&chunk);
                }
            }
            Event::Text(chunk) if self.picture.is_some() => {
                if let Some((_, alt)) = self.picture.as_mut() {
                    alt.push_str(&chunk);
                }
            }
            Event::Text(chunk) => self.text_with_highlight(&chunk),
            Event::Code(chunk) => {
                let mut marks = self.current_marks();
                marks.push(Mark::Code);
                self.text(&chunk, marks);
            }
            Event::SoftBreak => {
                if let Some((_, code)) = self.code.as_mut() {
                    code.push('\n');
                } else {
                    self.text(" ", self.current_marks());
                }
            }
            Event::HardBreak => {
                if let Some((_, code)) = self.code.as_mut() {
                    code.push('\n');
                } else if self.picture.is_none() {
                    self.inlines.push(Inline::HardBreak);
                }
            }
            Event::Rule => self.push_block(Block::Rule),
            Event::TaskListMarker(checked) => {
                if let Some(Frame::Item { checked: slot, .. }) = self.stack.last_mut() {
                    *slot = Some(checked);
                }
            }
            Event::InlineHtml(html) | Event::Html(html) => self.html(&html),
            _ => {}
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph => {
                self.inlines.clear();
                self.in_highlight = false;
            }
            Tag::Heading { level, .. } => {
                self.inlines.clear();
                self.in_highlight = false;
                self.heading = Some(level as u8);
            }
            Tag::CodeBlock(kind) => {
                self.flush_inlines();
                let language = match kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split_whitespace().next().unwrap_or("").to_owned()
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((language, String::new()));
            }
            Tag::BlockQuote(_) => {
                self.flush_inlines();
                self.stack.push(Frame::Quote(Vec::new()));
            }
            Tag::List(start) => {
                // The runs before a nested list belong to the item around it;
                // closing them here keeps them out of the list's own items.
                self.flush_inlines();
                self.stack.push(Frame::List {
                    ordered: start.is_some(),
                    start: start.map(|n| n as i64).unwrap_or(1),
                    items: Vec::new(),
                });
            }
            Tag::Item => self.stack.push(Frame::Item {
                checked: None,
                blocks: Vec::new(),
            }),
            Tag::Table(_) => {
                self.flush_inlines();
                self.stack.push(Frame::Table {
                    head: Vec::new(),
                    rows: Vec::new(),
                    in_head: true,
                });
            }
            Tag::TableHead => {
                // A table head is a run of cells with no row of its own in the
                // event stream, so one is opened here to collect them.
                if let Some(Frame::Table { in_head, .. }) = self.stack.last_mut() {
                    *in_head = true;
                }
                self.stack.push(Frame::Row(Vec::new()));
            }
            Tag::TableRow => self.stack.push(Frame::Row(Vec::new())),
            Tag::TableCell => self.stack.push(Frame::Cell(Vec::new())),
            Tag::Emphasis => self.marks.push(Mark::Italic),
            Tag::Strong => self.marks.push(Mark::Bold),
            Tag::Strikethrough => self.marks.push(Mark::Strike),
            Tag::Link { dest_url, .. } => {
                // A link to a local `.md` file is how an export points at
                // another page; when it resolves, it becomes a page link
                // rather than a web-style link.
                let dest = dest_url.to_string();
                if let Some(page) = self.resolvers.path.and_then(|resolve| resolve(&dest)) {
                    self.pending_page_link = Some(page);
                } else {
                    self.marks.push(Mark::Link);
                    self.link_dest = Some(dest);
                }
            }
            Tag::Image { dest_url, .. } => {
                self.picture = Some((dest_url.to_string(), String::new()));
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => {
                let content = std::mem::take(&mut self.inlines);
                // The editor's picture is a block of its own, so one written
                // mid-paragraph becomes a block at the same place.
                for block in paragraph_blocks(content) {
                    self.push_block(block);
                }
            }
            TagEnd::Heading(_) => {
                let content = std::mem::take(&mut self.inlines);
                let level = self.heading.take().unwrap_or(1);
                self.push_block(Block::Heading { level, content });
            }
            TagEnd::CodeBlock => {
                if let Some((language, code)) = self.code.take() {
                    // A fenced block ends with a newline that is not content.
                    let code = code.strip_suffix('\n').unwrap_or(&code).to_owned();
                    self.push_block(Block::Code { language, code });
                }
            }
            TagEnd::BlockQuote(_) => {
                let inner = match self.stack.pop() {
                    Some(Frame::Quote(blocks)) => blocks,
                    _ => Vec::new(),
                };
                self.push_block(as_quote(inner));
            }
            TagEnd::List(_) => {
                let (ordered, start, items) = match self.stack.pop() {
                    Some(Frame::List {
                        ordered,
                        start,
                        items,
                    }) => (ordered, start, items),
                    _ => (false, 1, Vec::new()),
                };
                // A task list and a plain list are different nodes in the
                // editor, but CommonMark reads them as one list when they sit
                // next to each other. Split at that boundary so the written
                // page keeps them apart.
                for run in split_by_task(items) {
                    let task = run[0].checked.is_some();
                    self.push_block(Block::List {
                        ordered,
                        start,
                        task,
                        items: run,
                    });
                }
            }
            TagEnd::Item => {
                self.flush_inlines();
                if let Some(Frame::Item { checked, blocks }) = self.stack.pop() {
                    if let Some(Frame::List { items, .. }) = self.stack.last_mut() {
                        items.push(ListItem { checked, blocks });
                    }
                }
            }
            TagEnd::Table => {
                if let Some(Frame::Table { head, rows, .. }) = self.stack.pop() {
                    self.push_block(Block::Table { head, rows });
                }
            }
            TagEnd::TableHead => {
                if let Some(Frame::Row(cells)) = self.stack.pop() {
                    if let Some(Frame::Table { head, .. }) = self.stack.last_mut() {
                        *head = cells;
                    }
                }
                if let Some(Frame::Table { in_head, .. }) = self.stack.last_mut() {
                    *in_head = false;
                }
            }
            TagEnd::TableRow => {
                if let Some(Frame::Row(cells)) = self.stack.pop() {
                    let head =
                        matches!(self.stack.last(), Some(Frame::Table { in_head: true, .. }));
                    if let Some(Frame::Table {
                        head: head_cells,
                        rows,
                        ..
                    }) = self.stack.last_mut()
                    {
                        if head {
                            *head_cells = cells;
                        } else {
                            rows.push(cells);
                        }
                    }
                }
            }
            TagEnd::TableCell => {
                self.flush_inlines();
                if let Some(Frame::Cell(content)) = self.stack.pop() {
                    if let Some(Frame::Row(cells)) = self.stack.last_mut() {
                        cells.push(content);
                    }
                }
            }
            TagEnd::Emphasis => self.pop_mark(Mark::Italic),
            TagEnd::Strong => self.pop_mark(Mark::Bold),
            TagEnd::Strikethrough => self.pop_mark(Mark::Strike),
            TagEnd::Link => {
                if let Some(page) = self.pending_page_link.take() {
                    let label = self.take_last_text();
                    self.inlines.push(Inline::PageLink {
                        page_id: Some(page),
                        label,
                    });
                } else {
                    self.pop_mark(Mark::Link);
                    self.link_dest = None;
                }
            }
            TagEnd::Image => {
                if let Some((src, alt)) = self.picture.take() {
                    let name = file_name(&alt)
                        .or_else(|| file_name(&src))
                        .unwrap_or_else(|| "image".to_owned());
                    // A local picture is read into the page; anything else is
                    // left with the address it was written with.
                    let src = match self.resolvers.image {
                        Some(resolve) => resolve(&src, &name).unwrap_or_default(),
                        None => String::new(),
                    };
                    self.inlines.push(Inline::Picture { src, name });
                }
            }
            _ => {}
        }
    }

    fn pop_mark(&mut self, mark: Mark) {
        if let Some(index) = self.marks.iter().rposition(|existing| *existing == mark) {
            self.marks.remove(index);
        }
    }

    /// The text of the runs a link wrapped, pulled back out so it can become
    /// a page link's label.
    fn take_last_text(&mut self) -> String {
        let mut label = String::new();
        while let Some(Inline::Text { text, .. }) = self.inlines.last() {
            label.insert_str(0, text);
            self.inlines.pop();
        }
        label
    }

    /// A tight list item or a table cell has no paragraph of its own in the
    /// event stream, so the runs collected for it become one.
    fn flush_inlines(&mut self) {
        if self.inlines.is_empty() {
            return;
        }
        let content = std::mem::take(&mut self.inlines);
        self.push_block(Block::Paragraph(content));
    }

    /// `==text==` is not CommonMark, so it arrives as plain text and is split
    /// on its markers here.
    fn text_with_highlight(&mut self, chunk: &str) {
        let mut rest = chunk;
        while let Some(at) = rest.find("==") {
            if at > 0 {
                self.text(&rest[..at], self.current_marks());
            }
            self.in_highlight = !self.in_highlight;
            rest = &rest[at + 2..];
        }
        if !rest.is_empty() {
            self.text(rest, self.current_marks());
        }
    }

    fn current_marks(&self) -> Vec<Mark> {
        let mut marks = self.marks.clone();
        if self.in_highlight {
            marks.push(Mark::Highlight);
        }
        marks
    }

    fn text(&mut self, chunk: &str, marks: Vec<Mark>) {
        if chunk.is_empty() {
            return;
        }
        let target = match self.stack.last_mut() {
            Some(Frame::Cell(content)) => content,
            _ => &mut self.inlines,
        };
        target.push(Inline::Text {
            text: chunk.to_owned(),
            marks: marks
                .iter()
                .copied()
                .filter(|mark| *mark != Mark::Link)
                .collect(),
            link: marks
                .contains(&Mark::Link)
                .then(|| self.link_dest.clone().unwrap_or_default()),
        });
    }

    /// `<u>`/`</u>`, `<mark>`/`</mark>` and the `[[page]]` placeholders arrive
    /// as raw HTML.
    fn html(&mut self, html: &str) {
        match html.trim() {
            "<u>" => self.marks.push(Mark::Underline),
            "</u>" => self.pop_mark(Mark::Underline),
            "<mark>" => self.marks.push(Mark::Highlight),
            "</mark>" => self.pop_mark(Mark::Highlight),
            other => {
                let inner = other
                    .strip_prefix('<')
                    .and_then(|rest| rest.strip_suffix('>'))
                    .unwrap_or("");
                if let Some(index) = inner
                    .strip_prefix(&format!("{MATH_TAG}-inline-"))
                    .and_then(|digits| digits.parse::<usize>().ok())
                {
                    if let Some(Equation::Inline(latex)) = self.maths.get(index) {
                        self.inlines.push(Inline::Math {
                            latex: latex.clone(),
                        });
                    }
                } else if let Some(index) = inner
                    .strip_prefix(&format!("{MATH_TAG}-block-"))
                    .and_then(|digits| digits.parse::<usize>().ok())
                {
                    if let Some(Equation::Block(latex)) = self.maths.get(index).cloned() {
                        self.flush_inlines();
                        self.push_block(Block::DisplayMath { latex });
                    }
                } else if let Some(index) = inner
                    .strip_prefix(LINK_TAG)
                    .and_then(|rest| rest.strip_prefix('-'))
                    .and_then(|digits| digits.parse::<usize>().ok())
                {
                    let (label, page_id) = self
                        .links
                        .get(index)
                        .cloned()
                        .unwrap_or_else(|| (String::new(), None));
                    self.inlines.push(Inline::PageLink { page_id, label });
                } else if let Some(index) = inner
                    .strip_prefix(IMAGE_TAG)
                    .and_then(|rest| rest.strip_prefix('-'))
                    .and_then(|digits| digits.parse::<usize>().ok())
                {
                    let target = self.embeds.get(index).cloned().unwrap_or_default();
                    let name = file_name(&target).unwrap_or_else(|| "image".to_owned());
                    // A local picture is read into the page; one that cannot be
                    // found keeps its name with an empty address.
                    let src = match self.resolvers.image {
                        Some(resolve) => resolve(&target, &name).unwrap_or_default(),
                        None => String::new(),
                    };
                    self.inlines.push(Inline::Picture { src, name });
                }
            }
        }
    }

    fn push_block(&mut self, block: Block) {
        match self.stack.last_mut() {
            Some(Frame::Item { blocks, .. }) => blocks.push(block),
            Some(Frame::Quote(blocks)) => blocks.push(block),
            Some(Frame::Blocks(blocks)) => blocks.push(block),
            // A block inside a table cell is folded into that cell's runs.
            Some(Frame::Cell(content)) => {
                if let Block::Paragraph(inlines) = block {
                    content.extend(inlines);
                }
            }
            _ => {}
        }
    }

    fn finish(mut self) -> Vec<Block> {
        match self.stack.pop() {
            Some(Frame::Blocks(blocks)) => blocks,
            _ => Vec::new(),
        }
    }
}

/// Split a list's items into runs of the same kind, so a task list next to a
/// plain one stays two lists.
fn split_by_task(items: Vec<ListItem>) -> Vec<Vec<ListItem>> {
    let mut runs: Vec<Vec<ListItem>> = Vec::new();
    for item in items {
        match runs.last_mut() {
            Some(run) if (run[0].checked.is_some()) == (item.checked.is_some()) => run.push(item),
            _ => runs.push(vec![item]),
        }
    }
    runs
}

/// Split a paragraph into blocks, giving each picture a block of its own so
/// it can be the editor's block-level image.
fn paragraph_blocks(content: Vec<Inline>) -> Vec<Block> {
    let mut out = Vec::new();
    let mut run: Vec<Inline> = Vec::new();
    for inline in content {
        match inline {
            Inline::Picture { src, name } => {
                if !run.is_empty() {
                    out.push(Block::Paragraph(std::mem::take(&mut run)));
                }
                out.push(Block::Picture { src, name });
            }
            other => run.push(other),
        }
    }
    if !run.is_empty() {
        out.push(Block::Paragraph(run));
    }
    out
}

/// A blockquote that opens with a bold tone was a callout when it was written.
fn as_quote(mut inner: Vec<Block>) -> Block {
    const TONES: [&str; 3] = ["NOTE", "IDEA", "WARNING"];
    let tone = match inner.first() {
        Some(Block::Paragraph(content)) => match content.as_slice() {
            [Inline::Text { text, marks, .. }] if marks.contains(&Mark::Bold) => {
                let tone = text.trim();
                TONES.contains(&tone).then(|| tone.to_lowercase())
            }
            _ => None,
        },
        _ => None,
    };
    if let Some(tone) = tone {
        inner.remove(0);
        Block::Callout {
            tone,
            content: inner,
        }
    } else {
        Block::Quote(inner)
    }
}

fn file_name(text: &str) -> Option<String> {
    let name = text.rsplit('/').next().unwrap_or(text).trim();
    (!name.is_empty()).then(|| name.to_owned())
}

// --- A block tree as Yjs ----------------------------------------------

/// Write the parsed blocks into a document's fragment.
fn write_blocks(doc: &Doc, blocks: &[Block]) {
    let fragment = doc.get_or_insert_xml_fragment(FRAGMENT);
    let mut txn = doc.transact_mut();
    for block in blocks {
        write_block(&fragment, &mut txn, block);
    }
}

fn write_block<P: XmlFragment>(parent: &P, txn: &mut yrs::TransactionMut, block: &Block) {
    match block {
        Block::Paragraph(content) => {
            let paragraph = parent.push_back(txn, XmlElementPrelim::empty("paragraph"));
            write_inline(&paragraph, txn, content);
        }
        Block::Heading { level, content } => {
            let heading = parent.push_back(txn, XmlElementPrelim::empty("heading"));
            heading.insert_attribute(txn, "level", *level as i64);
            write_inline(&heading, txn, content);
        }
        Block::Code { language, code } => {
            let element = parent.push_back(txn, XmlElementPrelim::empty("codeBlock"));
            element.insert_attribute(txn, "language", language.clone());
            if !code.is_empty() {
                element.push_back(txn, XmlTextPrelim::new(code.clone()));
            }
        }
        Block::Rule => {
            parent.push_back(txn, XmlElementPrelim::empty("horizontalRule"));
        }
        Block::Quote(inner) => {
            let element = parent.push_back(txn, XmlElementPrelim::empty("blockquote"));
            for child in inner {
                write_block(&element, txn, child);
            }
        }
        Block::Callout { tone, content } => {
            let element = parent.push_back(txn, XmlElementPrelim::empty("callout"));
            element.insert_attribute(txn, "tone", tone.clone());
            for child in content {
                write_block(&element, txn, child);
            }
        }
        Block::List {
            ordered,
            start,
            task,
            items,
        } => {
            let tag = if *task {
                "taskList"
            } else if *ordered {
                "orderedList"
            } else {
                "bulletList"
            };
            let element = parent.push_back(txn, XmlElementPrelim::empty(tag));
            if *ordered && *start != 1 {
                element.insert_attribute(txn, "start", *start);
            }
            for item in items {
                let item_tag = if *task { "taskItem" } else { "listItem" };
                let item_element = element.push_back(txn, XmlElementPrelim::empty(item_tag));
                if *task {
                    item_element.insert_attribute(txn, "checked", item.checked.unwrap_or(false));
                }
                // The editor requires at least one block in an item.
                let blocks = if item.blocks.is_empty() {
                    vec![Block::Paragraph(Vec::new())]
                } else {
                    item.blocks.clone()
                };
                for child in &blocks {
                    write_block(&item_element, txn, child);
                }
            }
        }
        Block::Table { head, rows } => {
            let element = parent.push_back(txn, XmlElementPrelim::empty("table"));
            if !head.is_empty() {
                write_row(&element, txn, head, "tableHeader");
            }
            if rows.is_empty() {
                // A table with a head but no body is still a table the editor
                // can open: give it one empty row.
                write_row(&element, txn, &[Vec::new()], "tableCell");
            }
            for row in rows {
                write_row(&element, txn, row, "tableCell");
            }
        }
        Block::Picture { src, name } => {
            let element = parent.push_back(txn, XmlElementPrelim::empty("image"));
            element.insert_attribute(txn, "src", src.clone());
            element.insert_attribute(txn, "name", name.clone());
        }
        Block::DisplayMath { latex } => {
            let element = parent.push_back(txn, XmlElementPrelim::empty("mathBlock"));
            element.insert_attribute(txn, "latex", latex.clone());
        }
    }
}

fn write_row(
    table: &yrs::XmlElementRef,
    txn: &mut yrs::TransactionMut,
    cells: &[Vec<Inline>],
    tag: &str,
) {
    let row = table.push_back(txn, XmlElementPrelim::empty("tableRow"));
    for cell in cells {
        let element = row.push_back(txn, XmlElementPrelim::empty(tag));
        let paragraph = element.push_back(txn, XmlElementPrelim::empty("paragraph"));
        write_inline(&paragraph, txn, cell);
    }
}

/// Write inline runs as the editor's text nodes, with their marks.
fn write_inline(parent: &yrs::XmlElementRef, txn: &mut yrs::TransactionMut, content: &[Inline]) {
    for inline in content {
        match inline {
            Inline::Text { text, marks, link } => {
                if text.is_empty() {
                    continue;
                }
                let attrs = marks_as_attrs(marks, link.as_deref(), txn);
                if attrs.is_empty() {
                    parent.push_back(txn, XmlTextPrelim::new(text.clone()));
                } else {
                    // A text node with marks is written through its delta, the
                    // same shape y-prosemirror reads back.
                    let text_ref = parent.push_back(txn, XmlTextPrelim::new(""));
                    text_ref.insert_with_attributes(txn, 0, text, attrs);
                }
            }
            Inline::HardBreak => {
                parent.push_back(txn, XmlElementPrelim::empty("hardBreak"));
            }
            Inline::PageLink { page_id, label } => {
                let element = parent.push_back(txn, XmlElementPrelim::empty("pageLink"));
                element.insert_attribute(
                    txn,
                    "pageId",
                    page_id.map(|id| id.to_string()).unwrap_or_default(),
                );
                element.insert_attribute(txn, "label", label.clone());
            }
            Inline::Picture { src, name } => {
                let element = parent.push_back(txn, XmlElementPrelim::empty("image"));
                element.insert_attribute(txn, "src", src.clone());
                element.insert_attribute(txn, "name", name.clone());
            }
            Inline::Math { latex } => {
                let element = parent.push_back(txn, XmlElementPrelim::empty("mathInline"));
                element.insert_attribute(txn, "latex", latex.clone());
            }
        }
    }
}

/// The marks of a run, as the attribute map y-prosemirror stores on its text:
/// one entry per mark, holding that mark's own attributes.
fn marks_as_attrs(
    marks: &[Mark],
    link: Option<&str>,
    _txn: &mut yrs::TransactionMut,
) -> yrs::types::Attrs {
    let mut attrs = yrs::types::Attrs::new();
    for mark in marks {
        attrs.insert(mark.name().into(), Any::Map(Default::default()));
    }
    if let Some(href) = link {
        let mut map: std::collections::HashMap<String, Any> = Default::default();
        map.insert("href".to_owned(), Any::from(href.to_owned()));
        attrs.insert("link".into(), Any::Map(std::sync::Arc::new(map)));
    }
    attrs
}
