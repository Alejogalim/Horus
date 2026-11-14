//! Markdown out of a vault and back in.
//!
//! Export writes a page tree, or every page, as a folder of Markdown files
//! with their pictures, using the Rust converter ([`super::markdown`]). The
//! layout mirrors the page tree:
//!
//! - a page with subpages becomes a folder holding `index.md`;
//! - a page without subpages becomes `Title.md`;
//! - pictures go to `assets/` at the root, referenced by a path relative to
//!   the page that shows them;
//! - `[[Page links]]` become relative Markdown links to the exported files;
//! - pages in the trash are left out.
//!
//! Import turns a folder of Markdown into pages under one new "Imported
//! <date>" page: every file becomes a page, every folder a parent page, and
//! `[[links]]` are resolved by title and then by file name once all pages
//! exist. Pictures named by a local path are read into the page itself (the
//! same place the editor keeps them), so nothing is left pointing outside the
//! vault. YAML front matter is dropped.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::markdown::{self, ImageResolver, MarkdownOptions, Resolvers};
use super::{PageSummary, Workspace};
use crate::{Error, Result};

/// The most pages one import will create, so a wrong folder cannot fill the
/// vault by accident.
pub const MAX_IMPORT_PAGES: usize = 5000;
/// The largest picture carried into a page during an import, matching the
/// editor's own limit.
pub const MAX_IMPORT_IMAGE_BYTES: u64 = 1_500_000;
/// The folder the exported pictures live in, under the export root.
pub const ASSETS_DIR: &str = "assets";
/// What a page with subpages is called inside its own folder.
pub const INDEX_FILE: &str = "index.md";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExportSummary {
    /// Pages written, not counting the trash.
    pub pages: usize,
    /// Pictures written to `assets/`.
    pub pictures: usize,
    /// Files and folders that could not be written.
    pub skipped: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportSummary {
    /// The new page everything was imported under.
    pub root_page_id: Uuid,
    /// Pages created, the root page included.
    pub pages: usize,
    /// `[[links]]` matched to a page.
    pub links_resolved: usize,
    /// `[[links]]` left pointing at a page that does not exist.
    pub links_unresolved: usize,
    /// Local pictures read into the pages.
    pub pictures: usize,
    /// Files and folders that could not be read.
    pub skipped: usize,
}

/// One page in export order, with where it goes.
struct ExportPage {
    id: Uuid,
    title: String,
    /// Directory of the page file, relative to the export root.
    dir: String,
    /// File name, relative to `dir`.
    file: String,
}

impl ExportPage {
    /// The path of the page file, relative to the export root, `/` separated.
    fn path(&self) -> String {
        if self.dir.is_empty() {
            self.file.clone()
        } else {
            format!("{}/{}", self.dir, self.file)
        }
    }
}

impl Workspace {
    /// Write a page tree, or every page, under `root` as Markdown.
    ///
    /// TODO(1D): collections get a CSV next to the pages, once the
    /// `collections` tables exist. It belongs beside `layout_export`, writing
    /// one `Collection.csv` per collection, and counted in `ExportSummary`.
    pub fn export_markdown(&self, root: &Path, only: Option<Uuid>) -> Result<ExportSummary> {
        let pages = self.list_pages()?;
        if let Some(page_id) = only {
            if !pages.iter().any(|page| page.id == page_id) {
                return Err(Error::PageNotFound(page_id));
            }
        }
        let selected: Vec<&PageSummary> = match only {
            Some(page_id) => {
                let inside = descendants_of(&pages, page_id);
                pages
                    .iter()
                    .filter(|page| inside.contains(&page.id))
                    .collect()
            }
            None => pages.iter().collect(),
        };

        let mut layout = layout_export(&pages, &selected);
        // A name is used once per folder; later pages get a number.
        dedupe_paths(&mut layout);

        let titles: HashMap<Uuid, String> = pages
            .iter()
            .map(|page| {
                (
                    page.id,
                    if page.title.trim().is_empty() {
                        "Untitled".to_owned()
                    } else {
                        page.title.clone()
                    },
                )
            })
            .collect();
        let by_id: BTreeMap<Uuid, &ExportPage> =
            layout.iter().map(|entry| (entry.id, entry)).collect();

        let writer = PictureWriter::new(root);
        let mut summary = ExportSummary {
            pages: 0,
            pictures: 0,
            skipped: 0,
        };

        for entry in &layout {
            let loaded = match self.load_page(entry.id) {
                Ok(loaded) => loaded,
                Err(_) => {
                    summary.skipped += 1;
                    continue;
                }
            };
            let dir = entry.dir.clone();
            let page_path = entry.path();
            // A page link becomes a path from this page's folder to the
            // target's file.
            let link = |target: Uuid| -> Option<String> {
                let other = by_id.get(&target)?;
                // A Markdown destination cannot hold a space, so the path is
                // percent-encoded; readers (and Obsidian) decode it again.
                Some(encode_path(&relative_path(&dir, &other.path())))
            };
            let image = |src: &str, name: &str| writer.reference(&dir, src, name);
            let options = MarkdownOptions {
                titles: Some(&|id| titles.get(&id).cloned()),
                page_link: Some(&link),
                image_src: Some(&image),
            };
            let markdown = match markdown::page_markdown(&entry.title, &loaded.state, &options) {
                Ok(markdown) => markdown,
                Err(_) => {
                    summary.skipped += 1;
                    continue;
                }
            };
            let path = root.join(&entry.dir).join(&entry.file);
            if write_file(&path, markdown.as_bytes()).is_err() {
                summary.skipped += 1;
                continue;
            }
            summary.pages += 1;
            let _ = page_path;
        }

        summary.pictures = writer.pictures.get();
        summary.skipped += writer.skipped.get();
        Ok(summary)
    }

    /// Turn a folder of Markdown into pages under one new page.
    pub fn import_markdown(&mut self, folder: &Path) -> Result<ImportSummary> {
        let entries = scan_folder(folder)?;
        if entries.files.len() > MAX_IMPORT_PAGES {
            return Err(Error::InvalidInput(format!(
                "that folder has more than {MAX_IMPORT_PAGES} pages"
            )));
        }

        let root_title = import_root_title();
        let root_page = self.create_page(&root_title, None, None)?;

        // Every folder becomes a page, then every file, so links can be
        // resolved once both exist.
        let mut summary_folders = 0usize;
        let mut folders: HashMap<String, Uuid> = HashMap::new();
        folders.insert(String::new(), root_page.id);
        for dir in &entries.folders {
            let parent = parent_of(dir);
            let parent_id = folders.get(&parent).copied().unwrap_or(root_page.id);
            let title = last_name(dir);
            let page = self.create_page(&title, None, Some(parent_id))?;
            folders.insert(dir.clone(), page.id);
            summary_folders += 1;
        }

        let mut files: Vec<(String, Uuid, String)> = Vec::new();
        let mut summary = ImportSummary {
            root_page_id: root_page.id,
            pages: 1 + summary_folders,
            links_resolved: 0,
            links_unresolved: 0,
            pictures: 0,
            skipped: 0,
        };
        for file in &entries.files {
            let parent = parent_of(file);
            let parent_id = folders.get(&parent).copied().unwrap_or(root_page.id);
            let title = file_title(file);
            // `index.md` is the page its folder already made, so it fills that
            // page's body instead of becoming a page of its own. This is the
            // shape an export writes, so a folder exported and imported again
            // keeps its pages.
            if is_index(file) {
                if let Some(id) = folders.get(&parent).copied() {
                    if parent_id != root_page.id || parent.is_empty() {
                        files.push((file.clone(), id, title));
                        continue;
                    }
                }
            }
            match self.create_page(&title, None, Some(parent_id)) {
                Ok(page) => {
                    summary.pages += 1;
                    files.push((file.clone(), page.id, title));
                }
                Err(_) => summary.skipped += 1,
            }
        }

        // Resolve a link by page title first, then by the file's own name, so
        // both `[[Chemistry IA]]` and `[[chemistry-ia]]` find the page.
        let mut by_title: HashMap<String, Uuid> = HashMap::new();
        for (_, id, title) in &files {
            by_title.entry(normalise_key(title)).or_insert(*id);
        }
        for (path, id, title) in &files {
            // An `index.md` is named after its folder, not after itself, so a
            // link to the folder's page finds it.
            if is_index(path) {
                by_title.entry(normalise_key(title)).or_insert(*id);
                continue;
            }
            let stem = Path::new(path)
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default();
            by_title.entry(normalise_key(&stem)).or_insert(*id);
        }

        // The same lookup by path, for a link written as a file reference.
        let mut by_file: HashMap<String, Uuid> = HashMap::new();
        for (path, id, _) in &files {
            if let Some(normalised) = normalise_rel(path) {
                by_file.entry(normalised).or_insert(*id);
            }
        }

        let folder_owned = folder.to_path_buf();
        for (path, id, _) in &files {
            let Some(source) = read_text(&folder_owned.join(path)) else {
                summary.skipped += 1;
                continue;
            };
            let body = strip_front_matter(&source);
            let base = Path::new(path)
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default();
            let resolved = Cell::new(0usize);
            let unresolved = Cell::new(0usize);
            let resolve = |label: &str| -> Option<Uuid> {
                match by_title.get(&normalise_key(label)) {
                    Some(found) => {
                        resolved.set(resolved.get() + 1);
                        Some(*found)
                    }
                    None => {
                        unresolved.set(unresolved.get() + 1);
                        None
                    }
                }
            };
            // A relative link to another `.md` file (as an export writes) is
            // resolved by the file it names, including `index.md`.
            let resolve_path = |dest: &str| -> Option<Uuid> {
                let target = decode_path(dest);
                let joined = if base.as_os_str().is_empty() {
                    target
                } else {
                    format!("{}/{}", base.to_string_lossy(), target)
                };
                let found = normalise_rel(&joined).and_then(|path| by_file.get(&path).copied());
                match found {
                    Some(id) => {
                        resolved.set(resolved.get() + 1);
                        Some(id)
                    }
                    None => {
                        unresolved.set(unresolved.get() + 1);
                        None
                    }
                }
            };
            let pictures = Cell::new(0usize);
            let read_image = |src: &str, name: &str| -> Option<String> {
                let data = read_local_image(&folder_owned.join(&base), src, name)?;
                pictures.set(pictures.get() + 1);
                Some(data)
            };
            let resolvers = Resolvers {
                link: Some(&resolve),
                path: Some(&resolve_path),
                image: Some(&read_image as ImageResolver),
            };
            let state = markdown::markdown_to_page_with(&body, &resolvers)?;
            if self.append_update(*id, &state).is_err() {
                summary.skipped += 1;
                continue;
            }
            summary.links_resolved += resolved.get();
            summary.links_unresolved += unresolved.get();
            summary.pictures += pictures.get();
        }

        Ok(summary)
    }
}

/// The folder a transfer may write into, resolved and checked.
pub fn checked_root(root: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(root)?;
    root.canonicalize().map_err(Error::from)
}

fn import_root_title() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("Imported {}", civil_date(now as i64))
}

