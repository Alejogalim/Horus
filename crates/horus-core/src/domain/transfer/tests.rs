//! Tests for exporting a vault as Markdown and importing a folder of it.

use std::path::Path;

use secrecy::SecretString;
use uuid::Uuid;

use super::*;
use crate::domain::{markdown, MarkdownOptions};
use crate::vault::KdfParams;

const PASS: &str = "correct horse battery";

fn workspace(dir: &Path) -> Workspace {
    Workspace::create_with_params(
        dir,
        &SecretString::from(PASS.to_owned()),
        KdfParams::OWASP_MIN,
    )
    .unwrap()
}

/// Write a page's body from Markdown, the way an import would.
fn fill(ws: &mut Workspace, id: Uuid, markdown: &str, links: &dyn Fn(&str) -> Option<Uuid>) {
    let state = markdown::markdown_to_page(markdown, links).unwrap();
    ws.append_update(id, &state).unwrap();
}

/// Write a page with pictures embedded, as an import leaves them.
fn fill_with_pictures(ws: &mut Workspace, id: Uuid, markdown: &str, picture: &str) {
    let resolver = |_src: &str, _name: &str| Some(picture.to_owned());
    let state = markdown::markdown_to_page_with(
        markdown,
        &markdown::Resolvers {
            image: Some(&resolver),
            ..markdown::Resolvers::default()
        },
    )
    .unwrap();
    ws.append_update(id, &state).unwrap();
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

#[test]
fn export_mirrors_the_page_tree_with_relative_links() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = workspace(dir.path());
    let school = ws.create_page("School", None, None).unwrap();
    let chem = ws
        .create_page("Chemistry IA", None, Some(school.id))
        .unwrap();
    let lab = ws.create_page("Lab 1", None, Some(chem.id)).unwrap();
    let other = ws.create_page("Other", None, None).unwrap();

    // A page with subpages links down to one of them, and across to a page
    // that sits in another folder.
    fill(
        &mut ws,
        school.id,
        "See [[Chemistry IA]] and [[Other]].",
        &|label| match label {
            "Chemistry IA" => Some(chem.id),
            "Other" => Some(other.id),
            _ => None,
        },
    );
    fill(&mut ws, lab.id, "The lab notes.", &|_| None);

    let out = tempfile::tempdir().unwrap();
    let summary = ws.export_markdown(out.path(), Some(school.id)).unwrap();
    // School + Chemistry IA + Lab 1, but not the unrelated page.
    assert_eq!(summary.pages, 3);
    assert_eq!(summary.skipped, 0);

    // A page with subpages is a folder holding index.md.
    let school_md = read(&out.path().join("School/index.md"));
    assert!(school_md.starts_with("# School\n"));
    // Its links are paths from its own folder.
    assert!(
        school_md.contains("[Chemistry IA](Chemistry%20IA/index.md)"),
        "{school_md}"
    );
    // A link to a page outside the exported tree stays a wiki link: there is
    // no file for it to point at.
    assert!(school_md.contains("[[Other]]"), "{school_md}");
    assert!(!out.path().join("Other.md").exists());

    // The deepest page is a plain file.
    assert!(out.path().join("School/Chemistry IA/Lab 1.md").is_file());
    assert!(read(&out.path().join("School/Chemistry IA/Lab 1.md")).contains("The lab notes."));
}

#[test]
fn export_everything_writes_one_file_per_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = workspace(dir.path());
    let a = ws.create_page("Alpha", None, None).unwrap();
    ws.create_page("Beta", None, Some(a.id)).unwrap();
    let gone = ws.create_page("Trashed", None, None).unwrap();
    ws.trash_page(gone.id).unwrap();

    let out = tempfile::tempdir().unwrap();
    let summary = ws.export_markdown(out.path(), None).unwrap();
    assert_eq!(summary.pages, 2, "the page in the trash is left out");
    assert!(out.path().join("Alpha/index.md").is_file());
    assert!(out.path().join("Alpha/Beta.md").is_file());
    assert!(!out.path().join("Trashed/index.md").exists());
}

