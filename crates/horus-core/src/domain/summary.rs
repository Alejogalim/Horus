//! One walk of a project folder: how big it is, what it is written in, and
//! the start of its README. Used by the dashboard cards.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::time::UNIX_EPOCH;

use serde::Serialize;

use ignore::{DirEntry, WalkBuilder};

use crate::projects::SKIPPED_DIRS;

/// A walk stops after this many entries (files and folders together).
pub const MAX_WALK_ENTRIES: usize = 50_000;

/// How much of the README is kept.
const README_BYTES: u64 = 2048;
const README_NAMES: &[&str] = &["README.md", "README", "readme.md"];

/// Languages by file extension. Files with anything else count as "Other".
const LANGUAGES: &[(&str, &str)] = &[
    ("rs", "Rust"),
    ("ts", "TypeScript"),
    ("tsx", "TypeScript"),
    ("mts", "TypeScript"),
    ("js", "JavaScript"),
    ("jsx", "JavaScript"),
    ("mjs", "JavaScript"),
    ("cjs", "JavaScript"),
    ("py", "Python"),
    ("go", "Go"),
    ("java", "Java"),
    ("kt", "Kotlin"),
    ("swift", "Swift"),
    ("c", "C"),
    ("h", "C"),
    ("cc", "C++"),
    ("cpp", "C++"),
    ("hpp", "C++"),
    ("cs", "C#"),
    ("rb", "Ruby"),
    ("php", "PHP"),
    ("lua", "Lua"),
    ("dart", "Dart"),
    ("html", "HTML"),
    ("htm", "HTML"),
    ("css", "CSS"),
    ("scss", "SCSS"),
    ("sass", "SCSS"),
    ("less", "Less"),
    ("json", "JSON"),
    ("toml", "TOML"),
    ("yaml", "YAML"),
    ("yml", "YAML"),
    ("md", "Markdown"),
    ("sh", "Shell"),
    ("bash", "Shell"),
    ("zsh", "Shell"),
    ("sql", "SQL"),
    ("xml", "XML"),
    ("vue", "Vue"),
    ("svelte", "Svelte"),
    ("ex", "Elixir"),
    ("exs", "Elixir"),
    ("hs", "Haskell"),
    ("scala", "Scala"),
    ("zig", "Zig"),
    ("tex", "TeX"),
];

/// Formats that hold data rather than code; not part of the language bar.
const DATA_LANGUAGES: &[&str] = &["JSON", "TOML", "YAML", "XML"];

/// Languages kept on their own; the rest is summed into "Other".
const TOP_LANGUAGES: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReadmeExcerpt {
    /// The file the text came from, e.g. "README.md".
    pub name: String,
    /// The first ~2 KB, cut at a word.
    pub excerpt: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LanguageInfo {
    pub name: String,
    pub bytes: u64,
    pub files: u64,
}

/// One file the walk saw, for quick open and the recent-files list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileInfo {
    /// Relative to the project folder, `/` separated.
    pub path: String,
    pub size: u64,
    /// Unix milliseconds.
    pub modified_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct FolderSummary {
    pub readme: Option<ReadmeExcerpt>,
    /// Top 5 languages by bytes, then "Other".
    pub languages: Vec<LanguageInfo>,
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    /// Newest modification time seen, Unix milliseconds.
    pub modified_at: Option<i64>,
    /// True when the walk stopped at [`MAX_WALK_ENTRIES`].
    pub truncated: bool,
    /// Every file the walk saw, relative to the root. One walk fills both the
    /// summary and this list.
    pub file_list: Vec<FileInfo>,
}

/// The folder's own modification time, Unix milliseconds. The summary is
/// reused while this does not change.
pub fn folder_modified_ms(root: &Path) -> Option<i64> {
    let modified = std::fs::metadata(root).ok()?.modified().ok()?;
    Some(modified.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64)
}

/// Walk `root` once. Hidden entries, dependency folders, symlinks, and
/// everything the project's `.gitignore` files ignore are skipped; unreadable
/// entries are left out instead of failing the walk.
pub fn folder_summary(root: &Path) -> FolderSummary {
    let mut summary = FolderSummary {
        modified_at: folder_modified_ms(root),
        ..FolderSummary::default()
    };
    let mut counts: HashMap<&'static str, (u64, u64)> = HashMap::new();
    let mut seen = 0usize;
    // The `ignore` walker applies git's own rules: the root's `.gitignore` and
    // every nested one. Parents are not read, so a folder above the project
    // cannot decide what the project shows.
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(true)
        .parents(false)
        .ignore(false)
        .git_ignore(true)
        .git_global(false)
        .git_exclude(false)
        .require_git(false)
        .follow_links(false)
        .filter_entry(|entry| entry.depth() == 0 || !is_skipped_dir(entry));

    for entry in builder.build() {
        let Ok(entry) = entry else { continue };
        if entry.depth() == 0 {
            continue;
        }
        let Some(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if seen >= MAX_WALK_ENTRIES {
            summary.truncated = true;
            break;
        }
        seen += 1;
        if kind.is_dir() {
            summary.dirs += 1;
            continue;
        }
        summary.files += 1;
        let Ok(meta) = entry.metadata() else { continue };
        summary.bytes += meta.len();
        let modified_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64);
        if let Some(ms) = modified_at {
            summary.modified_at = Some(summary.modified_at.map_or(ms, |seen| seen.max(ms)));
        }
        if let Ok(rel) = entry.path().strip_prefix(root) {
            let path = rel
                .components()
                .filter_map(|c| c.as_os_str().to_str())
                .collect::<Vec<_>>()
                .join("/");
            summary.file_list.push(FileInfo {
                path,
                size: meta.len(),
                modified_at,
            });
        }
        // Like GitHub's bar: only code and markup count. Data files
        // (JSON, lock files, generated output) and unknown types are left
        // out, or a single big data file decides the picture.
        let language = entry.file_name().to_str().map_or("Other", language_of);
        if language != "Other" && !DATA_LANGUAGES.contains(&language) {
            let count = counts.entry(language).or_default();
            count.0 += meta.len();
            count.1 += 1;
        }
    }

    summary.languages = top_languages(counts);
    summary.readme = readme_excerpt(root);
    summary
}

/// Folders that are never worth walking: dependencies and build output.
fn is_skipped_dir(entry: &DirEntry) -> bool {
    entry.file_type().is_some_and(|kind| kind.is_dir())
        && entry
            .file_name()
            .to_str()
            .is_some_and(|name| SKIPPED_DIRS.contains(&name))
}

fn language_of(file_name: &str) -> &'static str {
    let Some(ext) = file_name.rsplit_once('.').map(|(_, ext)| ext) else {
        return "Other";
    };
    let ext = ext.to_ascii_lowercase();
    LANGUAGES
        .iter()
        .find(|(e, _)| *e == ext)
        .map_or("Other", |(_, name)| name)
}