/// `YYYY-MM-DD` from a Unix time, so the page name needs no locale.
fn civil_date(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    // Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

/// A page and everything inside it.
fn descendants_of(pages: &[PageSummary], root: Uuid) -> std::collections::HashSet<Uuid> {
    let mut found = std::collections::HashSet::from([root]);
    let mut grew = true;
    while grew {
        grew = false;
        for page in pages {
            if let Some(parent) = page.parent_id {
                if found.contains(&parent) && found.insert(page.id) {
                    grew = true;
                }
            }
        }
    }
    found
}

/// Where each exported page goes: a folder per page with subpages, a file per
/// page without.
fn layout_export(pages: &[PageSummary], selected: &[&PageSummary]) -> Vec<ExportPage> {
    let live: std::collections::HashSet<Uuid> = pages.iter().map(|page| page.id).collect();
    let chosen: std::collections::HashSet<Uuid> = selected.iter().map(|page| page.id).collect();
    // A page has subpages when a selected page sits inside it.
    let mut has_children: std::collections::HashSet<Uuid> = std::collections::HashSet::new();
    for page in selected {
        if let Some(parent) = page.parent_id {
            if chosen.contains(&parent) {
                has_children.insert(parent);
            }
        }
    }

    // Depth-first from the top level, so a parent's folder exists first.
    let mut children: HashMap<Option<Uuid>, Vec<&PageSummary>> = HashMap::new();
    for page in selected {
        let parent = page
            .parent_id
            .filter(|parent| chosen.contains(parent) && live.contains(parent));
        children.entry(parent).or_default().push(page);
    }

    let mut out = Vec::new();
    // Depth-first, so a parent's folder is known before its children's.
    let mut stack: Vec<(Option<Uuid>, String)> = vec![(None, String::new())];
    while let Some((parent, dir)) = stack.pop() {
        let Some(list) = children.get(&parent) else {
            continue;
        };
        // Reversed, so children keep the order the pages were listed in.
        let mut nested: Vec<(Option<Uuid>, String)> = Vec::new();
        for page in list {
            let name = safe_name(if page.title.trim().is_empty() {
                "Untitled"
            } else {
                &page.title
            });
            if has_children.contains(&page.id) {
                let sub = if dir.is_empty() {
                    name.clone()
                } else {
                    format!("{dir}/{name}")
                };
                out.push(ExportPage {
                    id: page.id,
                    title: page.title.clone(),
                    dir: sub.clone(),
                    file: INDEX_FILE.to_owned(),
                });
                nested.push((Some(page.id), sub));
            } else {
                out.push(ExportPage {
                    id: page.id,
                    title: page.title.clone(),
                    dir: dir.clone(),
                    file: format!("{name}.md"),
                });
            }
        }
        for item in nested.into_iter().rev() {
            stack.push(item);
        }
    }
    out
}

/// Make each file name unique within its folder, keeping the order stable.
fn dedupe_paths(pages: &mut [ExportPage]) {
    let mut used: std::collections::HashSet<String> = std::collections::HashSet::new();
    for page in pages.iter_mut() {
        let mut candidate = page.path();
        let mut n = 2;
        while !used.insert(candidate.to_lowercase()) {
            let stem = page.file.strip_suffix(".md").unwrap_or(&page.file);
            page.file = format!("{stem} {n}.md");
            candidate = page.path();
            n += 1;
        }
    }
}

/// A file or folder name that is safe on every platform: no separators, no
/// control characters, no leading dot, and not too long.
fn safe_name(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|ch| {
            if ch.is_control() || "/\\:*?\"<>|".contains(ch) {
                ' '
            } else {
                ch
            }
        })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let stem = cleaned.trim_matches(|ch| ch == '.' || ch == ' ');
    let stem: String = stem.chars().take(80).collect();
    if stem.is_empty() {
        "Untitled".to_owned()
    } else {
        stem
    }
}

