//! Plain project content: notes, tags, links, tours, pending tours and the
//! activity an app leaves behind.
//!
//! Every write records the app that made it and the time, so the graph can
//! mark what an agent changed and the side panel can say what it learned.

use rusqlite::params;
use serde::Serialize;
use uuid::Uuid;

use super::tours::{clean_tour, TourStop};
use super::{now_ms, ProjectStore};
use crate::{Error, Result};

/// Largest Markdown note an app may write.
pub const MAX_NOTE_BYTES: usize = 256 * 1024;
/// Longest note title, in characters.
pub const MAX_NOTE_TITLE_CHARS: usize = 200;
/// Most plain notes one project may hold, and in total.
pub const MAX_NOTES_PER_PROJECT: i64 = 2_000;
pub const MAX_NOTES_TOTAL: i64 = 20_000;
/// Most tours one project may hold, and in total.
pub const MAX_TOURS_PER_PROJECT: i64 = 100;
pub const MAX_TOURS_TOTAL: i64 = 1_000;
/// Most tags one project may carry.
pub const MAX_TAGS_PER_PROJECT: usize = 2_000;
/// Most hand-made links one project may carry.
pub const MAX_LINKS_PER_PROJECT: usize = 2_000;
/// Most tours waiting for review, per project and in total.
pub const MAX_PENDING_TOURS_PER_PROJECT: i64 = 50;
pub const MAX_PENDING_TOURS: i64 = 200;
/// Most steps one tour may carry.
pub const MAX_TOUR_STEPS: usize = 200;
/// Longest sentence one tour step may carry.
pub const MAX_TOUR_STEP_CHARS: usize = super::tours::MAX_STEP_CHARS;
/// Activity rows kept per project; older ones are trimmed as new ones land.
pub const MAX_ACTIVITY_KEPT: i64 = 2_000;