#[test]
fn export_pictures_go_to_assets_and_are_referenced_relatively() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = workspace(dir.path());
    let page = ws.create_page("Pictures", None, None).unwrap();
    // A one-pixel PNG, the same bytes twice.
    let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    let body = "Before.\n\n![shot.png](chart.png)\n\nAfter.\n\n![again.png](chart.png)\n";
    fill_with_pictures(&mut ws, page.id, body, png);

    let out = tempfile::tempdir().unwrap();
    let summary = ws.export_markdown(out.path(), None).unwrap();
    assert_eq!(summary.pictures, 1, "the same picture is written once");

    let md = read(&out.path().join("Pictures.md"));
    assert!(
        md.contains("![shot.png](assets/shot-") && md.contains(".png)"),
        "{md}"
    );
    let assets = out.path().join("assets");
    let files: Vec<_> = std::fs::read_dir(&assets)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .collect();
    assert_eq!(files.len(), 1);
    assert!(files[0].path().is_file());
}

#[test]
fn import_makes_pages_folders_links_and_pictures() {
    let source = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(source.path().join("Chemistry")).unwrap();
    std::fs::write(
        source.path().join("Chemistry/Notes.md"),
        "---\ntags: [chem]\n---\n\n# Notes\n\nBack to [[Plan]] and see [[plan]] and [[Missing]].",
    )
    .unwrap();
    std::fs::write(source.path().join("Plan.md"), "# Plan\n\nTop level.").unwrap();
    std::fs::write(source.path().join("skip.txt"), "not markdown").unwrap();

    let dir = tempfile::tempdir().unwrap();
    let mut ws = workspace(dir.path());
    let summary = ws.import_markdown(source.path()).unwrap();

    // Root + Chemistry folder + Notes + Plan.
    let titles: Vec<String> = ws
        .list_pages()
        .unwrap()
        .into_iter()
        .map(|p| p.title)
        .collect();
    assert_eq!(summary.pages, 4, "pages: {titles:?}");
    assert_eq!(summary.links_resolved, 2, "by title and by file name");
    assert_eq!(summary.links_unresolved, 1, "the missing page");

    // Everything sits under the new page, in folders as pages.
    let pages = ws.list_pages().unwrap();
    let root = pages
        .iter()
        .find(|page| page.id == summary.root_page_id)
        .unwrap();
    assert!(root.title.starts_with("Imported "), "{}", root.title);
    let chemistry = pages.iter().find(|page| page.title == "Chemistry").unwrap();
    assert_eq!(chemistry.parent_id, Some(root.id));
    let notes = pages.iter().find(|page| page.title == "Notes").unwrap();
    assert_eq!(notes.parent_id, Some(chemistry.id));
    let plan = pages.iter().find(|page| page.title == "Plan").unwrap();
    assert_eq!(plan.parent_id, Some(root.id));

    // The front matter is gone and the links became page links.
    let titles = |id: Uuid| {
        ws.list_pages()
            .unwrap()
            .into_iter()
            .find(|page| page.id == id)
            .map(|page| page.title)
    };
    let text = ws.page_markdown(notes.id, &titles).unwrap();
    assert!(!text.contains("tags: [chem]"), "{text}");
    assert!(text.contains("[[Plan]]"), "{text}");
    assert!(text.contains("[[Missing]]"), "{text}");
}

#[test]
fn import_reads_local_pictures_into_the_page() {
    let source = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(source.path().join("pics")).unwrap();
    // A one-pixel PNG next to the note.
    let png = base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")
        .unwrap();
    std::fs::write(source.path().join("pics/chart.png"), &png).unwrap();
    std::fs::write(
        source.path().join("Note.md"),
        "Chart:\n\n![Chart](pics/chart.png)\n",
    )
    .unwrap();

    let dir = tempfile::tempdir().unwrap();
    let mut ws = workspace(dir.path());
    let summary = ws.import_markdown(source.path()).unwrap();
    assert_eq!(summary.pictures, 1);

    let pages = ws.list_pages().unwrap();
    let note = pages.iter().find(|page| page.title == "Note").unwrap();
    let loaded = ws.load_page(note.id).unwrap();
    let body = markdown::page_to_markdown(&loaded.state, &MarkdownOptions::default()).unwrap();
    // The picture is inside the page now: the address is not a file path.
    assert!(body.contains("![Chart]()"), "{body}");
}

