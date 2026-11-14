//! The Inbox: notes written by paired apps, waiting for the owner's review.
//!
//! The Inbox is an ordinary pinned page, remembered in `settings`. Notes are
//! ordinary child pages marked `inbox_pending` with the writing app recorded in
//! `origin_app`. Keeping a note moves it elsewhere and clears the mark; the
//! origin stays so the page can still say "from Claude Code". If the Inbox page
//! is ever trashed while empty (or removed some other way), the next inbox
//! operation creates it again.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use uuid::Uuid;

use super::{
    clean_title, markdown_to_page, parse_uuid, replace_page_markdown, summary_from_row,
    PageSummary, Workspace, PAGE_COLUMNS,
};
use crate::{Error, Result};

/// Title of the page that holds waiting notes.
pub const INBOX_TITLE: &str = "Inbox";
/// `settings` key holding the inbox page's id.
const SETTINGS_INBOX_PAGE: &str = "inbox.page_id";
/// Longest app name accepted on a note; it is shown as a badge.
pub const MAX_INBOX_APP_CHARS: usize = 64;
/// Largest Markdown body an app may write: a note or a suggested edit.
pub const MAX_INBOX_BODY_BYTES: usize = 256 * 1024;
/// Most items (notes plus suggested edits) the Inbox will hold at once. An app
/// writing at its burst rate could otherwise park gigabytes in the vault
/// before the owner reviews anything.
pub const MAX_INBOX_WAITING: i64 = 500;
/// Most waiting items one app may have at once, so no single app can fill the
/// shared Inbox and crowd out the others.
pub const MAX_INBOX_WAITING_PER_APP: i64 = 200;

/// A page waiting in the Inbox, with the app that wrote it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InboxNote {
    pub page: PageSummary,
    /// The app that wrote the note, e.g. "Claude Code".
    pub origin_app: String,
}

/// Which app wrote a page, for the "from <app>" badge after it is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PageOrigin {
    pub page_id: Uuid,
    pub app: String,
}

/// A proposed edit to an existing page, waiting for the owner's decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InboxSuggestion {
    pub id: Uuid,
    pub target_page_id: Uuid,
    pub target_title: String,
    /// The app that proposed the edit.
    pub origin_app: String,
    /// The Markdown the page would become.
    pub proposal: String,
    /// The target page's Markdown right now, to build the difference.
    pub base: String,
    pub created_at: i64,
    /// True when the target changed since the suggestion was made.
    pub page_changed: bool,
}

/// What accepting a suggestion did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SuggestionAccept {
    /// False when the page changed and `force` was not given.
    pub applied: bool,
    pub page_changed: bool,
}

/// What a suggested-edit review reads from the database in one row.
struct SuggestionRow {
    id: String,
    target_page_id: String,
    origin_app: String,
    proposal: String,
    target_hlc: String,
    created_at: i64,
    title: String,
    current_hlc: String,
}

