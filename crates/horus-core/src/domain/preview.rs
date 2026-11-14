//! Reading one file of a project for the preview pane: text and pictures.
//!
//! The webview never sends a filesystem path: it sends a path relative to the
//! project, which is resolved inside the stored project folder and checked
//! with `canonicalize` + `starts_with`, the same way as `project_path`.

use std::io::Read;
use std::path::{Component, Path, PathBuf};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::Serialize;

use crate::projects::SKIPPED_DIRS;
use crate::{Error, Result};

/// How much of a text file the preview shows.
pub const MAX_TEXT_BYTES: u64 = 256 * 1024;
/// How much of the start is checked for a NUL byte.
const BINARY_SNIFF_BYTES: usize = 8 * 1024;
/// The largest picture the preview will carry into the webview.
pub const MAX_IMAGE_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TextPreview {
    /// At most [`MAX_TEXT_BYTES`], as UTF-8 with invalid bytes replaced.
    pub text: String,
    /// True when the file was longer than what is returned.
    pub truncated: bool,
    /// True for a binary file; `text` is then empty.
    pub binary: bool,
    /// Full size of the file in bytes.
    pub size: u64,
}

/// Whether a relative path is one the summary walk would show: no hidden
/// entry, and no skipped folder unless it is the last component.
fn is_visible(rel: &Path) -> bool {
    let components: Vec<_> = rel.components().collect();
    if components.is_empty() {
        return false;
    }
    for (index, component) in components.iter().enumerate() {
        let Component::Normal(name) = component else {
            return false;
        };
        let Some(name) = name.to_str() else {
            return false;
        };
        if name.starts_with('.') {
            return false;
        }
        if index + 1 < components.len() && SKIPPED_DIRS.contains(&name) {
            return false;
        }
    }
    true
}

/// Resolve `rel_path` inside `root`. Refuses folders, anything outside the
/// folder (including through a symlink), and anything the summary walk skips:
/// hidden entries and dependency/build folders. The rule is applied again to
/// the resolved path, so an in-project symlink cannot reach `.env` or
/// `node_modules`.
fn resolve_file(root: &Path, rel_path: &str) -> Result<PathBuf> {
    let invalid = || Error::InvalidInput("no such file in this project".into());
    if !is_visible(Path::new(rel_path)) {
        return Err(invalid());
    }
    let root = root.canonicalize().map_err(|_| invalid())?;
    let path = root
        .join(rel_path)
        .canonicalize()
        .ok()
        .filter(|path| path.starts_with(&root) && path.is_file())
        .ok_or_else(invalid)?;
    let rel = path.strip_prefix(&root).map_err(|_| invalid())?;
    if !is_visible(rel) || crate::projects::is_gitignored(&root, &path) {
        return Err(invalid());
    }
    Ok(path)
}

/// Read at most [`MAX_TEXT_BYTES`] of a text file. A binary file (a NUL byte
/// in the first [`BINARY_SNIFF_BYTES`]) comes back flagged, with no text.
pub fn read_text(root: &Path, rel_path: &str) -> Result<TextPreview> {
    let path = resolve_file(root, rel_path)?;
    let size = std::fs::metadata(&path)?.len();
    let mut buf = Vec::new();
    std::fs::File::open(&path)?
        .take(MAX_TEXT_BYTES)
        .read_to_end(&mut buf)?;
    if buf[..buf.len().min(BINARY_SNIFF_BYTES)].contains(&0) {
        return Ok(TextPreview {
            text: String::new(),
            truncated: false,
            binary: true,
            size,
        });
    }
    Ok(TextPreview {
        text: String::from_utf8_lossy(&buf).into_owned(),
        truncated: size > buf.len() as u64,
        binary: false,
        size,
    })
}

/// Read a picture as a `data:` URL. Only PNG, JPEG, GIF and WebP are accepted,
/// judged by their magic bytes; SVG is refused because it can carry script.
pub fn read_image(root: &Path, rel_path: &str) -> Result<String> {
    let path = resolve_file(root, rel_path)?;
    let size = std::fs::metadata(&path)?.len();
    if size > MAX_IMAGE_BYTES {
        return Err(Error::InvalidInput(
            "that picture is too large to preview".into(),
        ));
    }
    let bytes = std::fs::read(&path)?;
    let mime = image_mime(&bytes)
        .ok_or_else(|| Error::InvalidInput("that file is not a picture".into()))?;
    Ok(format!("data:{mime};base64,{}", B64.encode(&bytes)))
}