#[test]
fn a_missing_folder_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = workspace(dir.path());
    assert!(ws
        .import_markdown(Path::new("/definitely/not/here"))
        .is_err());
}

#[test]
fn export_refuses_a_page_that_is_not_live() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = workspace(dir.path());
    let page = ws.create_page("Gone", None, None).unwrap();
    ws.trash_page(page.id).unwrap();
    let out = tempfile::tempdir().unwrap();
    assert!(ws.export_markdown(out.path(), Some(page.id)).is_err());
}

#[test]
fn dates_are_civil_and_names_are_safe() {
    assert_eq!(super::civil_date(0), "1970-01-01");
    assert_eq!(super::civil_date(1_700_000_000), "2023-11-14");
    assert_eq!(super::safe_name("a/b:c*d?"), "a b c d");
    assert_eq!(super::safe_name("   "), "Untitled");
    assert_eq!(super::safe_name("...hidden"), "hidden");
    assert_eq!(super::relative_path("A", "B/index.md"), "../B/index.md");
    assert_eq!(super::relative_path("", "A.md"), "A.md");
    assert_eq!(super::relative_path("A/B", "A/B/C.md"), "C.md");
}

#[test]
fn front_matter_is_dropped_but_a_document_rule_is_kept() {
    assert_eq!(
        super::strip_front_matter("---\na: 1\n---\nBody\n"),
        "Body\n"
    );
    assert_eq!(super::strip_front_matter("Body\n"), "Body\n");
    // A document that opens with a rule is not front matter.
    assert_eq!(super::strip_front_matter("---\n\nBody\n"), "---\n\nBody\n");
}

/// The journey a person makes: export a vault, then import the result into a
/// fresh one. Every page comes back and the links between them still work.
#[test]
fn an_exported_folder_imports_into_a_new_vault() {
    let first = tempfile::tempdir().unwrap();
    let mut source = workspace(first.path());
    let plan = source.create_page("Plan", None, None).unwrap();
    let chem = source
        .create_page("Chemistry", None, Some(plan.id))
        .unwrap();
    let lab = source.create_page("Lab", None, Some(chem.id)).unwrap();
    fill(&mut source, plan.id, "See [[Chemistry]] top.", &|label| {
        (label == "Chemistry").then_some(chem.id)
    });
    fill(&mut source, lab.id, "The lab body.", &|_| None);

    let out = tempfile::tempdir().unwrap();
    let exported = source.export_markdown(out.path(), None).unwrap();
    assert_eq!(exported.pages, 3);

    // A second, empty vault takes the folder back in.
    let second = tempfile::tempdir().unwrap();
    let mut target = workspace(second.path());
    let imported = target.import_markdown(out.path()).unwrap();
    // Root + Plan folder + Chemistry folder + Lab file.
    assert_eq!(imported.pages, 4);
    assert_eq!(
        imported.links_resolved, 1,
        "the exported link found its page"
    );
    assert_eq!(imported.links_unresolved, 0);

    let pages = target.list_pages().unwrap();
    let titles: Vec<&str> = pages.iter().map(|page| page.title.as_str()).collect();
    for expected in ["Plan", "Chemistry", "Lab"] {
        assert!(titles.contains(&expected), "{titles:?}");
    }
    // Chemistry sits inside Plan, and Lab inside Chemistry: the tree survived.
    let title_of = |id: Uuid| {
        pages
            .iter()
            .find(|page| page.id == id)
            .map(|page| page.title.clone())
    };
    let chemistry = pages.iter().find(|page| page.title == "Chemistry").unwrap();
    assert_eq!(
        title_of(chemistry.parent_id.unwrap()).as_deref(),
        Some("Plan")
    );
    let lab = pages.iter().find(|page| page.title == "Lab").unwrap();
    assert_eq!(
        title_of(lab.parent_id.unwrap()).as_deref(),
        Some("Chemistry")
    );
}