/// The path from `from`'s folder to `to`, both `/` separated and relative to
/// the export root.
fn relative_path(from: &str, to: &str) -> String {
    let from_parts: Vec<&str> = from.split('/').filter(|part| !part.is_empty()).collect();
    let to_parts: Vec<&str> = to.split('/').filter(|part| !part.is_empty()).collect();
    let common = from_parts
        .iter()
        .zip(to_parts.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let mut parts: Vec<String> = Vec::new();
    for _ in common..from_parts.len() {
        parts.push("..".to_owned());
    }
    parts.extend(to_parts[common..].iter().map(|part| (*part).to_owned()));
    parts.join("/")
}

/// Undo the percent-encoding an export puts in a link destination.
fn decode_path(dest: &str) -> String {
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

/// A relative path in one comparable form: `/` separated, no `.` parts, and
/// nothing that climbs out of the folder.
fn normalise_rel(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Percent-encode the bytes of a link destination that would otherwise end it
/// or break it: spaces, `#`, `?`, `%` and the brackets.
fn encode_path(path: &str) -> String {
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

/// Writes pictures into `assets/` once each, and hands back the relative path
/// a page should use.
struct PictureWriter<'a> {
    root: &'a Path,
    /// Content hash to the file name written for it.
    written: std::cell::RefCell<HashMap<Vec<u8>, String>>,
    pictures: Cell<usize>,
    skipped: Cell<usize>,
}

impl<'a> PictureWriter<'a> {
    fn new(root: &'a Path) -> Self {
        PictureWriter {
            root,
            written: std::cell::RefCell::new(HashMap::new()),
            pictures: Cell::new(0),
            skipped: Cell::new(0),
        }
    }

    /// The relative path for a picture of `src` (a data URL), written once.
    fn reference(&self, page_dir: &str, src: &str, name: &str) -> Option<String> {
        let Some((mime, bytes)) = decode_data_url(src) else {
            // Not an embedded picture (an empty address after an import, for
            // instance): leave it as it is.
            return None;
        };
        let digest = Sha256::digest(&bytes);
        let key = digest.to_vec();
        if let Some(file) = self.written.borrow().get(&key).cloned() {
            return Some(relative_path(page_dir, &format!("{ASSETS_DIR}/{file}")));
        }
        let extension = match mime.as_str() {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/gif" => "gif",
            "image/webp" => "webp",
            _ => "bin",
        };
        let stem = safe_name(
            Path::new(name)
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| "image".to_owned())
                .as_str(),
        );
        let file = format!("{stem}-{}.{extension}", &hex(&digest)[..8]);
        if write_file(&self.root.join(ASSETS_DIR).join(&file), &bytes).is_err() {
            self.skipped.set(self.skipped.get() + 1);
            return None;
        }
        self.written.borrow_mut().insert(key, file.clone());
        self.pictures.set(self.pictures.get() + 1);
        Some(relative_path(page_dir, &format!("{ASSETS_DIR}/{file}")))
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `data:<mime>;base64,<payload>` to its media type and bytes.
fn decode_data_url(url: &str) -> Option<(String, Vec<u8>)> {
    let rest = url.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let mime = meta.strip_suffix(";base64").unwrap_or(meta);
    let bytes = B64.decode(payload.trim()).ok()?;
    Some((mime.to_owned(), bytes))
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Never follow a symlink out of the export folder.
    if path
        .symlink_metadata()
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err(Error::InvalidInput(
            "refusing to write through a symlink".into(),
        ));
    }
    std::fs::write(path, bytes)?;
    Ok(())
}

/// What a folder of Markdown holds, relative to its root and `/` separated.
struct Scan {
    folders: Vec<String>,
    files: Vec<String>,
}

fn scan_folder(root: &Path) -> Result<Scan> {
    if !root.is_dir() {
        return Err(Error::InvalidInput("that is not a folder".into()));
    }
    let mut scan = Scan {
        folders: Vec::new(),
        files: Vec::new(),
    };
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut names: Vec<_> = entries.filter_map(|entry| entry.ok()).collect();
        names.sort_by_key(|entry| entry.file_name());
        for entry in names {
            let name = entry.file_name().to_string_lossy().into_owned();
            // Hidden entries are skipped, as the project walk does.
            if name.starts_with('.') {
                continue;
            }
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                // A link could point anywhere; do not follow it.
                continue;
            }
            if kind.is_dir() {
                scan.folders.push(rel.clone());
                stack.push((entry.path(), rel));
            } else if kind.is_file() && is_markdown(&name) {
                scan.files.push(rel);
            }
        }
    }
    scan.folders.sort();
    scan.files.sort();
    Ok(scan)
}

fn is_markdown(name: &str) -> bool {
    matches!(
        Path::new(name)
            .extension()
            .map(|ext| ext.to_string_lossy().to_lowercase())
            .as_deref(),
        Some("md" | "markdown")
    )
}

/// The folder a relative path sits in, `/` separated; empty at the root.
fn parent_of(rel: &str) -> String {
    match rel.rsplit_once('/') {
        Some((parent, _)) => parent.to_owned(),
        None => String::new(),
    }
}

fn last_name(rel: &str) -> String {
    rel.rsplit('/').next().unwrap_or(rel).to_owned()
}

/// Whether a file is a folder's own page, as an export writes it.
fn is_index(rel: &str) -> bool {
    last_name(rel).eq_ignore_ascii_case(INDEX_FILE)
}

/// The title of a page made from a Markdown file: its stem.
fn file_title(rel: &str) -> String {
    let name = last_name(rel);
    Path::new(&name)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or(name)
}

/// A key for matching a link to a page: trimmed, lower-cased, single-spaced.
fn normalise_key(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Drop YAML front matter: a leading `---` block is metadata, not page text.
fn strip_front_matter(source: &str) -> String {
    let text = source.strip_prefix('\u{feff}').unwrap_or(source);
    if !text.starts_with("---") {
        return text.to_owned();
    }
    let after = &text[3..];
    if !after.starts_with('\n') && !after.starts_with("\r\n") {
        return text.to_owned();
    }
    let rest = after.trim_start_matches(['\r', '\n']);
    for line in rest.lines() {
        let trimmed = line.trim_end();
        if trimmed == "---" || trimmed == "..." {
            let consumed = rest.find(line).map(|at| at + line.len()).unwrap_or(0);
            return rest[consumed..].trim_start_matches(['\r', '\n']).to_owned();
        }
    }
    text.to_owned()
}

fn read_text(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() as u64 > 8 * 1024 * 1024 {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Read a picture named by a relative path into a `data:` URL, if it is one of
/// the pictures Horus shows and small enough to carry.
fn read_local_image(base: &Path, src: &str, _name: &str) -> Option<String> {
    // Only a relative path inside the folder: never a URL or a remote file.
    if src.is_empty() || src.contains("://") || src.starts_with("data:") {
        return None;
    }
    if Path::new(src).components().any(|component| {
        matches!(component, Component::ParentDir | Component::RootDir) || {
            // Any prefix that is not a plain name.
            !matches!(component, Component::Normal(_) | Component::CurDir)
        }
    }) {
        return None;
    }
    let path = base.join(src);
    let size = std::fs::metadata(&path).ok()?.len();
    if size == 0 || size > MAX_IMPORT_IMAGE_BYTES {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let mime = super::image_mime(&bytes)?;
    Some(format!("data:{mime};base64,{}", B64.encode(&bytes)))
}

#[cfg(test)]
mod tests;