/// Who made a write. The owner's own edits carry no origin.
#[derive(Debug, Clone, Copy)]
pub struct Origin<'a> {
    pub id: Uuid,
    pub name: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectNote {
    pub id: Uuid,
    pub project_id: Uuid,
    pub title: String,
    pub markdown: String,
    /// The app that wrote it, when an agent did.
    pub origin_app: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectTag {
    pub project_id: Uuid,
    /// A node reference: `project`, `folder:<rel>`, `file:<rel>`, `note:<id>`
    /// or `tour:<id>`.
    pub target: String,
    pub tag: String,
    pub origin_app: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectLink {
    pub id: Uuid,
    pub project_id: Uuid,
    pub source: String,
    pub target: String,
    pub origin_app: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TourStep {
    pub position: i64,
    /// Relative to the project folder, `/` separated.
    pub path: String,
    pub note: String,
    pub origin_app: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Tour {
    pub id: Uuid,
    pub project_id: Uuid,
    pub title: String,
    pub origin_app: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub steps: Vec<TourStep>,
}

impl Tour {
    /// The stops in the shape the Map follows.
    pub fn stops(&self) -> Vec<TourStop> {
        self.steps
            .iter()
            .map(|step| TourStop {
                path: step.path.clone(),
                text: step.note.clone(),
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PendingTour {
    pub id: Uuid,
    pub project_id: Uuid,
    pub project_name: String,
    pub title: String,
    pub origin_app: String,
    pub created_at: i64,
    pub steps: Vec<TourStop>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActivityEntry {
    pub id: Uuid,
    pub project_id: Uuid,
    pub app_id: String,
    pub app_name: String,
    /// note | tag | link | tour | tour_step | draft_tour
    pub kind: String,
    /// The graph node the app touched.
    pub target: String,
    /// A short readable label for the side panel.
    pub label: String,
    pub at: i64,
}

/// What each app added to a project, for the side panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppSummary {
    pub app_name: String,
    pub notes: i64,
    pub tags: i64,
    pub links: i64,
    pub tour_steps: i64,
}

fn parse_uuid_column(column: usize, text: &str) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(text).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(e))
    })
}

/// The graph node a stored target stands for.
pub fn target_node(project_id: Uuid, target: &str) -> String {
    if target == "project" {
        return format!("p:{project_id}");
    }
    if let Some(rest) = target
        .strip_prefix("folder:")
        .or_else(|| target.strip_prefix("file:"))
    {
        return format!("f:{project_id}:{rest}");
    }
    if let Some(id) = target.strip_prefix("note:") {
        return format!("n:{id}");
    }
    if let Some(id) = target.strip_prefix("tour:") {
        return format!("tr:{id}");
    }
    // Unknown shapes are kept as they are; the graph simply drops them.
    target.to_owned()
}

/// A note title from the first useful line of its Markdown.
pub fn note_title(markdown: &str) -> String {
    for line in markdown.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let line = line.trim_start_matches('#').trim();
        let line = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .unwrap_or(line)
            .trim();
        if line.is_empty() {
            continue;
        }
        return line.chars().take(MAX_NOTE_TITLE_CHARS).collect();
    }
    "Note".to_owned()
}

fn clean_tag(tag: &str) -> Result<String> {
    let tag = tag.trim().trim_start_matches('#').to_lowercase();
    if tag.is_empty() || tag.chars().count() > 40 || tag.chars().any(char::is_control) {
        return Err(Error::InvalidInput("that is not a usable tag".into()));
    }
    Ok(tag)
}

impl ProjectStore {
    /// Check and normalise a project node reference.
    ///
    /// The path part of a folder or file target is checked against the project
    /// root: it must stay inside it and, when the folder is on this device,
    /// name something that exists.
    pub fn normalise_target(&self, project_id: Uuid, raw: &str) -> Result<String> {
        let raw = raw.trim();
        if raw == "project" {
            return Ok("project".to_owned());
        }
        if let Some(rest) = raw.strip_prefix("folder:") {
            let rel = Self::validate_rel_path(rest)?;
            if rel.is_empty() {
                return Ok("project".to_owned());
            }
            self.resolve_inside(project_id, &rel, true)?;
            return Ok(format!("folder:{rel}"));
        }
        if let Some(rest) = raw.strip_prefix("file:") {
            let rel = Self::validate_rel_path(rest)?;
            if rel.is_empty() {
                return Err(Error::InvalidInput(
                    "that is not a file in this project".into(),
                ));
            }
            self.resolve_inside(project_id, &rel, false)?;
            return Ok(format!("file:{rel}"));
        }
        if let Some(rest) = raw.strip_prefix("note:") {
            let id = Uuid::parse_str(rest.trim())
                .map_err(|_| Error::InvalidInput("that is not a note id".into()))?;
            return Ok(format!("note:{id}"));
        }
        if let Some(rest) = raw.strip_prefix("tour:") {
            let id = Uuid::parse_str(rest.trim())
                .map_err(|_| Error::InvalidInput("that is not a tour id".into()))?;
            return Ok(format!("tour:{id}"));
        }
        Err(Error::InvalidInput(
            "a target is `project`, `folder:<path>`, `file:<path>`, `note:<id>` or `tour:<id>`"
                .into(),
        ))
    }

    pub fn notes(&self, project_id: Uuid) -> Result<Vec<ProjectNote>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, title, markdown, origin_app, created_at, updated_at
             FROM project_notes WHERE project_id = ?1 ORDER BY updated_at DESC, id",
        )?;
        let rows = stmt.query_map([project_id.to_string()], |r| {
            let id: String = r.get(0)?;
            let project: String = r.get(1)?;
            Ok(ProjectNote {
                id: parse_uuid_column(0, &id)?,
                project_id: parse_uuid_column(1, &project)?,
                title: r.get(2)?,
                markdown: r.get(3)?,
                origin_app: r.get(4)?,
                created_at: r.get(5)?,
                updated_at: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Store a plain Markdown note in the project. An agent's note records the
    /// app; the owner's own note passes `None`.
    pub fn add_note(
        &mut self,
        project_id: Uuid,
        markdown: &str,
        origin: Option<Origin<'_>>,
    ) -> Result<ProjectNote> {
        super::folders::ensure_project(self.conn(), project_id)?;
        if markdown.trim().is_empty() {
            return Err(Error::InvalidInput("a note needs some text".into()));
        }
        if markdown.len() > MAX_NOTE_BYTES {
            return Err(Error::ProjectFull(format!(
                "the note is larger than {} KB",
                MAX_NOTE_BYTES / 1024
            )));
        }
        let mine: i64 = self.conn.query_row(
            "SELECT count(*) FROM project_notes WHERE project_id = ?1",
            [project_id.to_string()],
            |r| r.get(0),
        )?;
        if mine >= MAX_NOTES_PER_PROJECT {
            return Err(Error::ProjectFull(format!(
                "this project already holds {MAX_NOTES_PER_PROJECT} notes; delete one before adding another"
            )));
        }
        let total: i64 = self
            .conn
            .query_row("SELECT count(*) FROM project_notes", [], |r| r.get(0))?;
        if total >= MAX_NOTES_TOTAL {
            return Err(Error::ProjectFull(format!(
                "Horus is holding {MAX_NOTES_TOTAL} project notes in total; delete some before adding another"
            )));
        }
        let title = note_title(markdown);
        let id = Uuid::now_v7();
        let now = now_ms();
        self.conn.execute(
            "INSERT INTO project_notes
             (id, project_id, title, markdown, origin_app, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![
                id.to_string(),
                project_id.to_string(),
                title,
                markdown,
                origin.map(|origin| origin.name),
                now
            ],
        )?;
        self.record_write(project_id, origin, "note", &format!("n:{id}"), &title, now)?;
        Ok(ProjectNote {
            id,
            project_id,
            title,
            markdown: markdown.to_owned(),
            origin_app: origin.map(|origin| origin.name.to_owned()),
            created_at: now,
            updated_at: now,
        })
    }

    pub fn tags(&self, project_id: Uuid) -> Result<Vec<ProjectTag>> {
        let mut stmt = self.conn.prepare(
            "SELECT project_id, target, tag, origin_app, created_at
             FROM project_tags WHERE project_id = ?1 ORDER BY tag, target",
        )?;
        let rows = stmt.query_map([project_id.to_string()], |r| {
            let project: String = r.get(0)?;
            Ok(ProjectTag {
                project_id: parse_uuid_column(0, &project)?,
                target: r.get(1)?,
                tag: r.get(2)?,
                origin_app: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn add_tag(
        &mut self,
        project_id: Uuid,
        target: &str,
        tag: &str,
        origin: Option<Origin<'_>>,
    ) -> Result<ProjectTag> {
        super::folders::ensure_project(self.conn(), project_id)?;
        let target = self.normalise_target(project_id, target)?;
        let tag = clean_tag(tag)?;
        let count: i64 = self.conn.query_row(
            "SELECT count(*) FROM project_tags WHERE project_id = ?1",
            [project_id.to_string()],
            |r| r.get(0),
        )?;
        let already: bool = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM project_tags
             WHERE project_id = ?1 AND target = ?2 AND tag = ?3)",
            params![project_id.to_string(), target, tag],
            |r| r.get(0),
        )?;
        if !already && count >= MAX_TAGS_PER_PROJECT as i64 {
            return Err(Error::ProjectFull(format!(
                "this project already holds {MAX_TAGS_PER_PROJECT} tags"
            )));
        }
        let now = now_ms();
        self.conn.execute(
            "INSERT INTO project_tags (project_id, target, tag, origin_app, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(project_id, target, tag) DO UPDATE SET origin_app = excluded.origin_app",
            params![
                project_id.to_string(),
                target,
                tag,
                origin.map(|origin| origin.name),
                now
            ],
        )?;
        let node = target_node(project_id, &target);
        self.record_write(project_id, origin, "tag", &node, &format!("#{tag}"), now)?;
        Ok(ProjectTag {
            project_id,
            target,
            tag,
            origin_app: origin.map(|origin| origin.name.to_owned()),
            created_at: now,
        })
    }

    pub fn links(&self, project_id: Uuid) -> Result<Vec<ProjectLink>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, source, target, origin_app, created_at
             FROM project_links WHERE project_id = ?1 ORDER BY created_at, id",
        )?;
        let rows = stmt.query_map([project_id.to_string()], |r| {
            let id: String = r.get(0)?;
            let project: String = r.get(1)?;
            Ok(ProjectLink {
                id: parse_uuid_column(0, &id)?,
                project_id: parse_uuid_column(1, &project)?,
                source: r.get(2)?,
                target: r.get(3)?,
                origin_app: r.get(4)?,
                created_at: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// The owner's note, optionally about one folder or file of the project.
    /// `about` uses the target syntax (`folder:<path>`, `file:<path>`,
    /// `project`); a path that is not inside the project is refused, so the
    /// note is never saved without the link the owner asked for.
    pub fn add_note_about(
        &mut self,
        project_id: Uuid,
        markdown: &str,
        about: Option<&str>,
    ) -> Result<ProjectNote> {
        let target = match about.map(str::trim).filter(|raw| !raw.is_empty()) {
            Some(raw) => Some(self.normalise_target(project_id, raw)?),
            None => None,
        };
        let note = self.add_note(project_id, markdown, None)?;
        if let Some(target) = target.filter(|target| target != "project") {
            self.add_link(project_id, &format!("note:{}", note.id), &target, None)?;
        }
        Ok(note)
    }

    pub fn add_link(
        &mut self,
        project_id: Uuid,
        source: &str,
        target: &str,
        origin: Option<Origin<'_>>,
    ) -> Result<ProjectLink> {
        super::folders::ensure_project(self.conn(), project_id)?;
        let source = self.normalise_target(project_id, source)?;
        let target = self.normalise_target(project_id, target)?;
        if source == target {
            return Err(Error::InvalidInput(
                "a link needs two different things".into(),
            ));
        }
        let count: i64 = self.conn.query_row(
            "SELECT count(*) FROM project_links WHERE project_id = ?1",
            [project_id.to_string()],
            |r| r.get(0),
        )?;
        let already: bool = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM project_links
             WHERE project_id = ?1 AND source = ?2 AND target = ?3)",
            params![project_id.to_string(), source, target],
            |r| r.get(0),
        )?;
        if !already && count >= MAX_LINKS_PER_PROJECT as i64 {
            return Err(Error::ProjectFull(format!(
                "this project already holds {MAX_LINKS_PER_PROJECT} links"
            )));
        }
        let id = Uuid::now_v7();
        let now = now_ms();
        self.conn.execute(
            "INSERT INTO project_links (id, project_id, source, target, origin_app, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(project_id, source, target) DO NOTHING",
            params![
                id.to_string(),
                project_id.to_string(),
                source,
                target,
                origin.map(|origin| origin.name),
                now
            ],
        )?;
        let node = target_node(project_id, &source);
        self.record_write(project_id, origin, "link", &node, &source, now)?;
        Ok(ProjectLink {
            id,
            project_id,
            source,
            target,
            origin_app: origin.map(|origin| origin.name.to_owned()),
            created_at: now,
        })
    }

    pub fn tours(&self, project_id: Uuid) -> Result<Vec<Tour>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, title, origin_app, created_at, updated_at
             FROM tours WHERE project_id = ?1 AND deleted_at IS NULL
             ORDER BY updated_at DESC, id",
        )?;
        let rows = stmt.query_map([project_id.to_string()], |r| {
            let id: String = r.get(0)?;
            let project: String = r.get(1)?;
            Ok(Tour {
                id: parse_uuid_column(0, &id)?,
                project_id: parse_uuid_column(1, &project)?,
                title: r.get(2)?,
                origin_app: r.get(3)?,
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
                steps: Vec::new(),
            })
        })?;
        let mut tours = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        for tour in &mut tours {
            tour.steps = self.tour_steps(tour.id)?;
        }
        Ok(tours)
    }

    pub fn tour_steps(&self, tour_id: Uuid) -> Result<Vec<TourStep>> {
        let mut stmt = self.conn.prepare(
            "SELECT position, path, note, origin_app, created_at
             FROM tour_steps WHERE tour_id = ?1 ORDER BY position",
        )?;
        let rows = stmt.query_map([tour_id.to_string()], |r| {
            Ok(TourStep {
                position: r.get(0)?,
                path: r.get(1)?,
                note: r.get(2)?,
                origin_app: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Store a complete tour, checked the same way every write is.
    pub fn add_tour(
        &mut self,
        project_id: Uuid,
        title: &str,
        steps: Vec<TourStop>,
        origin: Option<Origin<'_>>,
    ) -> Result<Tour> {
        super::folders::ensure_project(self.conn(), project_id)?;
        self.check_tour_caps(project_id)?;
        if steps.len() > MAX_TOUR_STEPS {
            return Err(Error::ProjectFull(format!(
                "a tour carries at most {MAX_TOUR_STEPS} steps"
            )));
        }
        let (title, steps) = clean_tour(title, steps)?;
        for step in &steps {
            // The path must stay inside the project; a missing folder leaves
            // only the syntax check.
            self.resolve_any_inside(project_id, &step.path)?;
        }
        let now = now_ms();
        let tx = self.conn.transaction()?;
        let tour = insert_tour(
            &tx,
            project_id,
            &title,
            &steps,
            origin.map(|origin| origin.name),
            now,
        )?;
        tx.commit()?;
        self.record_write(
            project_id,
            origin,
            "tour",
            &format!("tr:{}", tour.id),
            &tour.title,
            now,
        )?;
        Ok(tour)
    }

    /// A project holds at most [`MAX_TOURS_PER_PROJECT`] tours, and Horus at
    /// most [`MAX_TOURS_TOTAL`]; beyond that the owner must remove one.
    fn check_tour_caps(&self, project_id: Uuid) -> Result<()> {
        let mine: i64 = self.conn.query_row(
            "SELECT count(*) FROM tours WHERE project_id = ?1 AND deleted_at IS NULL",
            [project_id.to_string()],
            |r| r.get(0),
        )?;
        if mine >= MAX_TOURS_PER_PROJECT {
            return Err(Error::ProjectFull(format!(
                "this project already holds {MAX_TOURS_PER_PROJECT} tours; delete one before adding another"
            )));
        }
        let total: i64 = self.conn.query_row(
            "SELECT count(*) FROM tours WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        if total >= MAX_TOURS_TOTAL {
            return Err(Error::ProjectFull(format!(
                "Horus is holding {MAX_TOURS_TOTAL} tours in total; delete some before adding another"
            )));
        }
        Ok(())
    }

    /// Find a tour by id or by title, within one project.
    pub fn find_tour(&self, project_id: Uuid, reference: &str) -> Result<Option<Tour>> {
        let reference = reference.trim();
        self.tours(project_id).map(|tours| {
            tours.into_iter().find(|tour| {
                tour.title.eq_ignore_ascii_case(reference) || tour.id.to_string() == reference
            })
        })
    }

    /// Append one step to a tour, creating the tour when it does not exist.
    pub fn add_tour_step(
        &mut self,
        project_id: Uuid,
        tour_reference: &str,
        path: &str,
        note: &str,
        origin: Option<Origin<'_>>,
    ) -> Result<Tour> {
        super::folders::ensure_project(self.conn(), project_id)?;
        let path = Self::validate_rel_path(path)?;
        if path.is_empty() {
            return Err(Error::InvalidInput("a tour step needs a path".into()));
        }
        self.resolve_any_inside(project_id, &path)?;
        let note = note.trim();
        if note.is_empty() {
            return Err(Error::InvalidInput("a tour step needs a sentence".into()));
        }
        if note.chars().count() > MAX_TOUR_STEP_CHARS {
            return Err(Error::InvalidInput(format!(
                "a tour step is longer than {MAX_TOUR_STEP_CHARS} characters"
            )));
        }
        let title = tour_reference.trim();
        if title.is_empty() {
            return Err(Error::InvalidInput(
                "say which tour this step belongs to".into(),
            ));
        }
        let now = now_ms();
        let existing = self.find_tour(project_id, title)?;
        let tour = match existing {
            Some(tour) => tour,
            None => self.add_tour(
                project_id,
                title,
                vec![TourStop {
                    path: path.clone(),
                    text: note.to_owned(),
                }],
                origin,
            )?,
        };
        if tour.steps.len() >= MAX_TOUR_STEPS {
            return Err(Error::ProjectFull(format!(
                "a tour carries at most {MAX_TOUR_STEPS} steps"
            )));
        }
        // The tour may have just been created with this very step.
        if tour
            .steps
            .iter()
            .any(|step| step.path == path && step.note == note)
        {
            return Ok(tour);
        }
        let position = tour
            .steps
            .iter()
            .map(|step| step.position)
            .max()
            .map_or(0, |last| last + 1);
        self.conn.execute(
            "INSERT INTO tour_steps (tour_id, position, path, note, origin_app, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                tour.id.to_string(),
                position,
                path,
                note,
                origin.map(|origin| origin.name),
                now
            ],
        )?;
        self.conn.execute(
            "UPDATE tours SET updated_at = ?2 WHERE id = ?1",
            params![tour.id.to_string(), now],
        )?;
        self.record_write(
            project_id,
            origin,
            "tour_step",
            &format!("f:{project_id}:{path}"),
            &format!("{} · {path}", tour.title),
            now,
        )?;
        self.find_tour(project_id, &tour.id.to_string())?
            .ok_or(Error::ProjectNotFound(project_id))
    }

    pub fn pending_tours(&self, project_id: Option<Uuid>) -> Result<Vec<PendingTour>> {
        let sql = "SELECT p.id, p.project_id, pr.name, p.title, p.origin_app, p.created_at, p.steps
                   FROM pending_tours p JOIN projects pr ON pr.id = p.project_id
                   WHERE (?1 IS NULL OR p.project_id = ?1)
                   ORDER BY p.created_at DESC, p.id";
        let mut stmt = self.conn.prepare(sql)?;
        let project = project_id.map(|id| id.to_string());
        let rows = stmt.query_map([project], |r| {
            let id: String = r.get(0)?;
            let project: String = r.get(1)?;
            let steps: String = r.get(6)?;
            Ok(PendingTour {
                id: parse_uuid_column(0, &id)?,
                project_id: parse_uuid_column(1, &project)?,
                project_name: r.get(2)?,
                title: r.get(3)?,
                origin_app: r.get(4)?,
                created_at: r.get(5)?,
                steps: serde_json::from_str(&steps).unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// A tour an agent drafted, waiting for the owner to accept or reject it.
    /// The same caps idea as the Inbox: a full queue refuses new drafts until
    /// the owner reviews one.
    pub fn draft_tour(
        &mut self,
        project_id: Uuid,
        title: &str,
        steps: Vec<TourStop>,
        origin: Origin<'_>,
    ) -> Result<PendingTour> {
        super::folders::ensure_project(self.conn(), project_id)?;
        if steps.len() > MAX_TOUR_STEPS {
            return Err(Error::ProjectFull(format!(
                "a tour carries at most {MAX_TOUR_STEPS} steps"
            )));
        }
        let (title, steps) = clean_tour(title, steps)?;
        for step in &steps {
            self.resolve_any_inside(project_id, &step.path)?;
        }
        let total: i64 = self
            .conn
            .query_row("SELECT count(*) FROM pending_tours", [], |r| r.get(0))?;
        if total >= MAX_PENDING_TOURS {
            return Err(Error::ProjectFull(format!(
                "Horus is holding {MAX_PENDING_TOURS} draft tours already. Open the Inbox and review them."
            )));
        }
        let mine: i64 = self.conn.query_row(
            "SELECT count(*) FROM pending_tours WHERE project_id = ?1",
            [project_id.to_string()],
            |r| r.get(0),
        )?;
        if mine >= MAX_PENDING_TOURS_PER_PROJECT {
            return Err(Error::ProjectFull(format!(
                "this project already has {MAX_PENDING_TOURS_PER_PROJECT} draft tours waiting for review"
            )));
        }
        let id = Uuid::now_v7();
        let now = now_ms();
        let json = serde_json::to_string(&steps)
            .map_err(|_| Error::InvalidInput("the tour steps could not be stored".into()))?;
        self.conn.execute(
            "INSERT INTO pending_tours (id, project_id, title, origin_app, steps, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id.to_string(),
                project_id.to_string(),
                title,
                origin.name,
                json,
                now
            ],
        )?;
        self.record_write(
            project_id,
            Some(origin),
            "draft_tour",
            &format!("pt:{id}"),
            &title,
            now,
        )?;
        let project_name = self.get_project(project_id)?.name;
        Ok(PendingTour {
            id,
            project_id,
            project_name,
            title,
            origin_app: origin.name.to_owned(),
            created_at: now,
            steps,
        })
    }

    /// Turn a draft into a real tour the owner can play. The tour is inserted
    /// and the draft is removed in one transaction, so a failure leaves the
    /// draft waiting instead of creating a tour twice. The draft's app stays on
    /// the accepted tour.
    pub fn accept_pending_tour(&mut self, id: Uuid) -> Result<Tour> {
        let pending = self
            .pending_tours(None)?
            .into_iter()
            .find(|pending| pending.id == id)
            .ok_or(Error::InvalidInput("no such draft tour".into()))?;
        super::folders::ensure_project(self.conn(), pending.project_id)?;
        self.check_tour_caps(pending.project_id)?;
        let now = now_ms();
        let tx = self.conn.transaction()?;
        let tour = insert_tour(
            &tx,
            pending.project_id,
            &pending.title,
            &pending.steps,
            Some(&pending.origin_app),
            now,
        )?;
        let removed = tx.execute("DELETE FROM pending_tours WHERE id = ?1", [id.to_string()])?;
        if removed == 0 {
            return Err(Error::InvalidInput("no such draft tour".into()));
        }
        tx.commit()?;
        Ok(tour)
    }

    pub fn reject_pending_tour(&mut self, id: Uuid) -> Result<()> {
        let removed = self
            .conn
            .execute("DELETE FROM pending_tours WHERE id = ?1", [id.to_string()])?;
        if removed == 0 {
            return Err(Error::InvalidInput("no such draft tour".into()));
        }
        Ok(())
    }

    /// What apps changed in a project, newest first.
    pub fn activity(
        &self,
        project_id: Option<Uuid>,
        since: Option<i64>,
    ) -> Result<Vec<ActivityEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, app_id, app_name, kind, target, label, at
             FROM project_activity
             WHERE (?1 IS NULL OR project_id = ?1) AND (?2 IS NULL OR at >= ?2)
             ORDER BY at DESC, id LIMIT 500",
        )?;
        let project = project_id.map(|id| id.to_string());
        let rows = stmt.query_map(params![project, since], |r| {
            let id: String = r.get(0)?;
            let project: String = r.get(1)?;
            Ok(ActivityEntry {
                id: parse_uuid_column(0, &id)?,
                project_id: parse_uuid_column(1, &project)?,
                app_id: r.get(2)?,
                app_name: r.get(3)?,
                kind: r.get(4)?,
                target: r.get(5)?,
                label: r.get(6)?,
                at: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// What each app added to a project, for the side panel.
    pub fn app_summaries(&self, project_id: Uuid) -> Result<Vec<AppSummary>> {
        let mut stmt = self.conn.prepare(
            "SELECT app_name,
                    SUM(kind = 'note'),
                    SUM(kind = 'tag'),
                    SUM(kind = 'link'),
                    SUM(kind = 'tour_step')
             FROM project_activity WHERE project_id = ?1
             GROUP BY app_name, app_id ORDER BY app_name",
        )?;
        let rows = stmt.query_map([project_id.to_string()], |r| {
            Ok(AppSummary {
                app_name: r.get(0)?,
                notes: r.get(1)?,
                tags: r.get(2)?,
                links: r.get(3)?,
                tour_steps: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    fn record_write(
        &self,
        project_id: Uuid,
        origin: Option<Origin<'_>>,
        kind: &str,
        target: &str,
        label: &str,
        now: i64,
    ) -> Result<()> {
        let Some(origin) = origin else {
            return Ok(());
        };
        self.conn.execute(
            "INSERT INTO project_activity (id, project_id, app_id, app_name, kind, target, label, at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                Uuid::now_v7().to_string(),
                project_id.to_string(),
                origin.id.to_string(),
                origin.name,
                kind,
                target,
                label,
                now
            ],
        )?;
        self.conn.execute(
            "DELETE FROM project_activity WHERE project_id = ?1 AND id NOT IN (
                 SELECT id FROM project_activity WHERE project_id = ?1
                 ORDER BY at DESC, id DESC LIMIT ?2
             )",
            params![project_id.to_string(), MAX_ACTIVITY_KEPT],
        )?;
        Ok(())
    }

    /// How many notes a project holds, for the cards.
    pub fn note_count(&self, project_id: Uuid) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT count(*) FROM project_notes WHERE project_id = ?1",
            [project_id.to_string()],
            |r| r.get(0),
        )?)
    }

    /// Whether a pending tour exists, for tests and the Inbox count.
    pub fn pending_tour_count(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT count(*) FROM pending_tours", [], |r| r.get(0))?)
    }
}

/// Insert one tour and its ordered steps inside an existing transaction.
fn insert_tour(
    tx: &rusqlite::Transaction<'_>,
    project_id: Uuid,
    title: &str,
    steps: &[TourStop],
    origin_app: Option<&str>,
    now: i64,
) -> Result<Tour> {
    let id = Uuid::now_v7();
    tx.execute(
        "INSERT INTO tours (id, project_id, title, origin_app, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![
            id.to_string(),
            project_id.to_string(),
            title,
            origin_app,
            now
        ],
    )?;
    for (position, step) in steps.iter().enumerate() {
        tx.execute(
            "INSERT INTO tour_steps (tour_id, position, path, note, origin_app, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id.to_string(),
                position as i64,
                step.path,
                step.text,
                origin_app,
                now
            ],
        )?;
    }
    Ok(Tour {
        id,
        project_id,
        title: title.to_owned(),
        origin_app: origin_app.map(str::to_owned),
        created_at: now,
        updated_at: now,
        steps: steps
            .iter()
            .enumerate()
            .map(|(position, step)| TourStep {
                position: position as i64,
                path: step.path.clone(),
                note: step.text.clone(),
                origin_app: origin_app.map(str::to_owned),
                created_at: now,
            })
            .collect(),
    })
}

/// The stored activity of the last 24 hours, as node ids, for graph marks.
pub fn recent_agent_nodes(store: &ProjectStore, project_id: Uuid, now: i64) -> Result<Vec<String>> {
    let since = now - 24 * 60 * 60 * 1000;
    let entries = store.activity(Some(project_id), Some(since))?;
    Ok(entries.into_iter().map(|entry| entry.target).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, tempfile::TempDir, ProjectStore, Uuid) {
        let data = tempfile::tempdir().unwrap();
        let code = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(code.path().join("src")).unwrap();
        std::fs::write(code.path().join("src/main.rs"), "").unwrap();
        let mut store = ProjectStore::open(data.path()).unwrap();
        let project = store.add_project(code.path()).unwrap();
        (data, code, store, project.id)
    }

    fn origin() -> Origin<'static> {
        Origin {
            id: Uuid::now_v7(),
            name: "Claude Code",
        }
    }

    #[test]
    fn notes_are_plain_markdown_with_an_origin_and_a_title() {
        let (_data, _code, mut store, project) = setup();
        let note = store
            .add_note(
                project,
                "## Auth lives in session.rs\n\nIt rotates tokens.",
                Some(origin()),
            )
            .unwrap();
        assert_eq!(note.title, "Auth lives in session.rs");
        assert_eq!(note.origin_app.as_deref(), Some("Claude Code"));
        assert_eq!(store.notes(project).unwrap(), [note]);
        // The owner's own notes carry no origin.
        let mine = store.add_note(project, "Mine", None).unwrap();
        assert_eq!(mine.origin_app, None);
        assert!(store.add_note(project, "   ", None).is_err());
        assert!(store
            .add_note(project, &"x".repeat(MAX_NOTE_BYTES + 1), None)
            .is_err());
    }

    #[test]
    fn tags_and_links_target_check_project_nodes() {
        let (_data, _code, mut store, project) = setup();
        store
            .add_tag(project, "file:src/main.rs", "#Rust", Some(origin()))
            .unwrap();
        store.add_tag(project, "project", "core", None).unwrap();
        let tags = store.tags(project).unwrap();
        assert_eq!(tags.len(), 2);
        assert!(tags.iter().any(|tag| tag.tag == "rust"));
        for bad in ["file:../escape", "file:missing.rs", "folder:..", "wat"] {
            assert!(store.add_tag(project, bad, "x", None).is_err(), "{bad}");
        }

        store
            .add_link(project, "file:src/main.rs", "project", Some(origin()))
            .unwrap();
        assert_eq!(store.links(project).unwrap().len(), 1);
        assert!(store
            .add_link(project, "file:src/main.rs", "file:src/main.rs", None)
            .is_err());
    }

    #[test]
    fn tours_are_stored_as_ordered_steps_and_can_be_extended() {
        let (_data, _code, mut store, project) = setup();
        let tour = store
            .add_tour(
                project,
                "The core",
                vec![
                    TourStop {
                        path: "src/main.rs".into(),
                        text: "Start here.".into(),
                    },
                    TourStop {
                        path: "src".into(),
                        text: "Then look around.".into(),
                    },
                ],
                Some(origin()),
            )
            .unwrap();
        assert_eq!(tour.steps.len(), 2);
        assert_eq!(store.tours(project).unwrap()[0].title, "The core");

        let extended = store
            .add_tour_step(
                project,
                "the core",
                "src/main.rs",
                "Back at the start.",
                None,
            )
            .unwrap();
        assert_eq!(extended.steps.len(), 3);
        assert_eq!(extended.steps[2].position, 2);
        // The same step twice is not added twice.
        let same = store
            .add_tour_step(
                project,
                "The core",
                "src/main.rs",
                "Back at the start.",
                None,
            )
            .unwrap();
        assert_eq!(same.steps.len(), 3);
        assert!(store
            .add_tour_step(project, "Other", "../escape", "x", None)
            .is_err());
    }

    #[test]
    fn drafts_wait_for_review_and_accept_into_a_real_tour() {
        let (_data, _code, mut store, project) = setup();
        let draft = store
            .draft_tour(
                project,
                "A walk",
                vec![TourStop {
                    path: "src/main.rs".into(),
                    text: "Here.".into(),
                }],
                origin(),
            )
            .unwrap();
        assert_eq!(store.pending_tour_count().unwrap(), 1);
        assert_eq!(
            store.pending_tours(Some(project)).unwrap()[0].steps.len(),
            1
        );
        assert_eq!(
            store.pending_tours(Some(project)).unwrap()[0].origin_app,
            "Claude Code"
        );

        let tour = store.accept_pending_tour(draft.id).unwrap();
        assert_eq!(tour.title, "A walk");
        // An accepted draft plays like any tour: same ordered stops.
        assert_eq!(tour.stops(), draft.steps);
        assert_eq!(store.pending_tour_count().unwrap(), 0);
        assert_eq!(store.tours(project).unwrap().len(), 1);
        assert_eq!(store.tours(project).unwrap()[0].stops(), draft.steps);

        let second = store
            .draft_tour(
                project,
                "Drop me",
                vec![TourStop {
                    path: "src/main.rs".into(),
                    text: "Here.".into(),
                }],
                origin(),
            )
            .unwrap();
        store.reject_pending_tour(second.id).unwrap();
        assert_eq!(store.pending_tour_count().unwrap(), 0);
    }

    #[test]
    fn draft_tours_are_capped_per_project_and_in_total() {
        let (_data, _code, mut store, project) = setup();
        let steps = vec![TourStop {
            path: "src/main.rs".into(),
            text: "Here.".into(),
        }];
        for index in 0..MAX_PENDING_TOURS_PER_PROJECT {
            store
                .draft_tour(project, &format!("Tour {index}"), steps.clone(), origin())
                .unwrap();
        }
        let error = store
            .draft_tour(project, "One too many", steps, origin())
            .unwrap_err();
        assert!(matches!(error, Error::ProjectFull(_)));
    }

    #[test]
    fn activity_records_each_write_for_the_last_day() {
        let (_data, _code, mut store, project) = setup();
        let app = origin();
        store.add_note(project, "A fact", Some(app)).unwrap();
        store.add_tag(project, "project", "x", Some(app)).unwrap();
        let entries = store.activity(Some(project), None).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|entry| entry.app_name == "Claude Code"));
        let nodes = recent_agent_nodes(&store, project, now_ms()).unwrap();
        assert!(nodes.iter().any(|node| node.starts_with("n:")));
        assert!(nodes.iter().any(|node| node == &format!("p:{project}")));
        let summaries = store.app_summaries(project).unwrap();
        assert_eq!(summaries[0].notes, 1);
        assert_eq!(summaries[0].tags, 1);
    }

    /// Fill `table`-style rows with a recursive CTE, so a cap test does not
    /// spend its time in a Rust loop.
    fn bulk_notes(store: &ProjectStore, project: Uuid, count: i64) {
        store
            .conn()
            .execute(
                "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < ?2)
                 INSERT INTO project_notes
                 (id, project_id, title, markdown, created_at, updated_at)
                 SELECT printf('n-%s-%d', ?1, x), ?1, 'n', 'm', 1, 1 FROM n",
                rusqlite::params![project.to_string(), count],
            )
            .unwrap();
    }

    fn bulk_tours(store: &ProjectStore, project: Uuid, count: i64) {
        store
            .conn()
            .execute(
                "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < ?2)
                 INSERT INTO tours (id, project_id, title, created_at, updated_at)
                 SELECT printf('t-%s-%d', ?1, x), ?1, 'T', 1, 1 FROM n",
                rusqlite::params![project.to_string(), count],
            )
            .unwrap();
    }

    /// Another project row, for the total caps.
    fn empty_project(store: &ProjectStore, index: usize) -> Uuid {
        let id = Uuid::now_v7();
        store
            .conn()
            .execute(
                "INSERT INTO projects (id, name, created_at, updated_at) VALUES (?1, ?2, 1, 1)",
                rusqlite::params![id.to_string(), format!("P{index}")],
            )
            .unwrap();
        id
    }

    #[test]
    fn notes_are_capped_per_project_and_in_total() {
        let (_data, _code, mut store, project) = setup();
        bulk_notes(&store, project, MAX_NOTES_PER_PROJECT);
        let error = store.add_note(project, "One too many", None).unwrap_err();
        assert!(matches!(error, Error::ProjectFull(_)));
        assert!(error.to_string().contains("notes"), "{error}");

        // Move the full project out of the way: ten more projects fill the
        // total, and a fresh project still refuses the next note.
        let mut filled = vec![project];
        for index in 0..9 {
            let extra = empty_project(&store, index);
            bulk_notes(&store, extra, MAX_NOTES_PER_PROJECT);
            filled.push(extra);
        }
        let fresh = empty_project(&store, 99);
        let error = store.add_note(fresh, "Any note", None).unwrap_err();
        assert!(matches!(error, Error::ProjectFull(_)));
        assert!(error.to_string().contains("total"), "{error}");
    }

    #[test]
    fn tours_are_capped_per_project_and_in_total() {
        let (_data, _code, mut store, project) = setup();
        bulk_tours(&store, project, MAX_TOURS_PER_PROJECT);
        let steps = vec![TourStop {
            path: "src/main.rs".into(),
            text: "Here.".into(),
        }];
        let error = store
            .add_tour(project, "One too many", steps.clone(), None)
            .unwrap_err();
        assert!(matches!(error, Error::ProjectFull(_)));
        assert!(error.to_string().contains("100 tours"), "{error}");

        // Ten filled projects reach the total cap; a fresh project is refused.
        for index in 0..10 {
            let extra = empty_project(&store, index);
            bulk_tours(&store, extra, MAX_TOURS_PER_PROJECT);
        }
        let fresh = empty_project(&store, 99);
        let error = store.add_tour(fresh, "Any tour", steps, None).unwrap_err();
        assert!(matches!(error, Error::ProjectFull(_)));
        assert!(error.to_string().contains("total"), "{error}");
    }

    #[test]
    fn a_tour_holds_at_most_two_hundred_steps() {
        let (_data, _code, mut store, project) = setup();
        let tour = store
            .add_tour(
                project,
                "Long walk",
                vec![TourStop {
                    path: "src/main.rs".into(),
                    text: "First.".into(),
                }],
                None,
            )
            .unwrap();
        store
            .conn()
            .execute(
                "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < 199)
                 INSERT INTO tour_steps (tour_id, position, path, note, created_at)
                 SELECT ?1, x + 1, 'src/main.rs', 'step', 1 FROM n",
                [tour.id.to_string()],
            )
            .unwrap();
        let error = store
            .add_tour_step(project, "Long walk", "src/main.rs", "One more.", None)
            .unwrap_err();
        assert!(matches!(error, Error::ProjectFull(_)));
    }

    #[test]
    fn accepting_a_draft_is_one_transaction_and_keeps_the_app() {
        let (_data, _code, mut store, project) = setup();
        let draft = store
            .draft_tour(
                project,
                "Drafted walk",
                vec![TourStop {
                    path: "src/main.rs".into(),
                    text: "Start here.".into(),
                }],
                origin(),
            )
            .unwrap();

        // Make the second half of the insert fail: the draft must survive and
        // no tour may exist, because both steps share one transaction.
        store
            .conn()
            .execute_batch(
                "CREATE TRIGGER refuse_steps BEFORE INSERT ON tour_steps
                 BEGIN SELECT RAISE(ABORT, 'the steps could not be written'); END;",
            )
            .unwrap();
        assert!(store.accept_pending_tour(draft.id).is_err());
        assert_eq!(store.pending_tour_count().unwrap(), 1);
        assert!(store.tours(project).unwrap().is_empty());

        // With the failure gone it accepts once, keeps the drafting app, and
        // removes the draft.
        store
            .conn()
            .execute_batch("DROP TRIGGER refuse_steps;")
            .unwrap();
        let tour = store.accept_pending_tour(draft.id).unwrap();
        assert_eq!(tour.origin_app.as_deref(), Some("Claude Code"));
        assert_eq!(tour.steps[0].origin_app.as_deref(), Some("Claude Code"));
        assert_eq!(tour.stops(), draft.steps);
        assert_eq!(store.pending_tour_count().unwrap(), 0);
        assert_eq!(store.tours(project).unwrap().len(), 1);
    }
    #[test]
    fn a_note_can_be_about_a_folder_or_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("src")).unwrap();
        std::fs::write(root.path().join("src/main.rs"), "fn main() {}").unwrap();
        let mut store = ProjectStore::open(dir.path()).unwrap();
        let project = store.add_project(root.path()).unwrap().id;

        let on_folder = store
            .add_note_about(project, "Folder note", Some("folder:src"))
            .unwrap();
        let on_file = store
            .add_note_about(project, "File note", Some("file:src/main.rs"))
            .unwrap();
        let plain = store.add_note_about(project, "Project note", None).unwrap();
        let whole = store
            .add_note_about(project, "Whole project", Some("project"))
            .unwrap();

        let links = store.links(project).unwrap();
        assert!(links
            .iter()
            .any(|l| l.source == format!("note:{}", on_folder.id) && l.target == "folder:src"));
        assert!(links
            .iter()
            .any(|l| l.source == format!("note:{}", on_file.id) && l.target == "file:src/main.rs"));
        assert!(!links
            .iter()
            .any(|l| l.source == format!("note:{}", plain.id)));
        assert!(!links
            .iter()
            .any(|l| l.source == format!("note:{}", whole.id)));
        assert_eq!(store.notes(project).unwrap().len(), 4);
    }

    #[test]
    fn a_note_about_a_path_outside_the_project_is_not_saved() {
        let dir = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let mut store = ProjectStore::open(dir.path()).unwrap();
        let project = store.add_project(root.path()).unwrap().id;
        assert!(store
            .add_note_about(project, "Nope", Some("file:../secret"))
            .is_err());
        assert!(store
            .add_note_about(project, "Missing", Some("file:nothing.rs"))
            .is_err());
        assert!(store.notes(project).unwrap().is_empty());
    }
}