fn top_languages(counts: HashMap<&'static str, (u64, u64)>) -> Vec<LanguageInfo> {
    let mut all: Vec<LanguageInfo> = counts
        .into_iter()
        .map(|(name, (bytes, files))| LanguageInfo {
            name: name.to_owned(),
            bytes,
            files,
        })
        .collect();
    all.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    if all.len() <= TOP_LANGUAGES {
        return all;
    }
    let rest = all.split_off(TOP_LANGUAGES);
    let mut other = LanguageInfo {
        name: "Other".into(),
        bytes: 0,
        files: 0,
    };
    for language in rest {
        other.bytes += language.bytes;
        other.files += language.files;
    }
    if let Some(existing) = all.iter_mut().find(|l| l.name == "Other") {
        existing.bytes += other.bytes;
        existing.files += other.files;
    } else {
        all.push(other);
    }
    all
}

/// The first ~2 KB of the folder's README, cut at a word. Only a regular file
/// inside the project is read: a symlink could point at anything.
fn readme_excerpt(root: &Path) -> Option<ReadmeExcerpt> {
    let root = root.canonicalize().ok()?;
    for name in README_NAMES {
        let path = root.join(name);
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_file() {
            continue;
        }
        let Ok(path) = path.canonicalize() else {
            continue;
        };
        if !path.starts_with(&root) {
            continue;
        }
        let Ok(file) = std::fs::File::open(&path) else {
            continue;
        };
        let mut buf = Vec::new();
        if file.take(README_BYTES).read_to_end(&mut buf).is_err() {
            continue;
        }
        let mut text = String::from_utf8_lossy(&buf).into_owned();
        if buf.len() as u64 == README_BYTES {
            if let Some(cut) = text.rfind(char::is_whitespace) {
                text.truncate(cut);
            }
        }
        return Some(ReadmeExcerpt {
            name: (*name).to_owned(),
            excerpt: text.trim().to_owned(),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x".repeat(bytes)).unwrap();
    }

    #[test]
    fn walks_the_folder_with_the_usual_skip_rules() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("src/nested")).unwrap();
        fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        fs::create_dir_all(root.join(".git/objects")).unwrap();
        write(&root.join("src/main.rs"), 100);
        write(&root.join("src/nested/leaf.ts"), 50);
        write(&root.join("node_modules/pkg/index.js"), 10_000);
        write(&root.join(".git/objects/blob"), 500);
        fs::write(root.join(".env"), "SECRET=1").unwrap();
        write(&root.join("notes.xyz"), 30);
        write(&root.join("README.md"), 20);
        write(&root.join("graph.json"), 5_000);

        let summary = folder_summary(root);
        assert_eq!(summary.files, 5, "the two sources, notes, README and data");
        assert_eq!(summary.dirs, 2, "src and src/nested");
        assert_eq!(
            summary.bytes, 5_200,
            "data files still count towards the size"
        );
        assert!(!summary.truncated);
        assert!(summary.modified_at.is_some());
        let mut paths: Vec<&str> = summary.file_list.iter().map(|f| f.path.as_str()).collect();
        paths.sort_unstable();
        assert_eq!(
            paths,
            [
                "README.md",
                "graph.json",
                "notes.xyz",
                "src/main.rs",
                "src/nested/leaf.ts",
            ],
            "one walk lists every file too"
        );
        let main = summary
            .file_list
            .iter()
            .find(|f| f.path == "src/main.rs")
            .unwrap();
        assert_eq!(main.size, 100);
        assert!(main.modified_at.is_some());
        assert_eq!(
            summary.languages,
            [
                LanguageInfo {
                    name: "Rust".into(),
                    bytes: 100,
                    files: 1
                },
                LanguageInfo {
                    name: "TypeScript".into(),
                    bytes: 50,
                    files: 1
                },
                LanguageInfo {
                    name: "Markdown".into(),
                    bytes: 20,
                    files: 1
                },
            ]
        );
        let readme = summary.readme.unwrap();
        assert_eq!(readme.name, "README.md");
        assert_eq!(readme.excerpt, "x".repeat(20));
    }

    #[test]
    fn leaves_out_what_gitignore_ignores() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join(".gitignore"), "generated/\n*.log\n").unwrap();
        write(&root.join("src/main.rs"), 10);
        write(&root.join("generated/cache.rs"), 1000);
        write(&root.join("trace.log"), 40);

        let summary = folder_summary(root);
        let paths: Vec<&str> = summary.file_list.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["src/main.rs"]);
        assert_eq!(summary.files, 1);
        assert_eq!(summary.bytes, 10);
        assert_eq!(summary.dirs, 1, "the ignored folder is not counted");
        assert_eq!(
            summary.languages,
            [LanguageInfo {
                name: "Rust".into(),
                bytes: 10,
                files: 1
            }],
            "an ignored source file does not reach the language bar"
        );
    }

    #[test]
    fn a_nested_gitignore_applies_to_its_own_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join(".gitignore"), "*.tmp\n").unwrap();
        write(&root.join("a/keep.rs"), 10);
        write(&root.join("a/drop.tmp"), 20);
        fs::create_dir_all(root.join("b")).unwrap();
        fs::write(root.join("b/.gitignore"), "*.rs\n").unwrap();
        write(&root.join("b/drop.rs"), 30);
        write(&root.join("b/keep.md"), 40);

        let mut paths: Vec<String> = folder_summary(root)
            .file_list
            .iter()
            .map(|f| f.path.clone())
            .collect();
        paths.sort_unstable();
        assert_eq!(paths, ["a/keep.rs", "b/keep.md"]);
    }

    #[test]
    fn keeps_only_the_five_biggest_languages_and_folds_the_rest_into_other() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for (index, ext) in ["rs", "ts", "py", "go", "rb", "php", "sql", "lua"]
            .iter()
            .enumerate()
        {
            write(&root.join(format!("f{index}.{ext}")), 100 - index * 10);
        }
        let summary = folder_summary(root);
        let names: Vec<&str> = summary.languages.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(
            names,
            ["Rust", "TypeScript", "Python", "Go", "Ruby", "Other"]
        );
        let other = summary.languages.last().unwrap();
        assert_eq!(other.files, 3);
        assert_eq!(summary.languages.len(), 6);
    }

    #[test]
    fn readme_is_cut_at_a_word_and_can_be_missing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert_eq!(folder_summary(root).readme, None);

        let word = "alpha bravo charlie delta ";
        let full = word.repeat(200);
        fs::write(root.join("README"), &full).unwrap();
        let readme = folder_summary(root).readme.unwrap();
        assert_eq!(readme.name, "README");
        assert!(readme.excerpt.len() as u64 <= README_BYTES);
        assert!(full.starts_with(&readme.excerpt), "{}", readme.excerpt);
        assert!(readme.excerpt.ends_with("charlie"), "{}", readme.excerpt);
    }

    #[test]
    fn a_symlinked_readme_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let secret = dir.path().join("secret.txt");
        fs::write(&secret, "SECRET").unwrap();
        let root = dir.path().join("project");
        fs::create_dir(&root).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&secret, root.join("README.md")).unwrap();
        #[cfg(not(unix))]
        fs::write(root.join("README.md"), "SECRET").unwrap();

        let root = root.canonicalize().unwrap();
        let summary = folder_summary(&root);
        #[cfg(unix)]
        assert_eq!(summary.readme, None, "a symlinked README must be refused");
        #[cfg(not(unix))]
        assert!(summary.readme.is_some(), "a regular README is still read");
    }
}
