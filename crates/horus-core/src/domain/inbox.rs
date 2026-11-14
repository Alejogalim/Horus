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

use super::{parse_uuid, summary_from_row, PageSummary, Workspace, PAGE_COLUMNS};
use crate::{Error, Result};

/// Title of the page that holds waiting notes.
pub const INBOX_TITLE: &str = "Inbox";
/// `settings` key holding the inbox page's id.
const SETTINGS_INBOX_PAGE: &str = "inbox.page_id";
/// Longest app name accepted on a note; it is shown as a badge.
pub const MAX_INBOX_APP_CHARS: usize = 64;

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
    /// sidebar hides the number when this is 0.
    pub fn inbox_count(&self) -> Result<i64> {
        let notes: i64 = self.store.conn().query_row(
            "SELECT count(*) FROM pages WHERE inbox_pending = 1 AND deleted_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        let suggestions: i64 =
            self.store
                .conn()
                .query_row("SELECT count(*) FROM inbox_suggestions", [], |r| r.get(0))?;
        Ok(notes + suggestions)
    }

    /// Notes waiting in the Inbox, oldest first.
    pub fn list_inbox(&self) -> Result<Vec<InboxNote>> {
        let mut stmt = self.store.conn().prepare(&format!(
            "SELECT {PAGE_COLUMNS}, origin_app FROM pages
             WHERE inbox_pending = 1 AND deleted_at IS NULL
             ORDER BY created_at, id"
        ))?;
        let rows = stmt.query_map([], |r| {
            Ok(InboxNote {
                page: summary_from_row(r)?,
                origin_app: r.get::<_, Option<String>>(8)?.unwrap_or_default(),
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
    use yrs::updates::decoder::Decode;
    use yrs::{Doc, Transact};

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
        let state = ws.load_page(note).unwrap().state;
        let doc = Doc::new();
        doc.transact_mut()
            .apply_update(yrs::Update::decode_v1(&state).unwrap())
            .unwrap();
    }
}
