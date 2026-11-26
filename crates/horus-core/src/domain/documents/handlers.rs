//! What Horus knows how to do with each kind of file.
//!
//! A document's kind is decided by its name when it is imported, and nothing
//! else in the module branches on a file extension. Adding a new kind is one
//! entry in [`HANDLERS`]; the store, the previews, the door and the UI all read
//! the handler's declaration instead of keeping their own list.
//!
//! The store itself is editor-agnostic: it reads and writes bytes and versions.
//! "Editing mode" is a handler declaration (`opens_externally` today), so a
//! future Horus editor can be added without touching the encrypted store.

use serde::Serialize;

/// How a preview is built from the decrypted bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewKind {
    /// Rendered by pdf.js in the webview.
    Pdf,
    /// Sanitised HTML built in Rust.
    Html,
    /// A read-only table of rows and columns.
    Table,
    /// The picture itself.
    Image,
    /// The Markdown rendered and edited in Horus.
    Markdown,
    /// Nothing in Horus; open it in an editor.
    None,
}

impl PreviewKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PreviewKind::Pdf => "pdf",
            PreviewKind::Html => "html",
            PreviewKind::Table => "table",
            PreviewKind::Image => "image",
            PreviewKind::Markdown => "markdown",
            PreviewKind::None => "none",
        }
    }
}

/// Everything the rest of Horus needs to know about one kind of file.
pub struct Handler {
    /// The stored kind, e.g. `pdf` or `docx`.
    pub kind: &'static str,
    pub mime: &'static str,
    /// Lower-case extensions without the dot.
    pub extensions: &'static [&'static str],
    pub preview: PreviewKind,
    /// Whether plain text can be extracted for search.
    pub extracts_text: bool,
    /// Whether it can be handed to an external editor and saved back.
    pub opens_externally: bool,
}

impl Handler {
    /// Whether this handler previews from the decrypted bytes at all.
    pub fn has_preview(&self) -> bool {
        self.preview != PreviewKind::None
    }
}

/// One handler per extension Horus recognises, plus the catch-all. Image
/// extensions share the kind `image` but keep their own MIME type.
pub const HANDLERS: &[Handler] = &[
    Handler {
        kind: "pdf",
        mime: "application/pdf",
        extensions: &["pdf"],
        preview: PreviewKind::Pdf,
        extracts_text: true,
        opens_externally: true,
    },
    Handler {
        kind: "docx",
        mime: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        extensions: &["docx"],
        preview: PreviewKind::Html,
        extracts_text: true,
        opens_externally: true,
    },
    Handler {
        kind: "odt",
        mime: "application/vnd.oasis.opendocument.text",
        extensions: &["odt"],
        preview: PreviewKind::Html,
        extracts_text: true,
        opens_externally: true,
    },
    Handler {
        kind: "xlsx",
        mime: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        extensions: &["xlsx"],
        preview: PreviewKind::Table,
        extracts_text: true,
        opens_externally: true,
    },
    Handler {
        kind: "ods",
        mime: "application/vnd.oasis.opendocument.spreadsheet",
        extensions: &["ods"],
        preview: PreviewKind::Table,
        extracts_text: true,
        opens_externally: true,
    },
    Handler {
        kind: "pptx",
        mime: "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        extensions: &["pptx"],
        preview: PreviewKind::None,
        extracts_text: true,
        opens_externally: true,
    },
    Handler {
        kind: "odp",
        mime: "application/vnd.oasis.opendocument.presentation",
        extensions: &["odp"],
        preview: PreviewKind::None,
        extracts_text: true,
        opens_externally: true,
    },
    Handler {
        kind: "markdown",
        mime: "text/markdown",
        extensions: &["md", "markdown"],
        preview: PreviewKind::Markdown,
        extracts_text: true,
        opens_externally: true,
    },
    Handler {
        kind: "image",
        mime: "image/png",
        extensions: &["png"],
        preview: PreviewKind::Image,
        extracts_text: false,
        opens_externally: true,
    },
    Handler {
        kind: "image",
        mime: "image/jpeg",
        extensions: &["jpg", "jpeg"],
        preview: PreviewKind::Image,
        extracts_text: false,
        opens_externally: true,
    },
    Handler {
        kind: "image",
        mime: "image/gif",
        extensions: &["gif"],
        preview: PreviewKind::Image,
        extracts_text: false,
        opens_externally: true,
    },
    Handler {
        kind: "image",
        mime: "image/webp",
        extensions: &["webp"],
        preview: PreviewKind::Image,
        extracts_text: false,
        opens_externally: true,
    },
    Handler {
        kind: "other",
        mime: "application/octet-stream",
        extensions: &[],
        preview: PreviewKind::None,
        extracts_text: false,
        opens_externally: true,
    },
];

/// The handler for a file name, by its extension. Unknown files are `other`:
/// stored, exported and opened in an editor, with no preview and no text.
pub fn detect(name: &str) -> &'static Handler {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    if !extension.is_empty() {
        if let Some(handler) = HANDLERS
            .iter()
            .find(|handler| handler.extensions.contains(&extension.as_str()))
        {
            return handler;
        }
    }
    &HANDLERS[HANDLERS.len() - 1]
}

/// The handler that stored a document of `kind`. The first entry for a kind is
/// the canonical one (an image's MIME comes from its name, not from here).
pub fn for_kind(kind: &str) -> &'static Handler {
    HANDLERS
        .iter()
        .find(|handler| handler.kind == kind)
        .unwrap_or(&HANDLERS[HANDLERS.len() - 1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_decide_the_handler_and_nothing_else_does() {
        assert_eq!(detect("Notes.PDF").kind, "pdf");
        assert_eq!(detect("thesis.docx").kind, "docx");
        assert_eq!(detect("budget.xlsx").kind, "xlsx");
        assert_eq!(detect("holiday.jpeg").kind, "image");
        assert_eq!(detect("holiday.jpeg").mime, "image/jpeg");
        assert_eq!(detect("slides.pptx").preview, PreviewKind::None);
        assert!(detect("slides.pptx").extracts_text);
        assert_eq!(detect("Notes.MD").kind, "markdown");
        assert_eq!(detect("readme.markdown").kind, "markdown");
        assert_eq!(for_kind("markdown").preview, PreviewKind::Markdown);
        assert_eq!(detect("archive.tar.gz").kind, "other");
        assert_eq!(detect("no-extension").kind, "other");
        assert_eq!(detect("").kind, "other");
    }

    #[test]
    fn every_kind_is_declared_once_and_other_is_the_fallback() {
        let kinds: std::collections::BTreeSet<&str> =
            HANDLERS.iter().map(|handler| handler.kind).collect();
        assert_eq!(
            kinds,
            std::collections::BTreeSet::from([
                "docx", "image", "markdown", "ods", "odt", "odp", "other", "pdf", "pptx", "xlsx"
            ])
        );
        assert_eq!(for_kind("pdf").preview, PreviewKind::Pdf);
        assert_eq!(for_kind("nonsense").kind, "other");
        // Adding a kind means adding one handler: the store, previews and door
        // all read these declarations.
        for handler in HANDLERS {
            assert!(!handler.mime.is_empty());
            assert!(handler.opens_externally || !handler.extracts_text);
        }
    }
}