/// The picture type from its magic bytes, so a renamed file is not trusted.
pub fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn project() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        (dir, root)
    }

    #[test]
    fn reads_text_and_reports_truncation() {
        let (_dir, root) = project();
        fs::write(root.join("main.rs"), "fn main() {}\n").unwrap();
        let preview = read_text(&root, "main.rs").unwrap();
        assert_eq!(preview.text, "fn main() {}\n");
        assert!(!preview.truncated);
        assert!(!preview.binary);
        assert_eq!(preview.size, 13);

        let big = "x".repeat(MAX_TEXT_BYTES as usize + 10);
        fs::write(root.join("big.txt"), &big).unwrap();
        let preview = read_text(&root, "big.txt").unwrap();
        assert_eq!(preview.text.len(), MAX_TEXT_BYTES as usize);
        assert!(preview.truncated);
        assert_eq!(preview.size, big.len() as u64);
    }

    #[test]
    fn flags_binary_files() {
        let (_dir, root) = project();
        fs::write(root.join("blob.bin"), b"start\0rest").unwrap();
        let preview = read_text(&root, "blob.bin").unwrap();
        assert!(preview.binary);
        assert_eq!(preview.text, "");
        assert_eq!(preview.size, 10);
    }

    #[test]
    fn refuses_escapes_skipped_entries_and_folders() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        fs::create_dir_all(project.join("src")).unwrap();
        fs::create_dir_all(project.join("node_modules/pkg")).unwrap();
        fs::create_dir_all(project.join(".git")).unwrap();
        fs::write(project.join("src/main.rs"), "x").unwrap();
        fs::write(project.join(".env"), "SECRET=1").unwrap();
        fs::write(project.join("node_modules/pkg/index.js"), "x").unwrap();
        fs::write(project.join(".git/config"), "x").unwrap();
        fs::write(dir.path().join("outside.txt"), "x").unwrap();
        let root = project.canonicalize().unwrap();

        assert!(read_text(&root, "src/main.rs").is_ok());
        for bad in [
            "../outside.txt",
            "/etc/passwd",
            ".env",
            ".git/config",
            "node_modules/pkg/index.js",
            "src",
            "",
        ] {
            assert!(read_text(&root, bad).is_err(), "{bad} should be refused");
        }

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path().join("outside.txt"), root.join("link.txt"))
                .unwrap();
            assert!(read_text(&root, "link.txt").is_err(), "a symlink escape");

            // In-project links still cannot reach what the walk hides.
            std::os::unix::fs::symlink(root.join(".env"), root.join("notes.txt")).unwrap();
            assert!(
                read_text(&root, "notes.txt").is_err(),
                "a symlink to a hidden file"
            );
            std::os::unix::fs::symlink(
                root.join("node_modules/pkg/index.js"),
                root.join("docs.txt"),
            )
            .unwrap();
            assert!(
                read_text(&root, "docs.txt").is_err(),
                "a symlink into a skipped folder"
            );
        }
    }

    #[test]
    fn refuses_what_the_project_gitignores() {
        let (_dir, root) = project();
        fs::write(root.join(".gitignore"), "out/\n*.log\n").unwrap();
        fs::create_dir_all(root.join("out")).unwrap();
        fs::write(root.join("out/generated.rs"), "x").unwrap();
        fs::write(root.join("trace.log"), "x").unwrap();
        fs::write(root.join("src.rs"), "ok").unwrap();

        assert!(read_text(&root, "src.rs").is_ok());
        for bad in ["out/generated.rs", "trace.log"] {
            assert!(read_text(&root, bad).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn only_real_pictures_are_returned() {
        let (_dir, root) = project();
        let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];
        fs::write(root.join("pixel.png"), png).unwrap();
        let url = read_image(&root, "pixel.png").unwrap();
        assert!(url.starts_with("data:image/png;base64,"), "{url}");

        // The bytes decide, not the name.
        fs::write(root.join("fake.png"), "<svg></svg>").unwrap();
        assert!(read_image(&root, "fake.png").is_err());
        // SVG is refused even with its real bytes.
        fs::write(
            root.join("vector.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#,
        )
        .unwrap();
        assert!(read_image(&root, "vector.svg").is_err());

        let mut big = vec![0u8; MAX_IMAGE_BYTES as usize + 1];
        big[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        fs::write(root.join("big.png"), &big).unwrap();
        assert!(read_image(&root, "big.png").is_err());
    }

    #[test]
    fn judges_pictures_by_their_magic_bytes() {
        assert_eq!(image_mime(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
        assert_eq!(image_mime(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(image_mime(b"GIF89a...."), Some("image/gif"));
        assert_eq!(image_mime(b"RIFF\0\0\0\0WEBP"), Some("image/webp"));
        assert_eq!(image_mime(b"RIFF\0\0\0\0WAVE"), None);
        assert_eq!(image_mime(b""), None);
    }
}