impl Workspace {
    /// The inbox page, created pinned on first use. If the remembered page is
    /// gone (trashed while empty, or deleted), a fresh one is created.
    pub fn ensure_inbox(&mut self) -> Result<Uuid> {
        if let Some(id) = inbox_root_id(self.store.conn())? {
            if page_is_live(self.store.conn(), id)? {
                return Ok(id);
            }
        }
        let page = self.create_page(INBOX_TITLE, None, None)?;
        self.set_page_pinned(page.id, true)?;
        self.store.conn().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![SETTINGS_INBOX_PAGE, page.id.to_string()],
        )?;
        Ok(page.id)
    }

    /// How many things wait in the Inbox: notes plus suggested edits. The
    /// sidebar hides the number when this is 0. Suggestions whose target page
    /// was trashed are not reviewable, so they are not counted.
    pub fn inbox_count(&self) -> Result<i64> {
        waiting_count(self.store.conn())
    }

    /// Notes waiting in the Inbox, oldest first.
    pub fn list_inbox(&self) -> Result<Vec<InboxNote>> {
        let mut stmt = self.store.conn().prepare(&format!(
            "SELECT {PAGE_COLUMNS}, origin_app FROM pages
             WHERE inbox_pending = 1 AND deleted_at IS NULL
             ORDER BY created_at, id"
        ))?;
        // `origin_app` is selected right after PAGE_COLUMNS, so its index follows
        // however many columns that list has.
        let origin_index = PAGE_COLUMNS.split(", ").count();
        let rows = stmt.query_map([], |r| {
            Ok(InboxNote {
                page: summary_from_row(r)?,
                origin_app: r
                    .get::<_, Option<String>>(origin_index)?
                    .unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// File a waiting note under `parent_id` (or at the top level). The Inbox
    /// marking goes away; the writing app stays on the page.
    pub fn keep_inbox_item(&mut self, page_id: Uuid, parent_id: Option<Uuid>) -> Result<()> {
        ensure_pending(self.store.conn(), page_id)?;
        if parent_id.is_some() && parent_id == inbox_root_id(self.store.conn())? {
            return Err(Error::InvalidInput(
                "file the note under a page, not the Inbox".into(),
            ));
        }
        self.move_page(page_id, parent_id)?;
        self.clear_pending(page_id)
    }

    /// Send a waiting note to the trash. Restoring it later brings back an
    /// ordinary page, not an Inbox item.
    pub fn discard_inbox_item(&mut self, page_id: Uuid) -> Result<()> {
        ensure_pending(self.store.conn(), page_id)?;
        self.trash_page(page_id)?;
        self.clear_pending(page_id)
    }

    /// Pages written by an app, kept after they leave the Inbox.
    pub fn page_origins(&self) -> Result<Vec<PageOrigin>> {
        let mut stmt = self.store.conn().prepare(
            "SELECT id, origin_app FROM pages
             WHERE origin_app IS NOT NULL AND deleted_at IS NULL
             ORDER BY id",
        )?;
        let rows = stmt.query_map([], |r| {
            let id: String = r.get(0)?;
            Ok(PageOrigin {
                page_id: parse_uuid(0, &id)?,
                app: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// A note written by an app: the Markdown becomes a real page under the
    /// Inbox, marked with the app's name and waiting for review.
    pub fn add_to_inbox(&mut self, title: &str, markdown: &str, app: &str) -> Result<PageSummary> {
        let title = clean_title(title)?;
        let app = clean_app(app)?;
        check_body(markdown)?;
        self.check_inbox_room(&app)?;
        let root = self.ensure_inbox()?;
        let state = {
            let conn = self.store.conn();
            markdown_to_page(markdown, &|name| resolve_named_page(conn, name))?
        };
        let page = self.create_page(title, None, Some(root))?;
        self.append_update(page.id, &state)?;
        self.mark_pending(page.id, &app)?;
        Ok(page)
    }

    /// A proposed edit to a page, waiting in the Inbox. The page is not
    /// touched until the owner accepts.
    pub fn suggest_edit(
        &mut self,
        target_page_id: Uuid,
        markdown: &str,
        app: &str,
    ) -> Result<Uuid> {
        let app = clean_app(app)?;
        check_body(markdown)?;
        let target_hlc: String = self
            .store
            .conn()
            .query_row(
                "SELECT hlc FROM pages WHERE id = ?1 AND deleted_at IS NULL",
                [target_page_id.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::PageNotFound(target_page_id))?;
        self.check_inbox_room(&app)?;
        let id = Uuid::now_v7();
        let (now, hlc) = self.clock.tick();
        self.store.conn().execute(
            "INSERT INTO inbox_suggestions
                 (id, target_page_id, origin_app, proposal, target_hlc, created_at, hlc, device_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id.to_string(),
                target_page_id.to_string(),
                app,
                markdown,
                target_hlc,
                now,
                hlc,
                self.device_id.to_string()
            ],
        )?;
        Ok(id)
    }

    /// Suggested edits waiting for review, oldest first.
    pub fn list_suggestions(&self) -> Result<Vec<InboxSuggestion>> {
        let rows: Vec<SuggestionRow> = {
            let mut stmt = self.store.conn().prepare(
                "SELECT s.id, s.target_page_id, s.origin_app, s.proposal,
                        s.target_hlc, s.created_at, p.title, p.hlc
                 FROM inbox_suggestions s
                 JOIN pages p ON p.id = s.target_page_id
                 WHERE p.deleted_at IS NULL
                 ORDER BY s.created_at, s.id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(SuggestionRow {
                    id: r.get(0)?,
                    target_page_id: r.get(1)?,
                    origin_app: r.get(2)?,
                    proposal: r.get(3)?,
                    target_hlc: r.get(4)?,
                    created_at: r.get(5)?,
                    title: r.get(6)?,
                    current_hlc: r.get(7)?,
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let conn = self.store.conn();
        let titles = |id: Uuid| -> Option<String> {
            conn.query_row(
                "SELECT title FROM pages WHERE id = ?1 AND deleted_at IS NULL",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
        };
        let mut suggestions = Vec::new();
        for row in rows {
            let Ok(id) = Uuid::parse_str(&row.id) else {
                continue;
            };
            let Ok(target_page_id) = Uuid::parse_str(&row.target_page_id) else {
                continue;
            };
            let base = self.page_markdown(target_page_id, &titles)?;
            suggestions.push(InboxSuggestion {
                id,
                target_page_id,
                target_title: row.title,
                origin_app: row.origin_app,
                proposal: row.proposal,
                base,
                created_at: row.created_at,
                page_changed: row.current_hlc != row.target_hlc,
            });
        }
        Ok(suggestions)
    }

    /// Apply a suggestion to its page as a normal Yjs update. When the page
    /// changed since the suggestion was made, nothing is applied unless
    /// `force` is set; the caller can warn and ask again.
    pub fn accept_suggestion(&mut self, id: Uuid, force: bool) -> Result<SuggestionAccept> {
        let row: Option<(String, String, String)> = self
            .store
            .conn()
            .query_row(
                "SELECT target_page_id, proposal, target_hlc
                 FROM inbox_suggestions WHERE id = ?1",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((target, proposal, made_hlc)) = row else {
            return Err(Error::InvalidInput(
                "that suggestion is no longer waiting".into(),
            ));
        };
        let target_page_id = Uuid::parse_str(&target)
            .map_err(|_| Error::InvalidInput("invalid suggestion target".into()))?;
        let current_hlc: String = self
            .store
            .conn()
            .query_row(
                "SELECT hlc FROM pages WHERE id = ?1 AND deleted_at IS NULL",
                [target_page_id.to_string()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::PageNotFound(target_page_id))?;
        let page_changed = current_hlc != made_hlc;
        if page_changed && !force {
            return Ok(SuggestionAccept {
                applied: false,
                page_changed: true,
            });
        }
        let state = self.load_page(target_page_id)?.state;
        let update = {
            let conn = self.store.conn();
            replace_page_markdown(&state, &proposal, &|name| resolve_named_page(conn, name))?
        };
        self.append_update(target_page_id, &update)?;
        self.store.conn().execute(
            "DELETE FROM inbox_suggestions WHERE id = ?1",
            [id.to_string()],
        )?;
        Ok(SuggestionAccept {
            applied: true,
            page_changed,
        })
    }

    /// There is room for one more waiting item from `app`, or the Inbox asks
    /// the owner to review it first.
    fn check_inbox_room(&self, app: &str) -> Result<()> {
        let conn = self.store.conn();
        if waiting_count(conn)? >= MAX_INBOX_WAITING {
            return Err(Error::InboxFull(format!(
                "the Inbox already holds {MAX_INBOX_WAITING} items waiting for review; \
                 the owner must review the Inbox before more can be added"
            )));
        }
        if waiting_from(conn, app)? >= MAX_INBOX_WAITING_PER_APP {
            return Err(Error::InboxFull(format!(
                "{app} already has {MAX_INBOX_WAITING_PER_APP} items waiting in the Inbox; \
                 the owner must review the Inbox before it can add more"
            )));
        }
        Ok(())
    }

    /// Drop a suggested edit without touching the page.
    pub fn reject_suggestion(&mut self, id: Uuid) -> Result<()> {
        let changed = self.store.conn().execute(
            "DELETE FROM inbox_suggestions WHERE id = ?1",
            [id.to_string()],
        )?;
        if changed == 0 {
            return Err(Error::InvalidInput(
                "that suggestion is no longer waiting".into(),
            ));
        }
        Ok(())
    }

    fn mark_pending(&mut self, page_id: Uuid, app: &str) -> Result<()> {
        let (_, hlc) = self.clock.tick();
        let changed = self.store.conn().execute(
            "UPDATE pages SET origin_app = ?2, inbox_pending = 1, hlc = ?3, device_id = ?4
             WHERE id = ?1 AND deleted_at IS NULL",
            params![page_id.to_string(), app, hlc, self.device_id.to_string()],
        )?;
        if changed == 0 {
            return Err(Error::PageNotFound(page_id));
        }
        Ok(())
    }

    fn clear_pending(&mut self, page_id: Uuid) -> Result<()> {
        let (_, hlc) = self.clock.tick();
        self.store.conn().execute(
            "UPDATE pages SET inbox_pending = 0, hlc = ?2, device_id = ?3 WHERE id = ?1",
            params![page_id.to_string(), hlc, self.device_id.to_string()],
        )?;
        Ok(())
    }
}

/// Whether `page_id` is the remembered Inbox page.
pub(crate) fn is_inbox_root(conn: &Connection, page_id: Uuid) -> Result<bool> {
    Ok(inbox_root_id(conn)? == Some(page_id))
}

/// Whether any note is waiting, so the Inbox cannot lose its name or vanish.
pub(crate) fn has_pending(conn: &Connection) -> Result<bool> {
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM pages WHERE inbox_pending = 1 AND deleted_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    Ok(count > 0)
}

/// Waiting items the owner can see: pending notes plus suggestions whose
/// target page is still live. A suggestion against a trashed page is not
/// listed for review, so it must not hold the Inbox full either.
fn waiting_count(conn: &Connection) -> Result<i64> {
    let notes: i64 = conn.query_row(
        "SELECT count(*) FROM pages WHERE inbox_pending = 1 AND deleted_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    let suggestions: i64 = conn.query_row(
        "SELECT count(*) FROM inbox_suggestions s
         JOIN pages p ON p.id = s.target_page_id
         WHERE p.deleted_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    Ok(notes + suggestions)
}

/// The same count, narrowed to the items one app wrote.
fn waiting_from(conn: &Connection, app: &str) -> Result<i64> {
    let notes: i64 = conn.query_row(
        "SELECT count(*) FROM pages
         WHERE inbox_pending = 1 AND deleted_at IS NULL AND origin_app = ?1",
        [app],
        |r| r.get(0),
    )?;
    let suggestions: i64 = conn.query_row(
        "SELECT count(*) FROM inbox_suggestions s
         JOIN pages p ON p.id = s.target_page_id
         WHERE p.deleted_at IS NULL AND s.origin_app = ?1",
        [app],
        |r| r.get(0),
    )?;
    Ok(notes + suggestions)
}

fn inbox_root_id(conn: &Connection) -> Result<Option<Uuid>> {
    let stored: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            [SETTINGS_INBOX_PAGE],
            |r| r.get(0),
        )
        .optional()?;
    Ok(stored
        .as_deref()
        .and_then(|text| Uuid::parse_str(text).ok()))
}

fn page_is_live(conn: &Connection, page_id: Uuid) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM pages WHERE id = ?1 AND deleted_at IS NULL)",
        [page_id.to_string()],
        |r| r.get(0),
    )?)
}

/// The writing app's name, trimmed and size-checked.
fn clean_app(app: &str) -> Result<String> {
    let app = app.trim();
    if app.is_empty() {
        return Err(Error::InvalidInput("an app name is required".into()));
    }
    if app.chars().count() > MAX_INBOX_APP_CHARS {
        return Err(Error::InvalidInput(format!(
            "the app name is longer than {MAX_INBOX_APP_CHARS} characters"
        )));
    }
    if app.chars().any(char::is_control) {
        return Err(Error::InvalidInput(
            "the app name contains control characters".into(),
        ));
    }
    Ok(app.to_owned())
}

fn check_body(markdown: &str) -> Result<()> {
    if markdown.len() > MAX_INBOX_BODY_BYTES {
        return Err(Error::InvalidInput(format!(
            "the note is larger than {MAX_INBOX_BODY_BYTES} bytes"
        )));
    }
    Ok(())
}

/// A `[[link]]` written by an app points at the first live page with that
/// title, as the editor's own page links do.
fn resolve_named_page(conn: &Connection, name: &str) -> Option<Uuid> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    conn.query_row(
        "SELECT id FROM pages WHERE title = ?1 AND deleted_at IS NULL ORDER BY id LIMIT 1",
        [name],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .and_then(|text| Uuid::parse_str(&text).ok())
}

fn ensure_pending(conn: &Connection, page_id: Uuid) -> Result<()> {
    let pending: bool = conn.query_row(
        "SELECT EXISTS (
             SELECT 1 FROM pages
             WHERE id = ?1 AND inbox_pending = 1 AND deleted_at IS NULL)",
        [page_id.to_string()],
        |r| r.get(0),
    )?;
    if pending {
        Ok(())
    } else {
        Err(Error::PageNotFound(page_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::{self, KdfParams};
    use secrecy::SecretString;
    use std::path::Path;

    const PASS: &str = "correct horse battery";

    fn open(dir: &Path) -> Workspace {
        let pass = SecretString::from(PASS.to_owned());
        if vault::exists(dir) {
            Workspace::open(vault::unlock(dir, &pass).unwrap()).unwrap()
        } else {
            Workspace::create_with_params(dir, &pass, KdfParams::OWASP_MIN).unwrap()
        }
    }

    /// Simulate a note waiting in the Inbox, as the door will write it once the
    /// Markdown converter lands.
    fn waiting_note(ws: &mut Workspace, title: &str, app: &str) -> Uuid {
        let root = ws.ensure_inbox().unwrap();
        let note = ws.create_page(title, None, Some(root)).unwrap();
        ws.store()
            .conn()
            .execute(
                "UPDATE pages SET origin_app = ?2, inbox_pending = 1 WHERE id = ?1",
                params![note.id.to_string(), app],
            )
            .unwrap();
        note.id
    }

    /// Put `count` waiting notes from one app into the Inbox, the cheap way:
    /// the cap only looks at the rows, not at how they got there.
    fn fill_notes(ws: &mut Workspace, app: &str, count: i64) {
        for i in 0..count {
            waiting_note(ws, &format!("{app} note {i}"), app);
        }
    }

    #[test]
    fn inbox_is_created_once_pinned_and_reused() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let first = ws.ensure_inbox().unwrap();
        assert_eq!(ws.ensure_inbox().unwrap(), first);
        let inbox = ws
            .list_pages()
            .unwrap()
            .into_iter()
            .find(|p| p.id == first)
            .unwrap();
        assert_eq!(inbox.title, INBOX_TITLE);
        assert!(inbox.pinned);
        assert_eq!(ws.inbox_count().unwrap(), 0);
        assert!(ws.list_inbox().unwrap().is_empty());
    }

    #[test]
    fn a_missing_inbox_is_created_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let first = ws.ensure_inbox().unwrap();
        // Empty, so the guard allows it to be trashed.
        ws.trash_page(first).unwrap();
        let second = ws.ensure_inbox().unwrap();
        assert_ne!(second, first);
        let inbox = ws
            .list_pages()
            .unwrap()
            .into_iter()
            .find(|p| p.id == second)
            .unwrap();
        assert_eq!(inbox.title, INBOX_TITLE);
    }

    #[test]
    fn keep_files_the_note_and_keeps_its_origin() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let folder = ws.create_page("School", None, None).unwrap();
        let note = waiting_note(&mut ws, "Chem summary", "Claude Code");
        assert_eq!(ws.inbox_count().unwrap(), 1);
        let listed = ws.list_inbox().unwrap();
        assert_eq!(listed[0].page.id, note);
        assert_eq!(listed[0].origin_app, "Claude Code");

        ws.keep_inbox_item(note, Some(folder.id)).unwrap();
        assert_eq!(ws.inbox_count().unwrap(), 0);
        assert!(ws.list_inbox().unwrap().is_empty());
        let kept = ws
            .list_pages()
            .unwrap()
            .into_iter()
            .find(|p| p.id == note)
            .unwrap();
        assert_eq!(kept.parent_id, Some(folder.id));
        let origins = ws.page_origins().unwrap();
        assert_eq!(origins.len(), 1);
        assert_eq!(origins[0].page_id, note);
        assert_eq!(origins[0].app, "Claude Code");
    }

    #[test]
    fn keeping_at_the_top_level_works() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let note = waiting_note(&mut ws, "Idea", "Scratch");
        ws.keep_inbox_item(note, None).unwrap();
        let kept = ws
            .list_pages()
            .unwrap()
            .into_iter()
            .find(|p| p.id == note)
            .unwrap();
        assert_eq!(kept.parent_id, None);
    }

    #[test]
    fn a_note_cannot_be_filed_into_the_inbox_itself() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let note = waiting_note(&mut ws, "Idea", "Scratch");
        let root = ws.ensure_inbox().unwrap();
        assert!(matches!(
            ws.keep_inbox_item(note, Some(root)),
            Err(Error::InvalidInput(_))
        ));
        assert_eq!(ws.inbox_count().unwrap(), 1);
    }

    #[test]
    fn discard_sends_the_note_to_the_trash() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let note = waiting_note(&mut ws, "Spam", "Some App");
        ws.discard_inbox_item(note).unwrap();
        assert_eq!(ws.inbox_count().unwrap(), 0);
        assert!(ws.list_inbox().unwrap().is_empty());
        assert_eq!(ws.list_trash().unwrap()[0].id, note);
        // Restoring it later gives an ordinary page, not a waiting note.
        ws.restore_page(note).unwrap();
        assert_eq!(ws.inbox_count().unwrap(), 0);
        assert!(ws.list_pages().unwrap().iter().any(|p| p.id == note));
    }

    #[test]
    fn the_inbox_cannot_be_trashed_or_renamed_while_it_holds_notes() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let note = waiting_note(&mut ws, "Waiting", "Claude Code");
        let root = ws.ensure_inbox().unwrap();
        assert!(matches!(ws.trash_page(root), Err(Error::InvalidInput(_))));
        assert!(matches!(
            ws.rename_page(root, "Elsewhere"),
            Err(Error::InvalidInput(_))
        ));
        // Once the note is handled, the guard is gone.
        ws.keep_inbox_item(note, None).unwrap();
        ws.rename_page(root, "Inbox again").unwrap();
    }

    #[test]
    fn keeping_or_discarding_something_not_waiting_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let page = ws.create_page("Ordinary", None, None).unwrap();
        assert!(matches!(
            ws.keep_inbox_item(page.id, None),
            Err(Error::PageNotFound(_))
        ));
        assert!(matches!(
            ws.discard_inbox_item(page.id),
            Err(Error::PageNotFound(_))
        ));
    }

    #[test]
    fn note_with_no_content_still_loads_as_a_page() {
        // The empty Yjs document rule the editor relies on.
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let note = waiting_note(&mut ws, "Empty", "Claude Code");
        assert!(ws.load_page(note).is_ok());
    }

    #[test]
    fn add_to_inbox_turns_markdown_into_a_waiting_page() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let page = ws
            .add_to_inbox("Chem summary", "## Facts\n\n- one\n- two", "Claude Code")
            .unwrap();
        assert_eq!(page.title, "Chem summary");
        assert_eq!(ws.inbox_count().unwrap(), 1);
        let listed = ws.list_inbox().unwrap();
        assert_eq!(listed[0].page.id, page.id);
        assert_eq!(listed[0].origin_app, "Claude Code");
        let text = ws.page_plain_text(page.id).unwrap();
        assert!(text.contains("Facts"), "{text}");
        assert!(text.contains("one"), "{text}");
        assert!(text.contains("two"), "{text}");
    }

    #[test]
    fn add_to_inbox_rejects_bad_input() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        assert!(matches!(
            ws.add_to_inbox("T", "text", "   "),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            ws.add_to_inbox("T", "text", &"a".repeat(MAX_INBOX_APP_CHARS + 1)),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            ws.add_to_inbox("T", "text", "bad\napp"),
            Err(Error::InvalidInput(_))
        ));
        let big = "x".repeat(MAX_INBOX_BODY_BYTES + 1);
        assert!(matches!(
            ws.add_to_inbox("T", &big, "App"),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            ws.add_to_inbox(&"t".repeat(300), "text", "App"),
            Err(Error::InvalidInput(_))
        ));
        assert_eq!(ws.inbox_count().unwrap(), 0);
    }

    #[test]
    fn the_inbox_refuses_more_than_its_total_limit() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        // Three apps fill the shared Inbox without any of them going over its
        // own share.
        fill_notes(&mut ws, "One", MAX_INBOX_WAITING_PER_APP);
        fill_notes(&mut ws, "Two", MAX_INBOX_WAITING_PER_APP);
        fill_notes(
            &mut ws,
            "Three",
            MAX_INBOX_WAITING - 2 * MAX_INBOX_WAITING_PER_APP,
        );
        assert_eq!(ws.inbox_count().unwrap(), MAX_INBOX_WAITING);

        let error = ws.add_to_inbox("One too many", "text", "Four").unwrap_err();
        assert!(
            matches!(&error, Error::InboxFull(message) if message.contains("review the Inbox")),
            "{error}"
        );
        assert_eq!(ws.inbox_count().unwrap(), MAX_INBOX_WAITING);

        // A suggested edit waits in the same Inbox, so it is refused too.
        let target = ws.create_page("Target", None, None).unwrap();
        assert!(matches!(
            ws.suggest_edit(target.id, "text", "Four"),
            Err(Error::InboxFull(_))
        ));
    }

    #[test]
    fn one_app_cannot_take_more_than_its_share() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        fill_notes(&mut ws, "Busy App", MAX_INBOX_WAITING_PER_APP);

        let error = ws
            .add_to_inbox("Over the share", "text", "Busy App")
            .unwrap_err();
        assert!(
            matches!(&error, Error::InboxFull(message)
                if message.contains("Busy App") && message.contains("review the Inbox")),
            "{error}"
        );

        // Another app still has room in the shared Inbox.
        ws.add_to_inbox("From elsewhere", "text", "Patient App")
            .unwrap();

        // Suggestions count against the share as well as notes.
        let target = ws.create_page("Target", None, None).unwrap();
        assert!(matches!(
            ws.suggest_edit(target.id, "text", "Busy App"),
            Err(Error::InboxFull(_))
        ));
        assert_eq!(ws.inbox_count().unwrap(), MAX_INBOX_WAITING_PER_APP + 1);
    }

    #[test]
    fn keeping_or_discarding_frees_a_slot() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        fill_notes(&mut ws, "Busy App", MAX_INBOX_WAITING_PER_APP);
        assert!(matches!(
            ws.add_to_inbox("Refused", "text", "Busy App"),
            Err(Error::InboxFull(_))
        ));

        // Keeping a note frees its slot.
        let kept = ws.list_inbox().unwrap()[0].page.id;
        ws.keep_inbox_item(kept, None).unwrap();
        ws.add_to_inbox("After a keep", "text", "Busy App").unwrap();
        assert_eq!(ws.inbox_count().unwrap(), MAX_INBOX_WAITING_PER_APP);

        // So does discarding one.
        let discarded = ws.list_inbox().unwrap()[0].page.id;
        ws.discard_inbox_item(discarded).unwrap();
        ws.add_to_inbox("After a discard", "text", "Busy App")
            .unwrap();
        assert_eq!(ws.inbox_count().unwrap(), MAX_INBOX_WAITING_PER_APP);
    }

    #[test]
    fn a_suggestion_whose_page_was_trashed_stops_counting() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let page = ws.create_page("Notes", None, None).unwrap();
        let original = crate::domain::markdown_to_page("one", &|_| None).unwrap();
        ws.append_update(page.id, &original).unwrap();
        ws.suggest_edit(page.id, "two", "Claude Code").unwrap();
        assert_eq!(ws.inbox_count().unwrap(), 1);

        // The owner trashes the target, so the suggestion can no longer be
        // reviewed; it must not hold a slot in the Inbox.
        ws.trash_page(page.id).unwrap();
        assert_eq!(ws.inbox_count().unwrap(), 0);
        assert!(ws.list_suggestions().unwrap().is_empty());
    }

    #[test]
    fn a_suggestion_shows_the_difference_and_accepting_replaces_the_body() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let page = ws.create_page("Notes", None, None).unwrap();
        let original = crate::domain::markdown_to_page("one\n\ntwo", &|_| None).unwrap();
        ws.append_update(page.id, &original).unwrap();

        let id = ws
            .suggest_edit(page.id, "one\n\nthree", "Claude Code")
            .unwrap();
        assert_eq!(ws.inbox_count().unwrap(), 1);
        let listed = ws.list_suggestions().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, id);
        assert_eq!(listed[0].target_page_id, page.id);
        assert_eq!(listed[0].origin_app, "Claude Code");
        assert!(!listed[0].page_changed);
        assert!(listed[0].base.contains("two"), "{}", listed[0].base);
        assert!(listed[0].proposal.contains("three"));

        let outcome = ws.accept_suggestion(id, false).unwrap();
        assert!(outcome.applied);
        assert!(!outcome.page_changed);
        assert_eq!(ws.inbox_count().unwrap(), 0);
        let body = ws.page_markdown(page.id, &|_| None).unwrap();
        assert!(body.contains("three"), "{body}");
        assert!(!body.contains("two"), "{body}");
        // It is a normal update: the page's content is readable from state,
        // not from a rewritten row.
        let state = ws.load_page(page.id).unwrap().state;
        assert!(!state.is_empty());
    }

    #[test]
    fn accepting_a_stale_suggestion_waits_for_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let page = ws.create_page("Notes", None, None).unwrap();
        let original = crate::domain::markdown_to_page("one", &|_| None).unwrap();
        ws.append_update(page.id, &original).unwrap();
        let id = ws.suggest_edit(page.id, "two", "Claude Code").unwrap();

        // The page changes after the suggestion was made.
        ws.rename_page(page.id, "Renamed").unwrap();
        let stalled = ws.accept_suggestion(id, false).unwrap();
        assert!(!stalled.applied);
        assert!(stalled.page_changed);
        assert!(!ws
            .page_markdown(page.id, &|_| None)
            .unwrap()
            .contains("two"));

        // Forcing applies it.
        let forced = ws.accept_suggestion(id, true).unwrap();
        assert!(forced.applied);
        assert!(forced.page_changed);
        let body = ws.page_markdown(page.id, &|_| None).unwrap();
        assert!(body.contains("two"), "{body}");
        assert_eq!(ws.inbox_count().unwrap(), 0);
    }

    #[test]
    fn rejecting_a_suggestion_leaves_the_page_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        let page = ws.create_page("Notes", None, None).unwrap();
        let original = crate::domain::markdown_to_page("one", &|_| None).unwrap();
        ws.append_update(page.id, &original).unwrap();
        let id = ws.suggest_edit(page.id, "two", "Claude Code").unwrap();

        ws.reject_suggestion(id).unwrap();
        assert_eq!(ws.inbox_count().unwrap(), 0);
        assert!(ws.list_suggestions().unwrap().is_empty());
        let body = ws.page_markdown(page.id, &|_| None).unwrap();
        assert!(body.contains("one"));
        assert!(!body.contains("two"));
        // A second reject finds nothing to do.
        assert!(matches!(
            ws.reject_suggestion(id),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn a_suggestion_needs_a_live_target_page() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        assert!(matches!(
            ws.suggest_edit(Uuid::now_v7(), "text", "App"),
            Err(Error::PageNotFound(_))
        ));
        assert_eq!(ws.inbox_count().unwrap(), 0);
    }
}
