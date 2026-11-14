//! The Projects door tools.
//!
//! These run from the plain `projects.db` store, so they answer while the
//! vault is locked. Authentication uses the Projects mirror of the app
//! registry; the scope check, access log, caps and live-update notification are
//! the same pipeline the rest of the door uses.
//!
//! Nothing here returns a file path: a project's folder is a detail of this
//! device, not something an app may learn.

use serde::Serialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::apps::App;
use super::error::{DoorError, DoorResult};
use super::registry::{HttpMethod, HttpRoute, Section, Tool, ToolOutput};
use super::scopes::{PROJECTS_READ, PROJECTS_WRITE};
use crate::domain::{folder_summary, git_info, FolderSummary, GitInfo};
use crate::projects::{
    build_project_graph, mirror, now_ms, GraphInput, LifeNote, ProjectStore, ProjectTag, TourStop,
};
use crate::{Error, Result};

/// What a tool handler may do: the app it runs for, the plain store, and a
/// switch to tell the app window that something changed.
pub struct ProjectContext<'a> {
    app: &'a App,
    store: &'a mut ProjectStore,
    /// Life notes the app may see, present only while the vault is unlocked.
    life: Option<&'a LifeSnapshot>,
}

impl<'a> ProjectContext<'a> {
    pub fn new(app: &'a App, store: &'a mut ProjectStore, life: Option<&'a LifeSnapshot>) -> Self {
        Self { app, store, life }
    }

    pub fn app_id(&self) -> Uuid {
        self.app.id
    }

    pub fn app_name(&self) -> &str {
        &self.app.name
    }

    pub fn store(&mut self) -> &mut ProjectStore {
        self.store
    }

    pub fn life(&self) -> Option<&LifeSnapshot> {
        self.life
    }
}

/// The Life pages of every project, as far as one app may see them. Built by
/// the backend from the unlocked vault; empty while locked.
#[derive(Debug, Clone, Default)]
pub struct LifeSnapshot {
    /// (page id, project id, title)
    pub notes: Vec<(Uuid, Uuid, String)>,
    /// Links between pages that are in `notes`.
    pub links: Vec<(Uuid, Uuid)>,
    /// (page id, tag)
    pub tags: Vec<(Uuid, String)>,
}

/// Read the Life notes of every project, keeping only the pages the app may
/// see. The Private mark and the app's tag and subtree filters apply, exactly
/// as they do to every other Life tool.
pub fn life_snapshot(
    conn: &rusqlite::Connection,
    scopes: super::scopes::AppScopes,
) -> crate::Result<LifeSnapshot> {
    // Life pages are Life data. An app without `life:read` must not see them
    // through a Projects answer, whatever Projects scopes it holds.
    if !scopes.allows_life() {
        return Ok(LifeSnapshot::default());
    }
    use std::collections::HashSet;
    let visibility = super::visibility::Visibility::load(conn, scopes)?;
    let mut snapshot = LifeSnapshot::default();
    let mut shown: HashSet<Uuid> = HashSet::new();
    {
        let mut stmt = conn.prepare(
            "SELECT id, project_id, title FROM pages
             WHERE project_id IS NOT NULL AND deleted_at IS NULL AND purged_at IS NULL",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (page, project, title) = row?;
            let (Ok(page), Ok(project)) = (Uuid::parse_str(&page), Uuid::parse_str(&project))
            else {
                continue;
            };
            if !visibility.can_read(page) {
                continue;
            }
            shown.insert(page);
            snapshot.notes.push((page, project, title));
        }
    }
    {
        let mut stmt = conn.prepare("SELECT source_id, target_id FROM page_links")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (source, target) = row?;
            let (Ok(source), Ok(target)) = (Uuid::parse_str(&source), Uuid::parse_str(&target))
            else {
                continue;
            };
            if shown.contains(&source) && shown.contains(&target) {
                snapshot.links.push((source, target));
            }
        }
    }
    {
        let mut stmt = conn.prepare("SELECT page_id, tag FROM page_tags")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (page, tag) = row?;
            let Ok(page) = Uuid::parse_str(&page) else {
                continue;
            };
            if shown.contains(&page) {
                snapshot.tags.push((page, tag));
            }
        }
    }
    Ok(snapshot)
}

/// One Project tool, with the input schema and the scope it needs.
macro_rules! tool {
    ($name:literal, $description:literal, $scope:expr, $writes:expr, $schema:expr, $handler:expr) => {
        Tool {
            name: $name,
            description: $description,
            input_schema: || $schema,
            scope: $scope,
            section: Section::Projects,
            writes: $writes,
            handler: super::registry::Handler::Projects($handler),
        }
    };
}

pub fn tools() -> Vec<Tool> {
    vec![
        tool!(
            "list_projects",
            "List the owner's projects with what their cards show: name, an excerpt of the README, languages by size, file and byte counts, git branch and recent commits. Answers even while the vault is locked.",
            PROJECTS_READ,
            false,
            json!({"type": "object", "properties": {}}),
            list_projects
        ),
        tool!(
            "get_project",
            "One project, with the same card data as list_projects plus its note, tag and tour counts. Answers even while the vault is locked.",
            PROJECTS_READ,
            false,
            json!({
                "type": "object",
                "properties": {"id": {"type": "string", "description": "Project id."}},
                "required": ["id"]
            }),
            get_project
        ),
        tool!(
            "project_graph",
            "The nodes and edges the Map draws: the project, its folders and files, notes, tags, links and tours. `depth` is how many folder levels to expand (0-4, default 2). Capped at 500 nodes and 60 children per folder. Answers even while the vault is locked; Life notes appear only while unlocked and only if this app may read them.",
            PROJECTS_READ,
            false,
            json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "Project id."},
                    "depth": {"type": "integer", "minimum": 0, "maximum": 4}
                },
                "required": ["id"]
            }),
            project_graph
        ),
        tool!(
            "add_project_note",
            "Write a plain Markdown note into a project. The note records this app and the time, appears in the graph at once, and is logged. Optionally name a file or folder (`path`) the note is about; a link between the two is added.",
            PROJECTS_WRITE,
            true,
            json!({
                "type": "object",
                "properties": {
                    "project": {"type": "string", "description": "Project id."},
                    "markdown": {"type": "string", "description": "Note text, at most 256 KB."},
                    "path": {"type": "string", "description": "Optional path inside the project the note is about."}
                },
                "required": ["project", "markdown"]
            }),
            add_project_note
        ),
        tool!(
            "tag",
            "Put a tag on a project node: `project`, `folder:<relative path>`, `file:<relative path>`, `note:<id>` or `tour:<id>`. The target is checked against the project root.",
            PROJECTS_WRITE,
            true,
            json!({
                "type": "object",
                "properties": {
                    "project": {"type": "string", "description": "Project id."},
                    "target": {"type": "string", "description": "The node to tag."},
                    "tag": {"type": "string", "description": "Tag text, with or without a leading #."}
                },
                "required": ["project", "target", "tag"]
            }),
            tag
        ),
        tool!(
            "link",
            "Connect two project nodes: `project`, `folder:<path>`, `file:<path>`, `note:<id>` or `tour:<id>`. Both ends are checked against the project root.",
            PROJECTS_WRITE,
            true,
            json!({
                "type": "object",
                "properties": {
                    "project": {"type": "string", "description": "Project id."},
                    "from": {"type": "string", "description": "The node the link starts at."},
                    "to": {"type": "string", "description": "The node the link points at."}
                },
                "required": ["project", "from", "to"]
            }),
            link
        ),
        tool!(
            "add_tour_step",
            "Append one step to a project tour, creating the tour when it does not exist. A step is a path inside the project and the sentence shown while the Map is centred on it.",
            PROJECTS_WRITE,
            true,
            json!({
                "type": "object",
                "properties": {
                    "project": {"type": "string", "description": "Project id."},
                    "tour": {"type": "string", "description": "Tour title or id."},
                    "path": {"type": "string", "description": "Path relative to the project folder."},
                    "note": {"type": "string", "description": "The sentence for this stop."}
                },
                "required": ["project", "tour", "path", "note"]
            }),
            add_tour_step
        ),
        tool!(
            "draft_tour",
            "Draft a guided tour of a project and leave it for the owner to accept or reject. A draft works while the vault is locked and waits in the Inbox. Capped at 50 drafts per project and 200 in total.",
            PROJECTS_WRITE,
            true,
            json!({
                "type": "object",
                "properties": {
                    "project": {"type": "string", "description": "Project id."},
                    "title": {"type": "string", "description": "Title of the tour."},
                    "steps": {
                        "type": "array",
                        "description": "Ordered stops.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "path": {"type": "string"},
                                "note": {"type": "string"}
                            },
                            "required": ["path", "note"]
                        }
                    }
                },
                "required": ["project", "title", "steps"]
            }),
            draft_tour
        ),
    ]
}

pub fn routes() -> Vec<HttpRoute> {
    vec![
        HttpRoute {
            method: HttpMethod::Get,
            path: "/projects",
            tool: "list_projects",
            query_aliases: &[],
        },
        HttpRoute {
            method: HttpMethod::Get,
            path: "/projects/{id}",
            tool: "get_project",
            query_aliases: &[],
        },
        HttpRoute {
            method: HttpMethod::Get,
            path: "/projects/{id}/graph",
            tool: "project_graph",
            query_aliases: &[],
        },
        HttpRoute {
            method: HttpMethod::Post,
            path: "/projects/{project}/notes",
            tool: "add_project_note",
            query_aliases: &[],
        },
        HttpRoute {
            method: HttpMethod::Post,
            path: "/projects/{project}/tags",
            tool: "tag",
            query_aliases: &[],
        },
        HttpRoute {
            method: HttpMethod::Post,
            path: "/projects/{project}/links",
            tool: "link",
            query_aliases: &[],
        },
        HttpRoute {
            method: HttpMethod::Post,
            path: "/projects/{project}/tour-steps",
            tool: "add_tour_step",
            query_aliases: &[],
        },
        HttpRoute {
            method: HttpMethod::Post,
            path: "/projects/{project}/tours",
            tool: "draft_tour",
            query_aliases: &[],
        },
    ]
}

/// Run one Projects request: authenticate against the mirror, check the scope,
/// run the handler, write the Projects log, and tell the window on a write.
pub fn respond(
    store: &mut ProjectStore,
    token: &str,
    tool_name: &str,
    input: Value,
    kind: &'static str,
    changed: &(dyn Fn() + Send + Sync),
    life: Option<&LifeSnapshot>,
) -> DoorResult<ToolOutput> {
    let now = now_ms();
    // A bad token is not attributable to an app, so it is not logged.
    let app = mirror::authenticate(store.conn(), token)?;

    let result = run(store, &app, tool_name, input, life);

    let (code, count) = match &result {
        Ok(output) => ("ok", output.item_count),
        Err(error) => (error.code.as_str(), 0),
    };
    // A logging failure must not turn a good answer into an error.
    let _ = record_log(store.conn(), &app, now, kind, tool_name, count, code);
    if result.is_ok() && super::registry::find(tool_name).is_some_and(|tool| tool.writes) {
        changed();
    }
    result
}

fn run(
    store: &mut ProjectStore,
    app: &App,
    tool_name: &str,
    input: Value,
    life: Option<&LifeSnapshot>,
) -> DoorResult<ToolOutput> {
    let tool = super::registry::find(tool_name)
        .ok_or_else(|| DoorError::not_found(format!("there is no tool called {tool_name}")))?;
    if tool.section != Section::Projects {
        return Err(DoorError::internal());
    }
    super::scopes::require(&app.scopes, tool.scope)?;
    let handler = match tool.handler {
        super::registry::Handler::Projects(handler) => handler,
        super::registry::Handler::Vault(_) => return Err(DoorError::internal()),
    };
    let mut context = ProjectContext::new(app, store, life);
    handler(&mut context, input)
}

/// Write one entry to the Projects access log and trim the app's oldest rows.
fn record_log(
    conn: &rusqlite::Connection,
    app: &App,
    now: i64,
    kind: &str,
    name: &str,
    item_count: usize,
    result_code: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO projects_door_log
         (id, app_id, app_name, at, kind, name, item_count, result_code)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![
            Uuid::now_v7().to_string(),
            app.id.to_string(),
            app.name,
            now,
            kind,
            name,
            item_count as i64,
            result_code
        ],
    )?;
    conn.execute(
        "DELETE FROM projects_door_log WHERE app_id = ?1 AND id NOT IN (
             SELECT id FROM projects_door_log WHERE app_id = ?1 ORDER BY at DESC, id DESC LIMIT 1000
         )",
        [app.id.to_string()],
    )?;
    Ok(())
}

/// One logged Projects request, for the Connected apps screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectsLogEntry {
    pub id: Uuid,
    pub app_id: Uuid,
    pub app_name: String,
    pub at: i64,
    pub kind: String,
    pub name: String,
    pub item_count: i64,
    pub result_code: String,
}

/// The newest Projects entries, for one app or every app.
pub fn log_entries(
    conn: &rusqlite::Connection,
    app_id: Option<Uuid>,
    limit: i64,
) -> Result<Vec<ProjectsLogEntry>> {
    let limit = limit.clamp(1, 200);
    let mut stmt = conn.prepare(
        "SELECT id, app_id, app_name, at, kind, name, item_count, result_code
         FROM projects_door_log WHERE (?1 IS NULL OR app_id = ?1)
         ORDER BY at DESC, id DESC LIMIT ?2",
    )?;
    let app = app_id.map(|id| id.to_string());
    let rows = stmt.query_map(rusqlite::params![app, limit], |r| {
        let id: String = r.get(0)?;
        let app_id: String = r.get(1)?;
        Ok(ProjectsLogEntry {
            id: Uuid::parse_str(&id).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })?,
            app_id: Uuid::parse_str(&app_id).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    1,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })?,
            app_name: r.get(2)?,
            at: r.get(3)?,
            kind: r.get(4)?,
            name: r.get(5)?,
            item_count: r.get(6)?,
            result_code: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn project_id(input: &Value, key: &str) -> DoorResult<Uuid> {
    let raw = input
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| DoorError::invalid_input(format!("`{key}` is required")))?;
    Uuid::parse_str(raw)
        .map_err(|_| DoorError::invalid_input(format!("`{key}` is not a project id")))
}

/// A project id, accepting `id` or the friendlier `project`.
fn any_project_id(input: &Value) -> DoorResult<Uuid> {
    if input.get("project").is_some() {
        project_id(input, "project")
    } else {
        project_id(input, "id")
    }
}

fn map_error(error: Error) -> DoorError {
    DoorError::from(error)
}

#[derive(Debug, Serialize)]
struct CardGit {
    branch: Option<String>,
    commits: Vec<crate::domain::Commit>,
    changed: usize,
}

#[derive(Debug, Serialize)]
struct Card {
    id: Uuid,
    name: String,
    available: bool,
    readme: Option<crate::domain::ReadmeExcerpt>,
    languages: Vec<crate::domain::LanguageInfo>,
    files: u64,
    dirs: u64,
    bytes: u64,
    modified_at: Option<i64>,
    truncated: bool,
    git: Option<CardGit>,
}

fn card(store: &ProjectStore, project: crate::projects::ProjectSummary) -> Card {
    let mut card = Card {
        id: project.id,
        name: project.name,
        available: project.available,
        readme: None,
        languages: Vec::new(),
        files: 0,
        dirs: 0,
        bytes: 0,
        modified_at: None,
        truncated: false,
        git: None,
    };
    if !card.available {
        return card;
    }
    let Ok(root) = store.project_root(card.id) else {
        card.available = false;
        return card;
    };
    let summary: FolderSummary = folder_summary(&root);
    card.readme = summary.readme.clone();
    card.languages = summary.languages.clone();
    card.files = summary.files;
    card.dirs = summary.dirs;
    card.bytes = summary.bytes;
    card.modified_at = summary.modified_at;
    card.truncated = summary.truncated;
    card.git = git_info(&root).map(card_git);
    card
}

fn card_git(info: GitInfo) -> CardGit {
    CardGit {
        branch: info.branch,
        commits: info.commits,
        changed: info.changed.len(),
    }
}

fn list_projects(_context: &mut ProjectContext, _input: Value) -> DoorResult<ToolOutput> {
    let store = _context.store();
    let projects = store.list_projects().map_err(DoorError::from)?;
    let cards: Vec<Card> = projects.into_iter().map(|p| card(store, p)).collect();
    Ok(ToolOutput::new(json!(cards)))
}

fn get_project(context: &mut ProjectContext, input: Value) -> DoorResult<ToolOutput> {
    let id = any_project_id(&input)?;
    let store = context.store();
    let project = store.get_project(id).map_err(DoorError::from)?;
    let card = card(store, project);
    let note_count = store.note_count(id).map_err(DoorError::from)?;
    let tags = store.tags(id).map_err(DoorError::from)?;
    let tours = store.tours(id).map_err(DoorError::from)?;
    let pending = store.pending_tours(Some(id)).map_err(DoorError::from)?;
    let mut value = serde_json::to_value(&card).map_err(|_| DoorError::internal())?;
    if let Some(object) = value.as_object_mut() {
        object.insert("notes".into(), json!(note_count));
        object.insert("tags".into(), json!(tags.len()));
        object.insert("tours".into(), json!(tours.len()));
        object.insert("draft_tours".into(), json!(pending.len()));
    }
    Ok(ToolOutput::new(value))
}

/// The Life parts of one project's graph.
type LifeParts = (Vec<LifeNote>, Vec<(Uuid, Uuid)>, Vec<(Uuid, String)>);

fn lives_of(context: &ProjectContext<'_>, project: Uuid) -> LifeParts {
    let Some(life) = context.life() else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    let life_notes: Vec<LifeNote> = life
        .notes
        .iter()
        .filter(|(_, owner, _)| *owner == project)
        .map(|(id, _, title)| LifeNote {
            id: *id,
            title: title.clone(),
        })
        .collect();
    let shown: std::collections::HashSet<Uuid> = life_notes.iter().map(|note| note.id).collect();
    let links = life
        .links
        .iter()
        .filter(|(source, target)| shown.contains(source) && shown.contains(target))
        .copied()
        .collect();
    let tags = life
        .tags
        .iter()
        .filter(|(page, _)| shown.contains(page))
        .cloned()
        .collect();
    (life_notes, links, tags)
}

fn project_graph(context: &mut ProjectContext, input: Value) -> DoorResult<ToolOutput> {
    let id = any_project_id(&input)?;
    let depth = input
        .get("depth")
        .and_then(Value::as_u64)
        .map_or(2, |depth| depth.min(4) as usize);
    let (life_notes, life_links, life_tags) = lives_of(context, id);
    let store = context.store();
    let project = store.get_project(id).map_err(DoorError::from)?;
    let notes = store.notes(id).map_err(DoorError::from)?;
    let tags: Vec<ProjectTag> = store.tags(id).map_err(DoorError::from)?;
    let links = store.links(id).map_err(DoorError::from)?;
    let tours = store.tours(id).map_err(DoorError::from)?;
    let pending = store.pending_tours(Some(id)).map_err(DoorError::from)?;
    let agents =
        crate::projects::recent_agent_nodes(store, id, now_ms()).map_err(DoorError::from)?;
    let graph = build_project_graph(
        store,
        GraphInput {
            project_id: id,
            project_name: project.name,
            available: project.available,
            depth,
            notes,
            tags,
            links,
            tours,
            pending,
            life_notes,
            life_links,
            life_tags,
            agent_nodes: agents,
        },
    );
    let count = graph.nodes.len();
    Ok(ToolOutput::counted(
        serde_json::to_value(graph).map_err(|_| DoorError::internal())?,
        count,
    ))
}

fn add_project_note(context: &mut ProjectContext, input: Value) -> DoorResult<ToolOutput> {
    let id = any_project_id(&input)?;
    let markdown = input
        .get("markdown")
        .and_then(Value::as_str)
        .ok_or_else(|| DoorError::invalid_input("`markdown` is required"))?;
    let path = input.get("path").and_then(Value::as_str);
    let app_id = context.app_id();
    let app_name = context.app_name().to_owned();
    let origin = crate::projects::Origin {
        id: app_id,
        name: &app_name,
    };
    let store = context.store();
    let note = store
        .add_note(id, markdown, Some(origin))
        .map_err(map_error)?;
    if let Some(path) = path {
        let target = store
            .normalise_target(id, &format!("file:{}", path.trim()))
            .or_else(|_| store.normalise_target(id, &format!("folder:{}", path.trim())));
        if let Ok(target) = target {
            let _ = store.add_link(id, &format!("note:{}", note.id), &target, Some(origin));
        }
    }
    Ok(ToolOutput::new(
        serde_json::to_value(note).map_err(|_| DoorError::internal())?,
    ))
}

fn tag(context: &mut ProjectContext, input: Value) -> DoorResult<ToolOutput> {
    let id = any_project_id(&input)?;
    let target = input
        .get("target")
        .and_then(Value::as_str)
        .ok_or_else(|| DoorError::invalid_input("`target` is required"))?;
    let tag = input
        .get("tag")
        .and_then(Value::as_str)
        .ok_or_else(|| DoorError::invalid_input("`tag` is required"))?;
    let app_id = context.app_id();
    let app_name = context.app_name().to_owned();
    let origin = crate::projects::Origin {
        id: app_id,
        name: &app_name,
    };
    let store = context.store();
    let tag = store
        .add_tag(id, target, tag, Some(origin))
        .map_err(map_error)?;
    Ok(ToolOutput::new(
        serde_json::to_value(tag).map_err(|_| DoorError::internal())?,
    ))
}

fn link(context: &mut ProjectContext, input: Value) -> DoorResult<ToolOutput> {
    let id = any_project_id(&input)?;
    let from = input
        .get("from")
        .and_then(Value::as_str)
        .ok_or_else(|| DoorError::invalid_input("`from` is required"))?;
    let to = input
        .get("to")
        .and_then(Value::as_str)
        .ok_or_else(|| DoorError::invalid_input("`to` is required"))?;
    let app_id = context.app_id();
    let app_name = context.app_name().to_owned();
    let origin = crate::projects::Origin {
        id: app_id,
        name: &app_name,
    };
    let store = context.store();
    let link = store
        .add_link(id, from, to, Some(origin))
        .map_err(map_error)?;
    Ok(ToolOutput::new(
        serde_json::to_value(link).map_err(|_| DoorError::internal())?,
    ))
}

fn add_tour_step(context: &mut ProjectContext, input: Value) -> DoorResult<ToolOutput> {
    let id = any_project_id(&input)?;
    let tour = input
        .get("tour")
        .and_then(Value::as_str)
        .ok_or_else(|| DoorError::invalid_input("`tour` is required"))?;
    let path = input
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| DoorError::invalid_input("`path` is required"))?;
    let note = input
        .get("note")
        .and_then(Value::as_str)
        .ok_or_else(|| DoorError::invalid_input("`note` is required"))?;
    let app_id = context.app_id();
    let app_name = context.app_name().to_owned();
    let origin = crate::projects::Origin {
        id: app_id,
        name: &app_name,
    };
    let store = context.store();
    let tour = store
        .add_tour_step(id, tour, path, note, Some(origin))
        .map_err(map_error)?;
    Ok(ToolOutput::new(
        serde_json::to_value(tour).map_err(|_| DoorError::internal())?,
    ))
}

fn draft_tour(context: &mut ProjectContext, input: Value) -> DoorResult<ToolOutput> {
    let id = any_project_id(&input)?;
    let title = input
        .get("title")
        .and_then(Value::as_str)
        .ok_or_else(|| DoorError::invalid_input("`title` is required"))?;
    let steps: Vec<TourStop> = input
        .get("steps")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|_| DoorError::invalid_input("`steps` must be an array of {path, note}"))?
        .unwrap_or_default();
    let app_id = context.app_id();
    let app_name = context.app_name().to_owned();
    let origin = crate::projects::Origin {
        id: app_id,
        name: &app_name,
    };
    let store = context.store();
    let draft = store
        .draft_tour(id, title, steps, origin)
        .map_err(map_error)?;
    Ok(ToolOutput::new(
        serde_json::to_value(draft).map_err(|_| DoorError::internal())?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::door::apps;
    use crate::door::scopes::{AppScopes, LIFE_READ};
    use crate::store::Store;
    use crate::vault::DatabaseKey;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    struct Fixture {
        _data: tempfile::TempDir,
        _code: tempfile::TempDir,
        store: ProjectStore,
        project: Uuid,
        token: String,
        app: App,
        changed: Arc<AtomicUsize>,
    }

    fn fixture(write: bool) -> Fixture {
        let data = tempfile::tempdir().unwrap();
        let outer = tempfile::tempdir().unwrap();
        let vault_dir = tempfile::tempdir().unwrap();
        let code = outer.path().join("Demo");
        std::fs::create_dir_all(code.join("src")).unwrap();
        std::fs::write(code.join("README.md"), "# Demo\n\nA small project.").unwrap();
        std::fs::write(code.join("src/main.rs"), "fn main() {}").unwrap();
        let mut store = ProjectStore::open(data.path()).unwrap();
        let project = store.add_project(&code).unwrap();
        let vault = Store::open(
            &vault_dir.path().join("v.db"),
            &DatabaseKey::from_bytes([3; 32]),
        )
        .unwrap();
        let mut sections = vec![PROJECTS_READ];
        if write {
            sections.push(PROJECTS_WRITE);
        }
        let scopes = AppScopes {
            sections: sections.into_iter().map(str::to_owned).collect(),
            ..Default::default()
        };
        let (app, token) = apps::create(vault.conn(), "Claude Code", scopes, false, 1).unwrap();
        crate::projects::mirror_put_with_hash(store.conn(), &app, vault.conn()).unwrap();
        Fixture {
            _data: data,
            _code: outer,
            store,
            project: project.id,
            token,
            app,
            changed: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn call(fixture: &mut Fixture, tool: &str, input: Value) -> DoorResult<ToolOutput> {
        let changed = fixture.changed.clone();
        let callback = move || {
            changed.fetch_add(1, Ordering::SeqCst);
        };
        respond(
            &mut fixture.store,
            &fixture.token,
            tool,
            input,
            "tool",
            &callback,
            None,
        )
    }

    #[test]
    fn the_cards_and_a_single_project_answer_without_a_vault() {
        let mut fixture = fixture(false);
        let list = call(&mut fixture, "list_projects", json!({})).unwrap();
        let items = list.value.as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["name"], "Demo");
        assert_eq!(items[0]["files"], 2);
        assert!(items[0]["readme"]["excerpt"]
            .as_str()
            .unwrap()
            .contains("A small project"));
        // No path is ever returned.
        assert!(list.value.to_string().find("README.md").is_some());
        assert!(!list
            .value
            .to_string()
            .contains(fixture._code.path().join("Demo").to_str().unwrap()));

        let project = fixture.project.to_string();
        let one = call(&mut fixture, "get_project", json!({"id": project})).unwrap();
        assert_eq!(one.value["name"], "Demo");
        assert!(one.value["notes"].is_number());
    }

    #[test]
    fn the_graph_feeds_the_same_node_ids_the_map_uses() {
        let mut fixture = fixture(false);
        let project = fixture.project.to_string();
        let graph = call(
            &mut fixture,
            "project_graph",
            json!({"id": project, "depth": 2}),
        )
        .unwrap();
        let text = graph.value.to_string();
        assert!(text.contains(&format!("p:{}", fixture.project)));
        assert!(text.contains(&format!("f:{}:src/main.rs", fixture.project)));
        assert!(graph.value["truncated"].is_boolean());
    }

    #[test]
    fn a_write_needs_the_write_scope_and_announces_the_change() {
        let mut read_only = fixture(false);
        let project = read_only.project.to_string();
        let error = call(
            &mut read_only,
            "add_project_note",
            json!({"project": project, "markdown": "A fact"}),
        )
        .unwrap_err();
        assert_eq!(error.code, super::super::DoorErrorCode::Forbidden);
        assert_eq!(read_only.changed.load(Ordering::SeqCst), 0);

        let mut writer = fixture(true);
        let project = writer.project.to_string();
        let note = call(
            &mut writer,
            "add_project_note",
            json!({"project": project, "markdown": "# Auth\n\nIn session.rs."}),
        )
        .unwrap();
        assert_eq!(note.value["title"], "Auth");
        assert_eq!(writer.changed.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn writes_are_logged_with_the_app_and_checked_against_the_project_root() {
        let mut fixture = fixture(true);
        let id = fixture.project.to_string();
        let error = call(
            &mut fixture,
            "tag",
            json!({"project": id, "target": "file:../escape", "tag": "x"}),
        )
        .unwrap_err();
        assert_eq!(error.code, super::super::DoorErrorCode::InvalidInput);

        let entries = log_entries(fixture.store.conn(), Some(fixture.app.id), 10).unwrap();
        assert!(entries.iter().any(|entry| entry.name == "tag"));
        assert!(entries.iter().all(|entry| entry.app_name == "Claude Code"));
        assert!(entries.iter().all(|entry| entry.result_code != "ok"));
    }

    #[test]
    fn a_draft_tour_is_stored_and_can_be_reviewed() {
        let mut fixture = fixture(true);
        let id = fixture.project.to_string();
        let draft = call(
            &mut fixture,
            "draft_tour",
            json!({
                "project": id,
                "title": "The walk",
                "steps": [{"path": "src/main.rs", "note": "Start here."}]
            }),
        )
        .unwrap();
        assert_eq!(draft.value["title"], "The walk");
        assert_eq!(draft.value["origin_app"], "Claude Code");
        assert_eq!(fixture.store.pending_tour_count().unwrap(), 1);
    }

    #[test]
    fn a_projects_only_app_gets_no_life_notes_even_when_unlocked() {
        use crate::vault::KdfParams;
        use secrecy::SecretString;
        use std::collections::BTreeSet;

        let data = tempfile::tempdir().unwrap();
        let code = tempfile::tempdir().unwrap();
        let vault_dir = tempfile::tempdir().unwrap();
        std::fs::write(code.path().join("README.md"), "hi").unwrap();
        let mut store = ProjectStore::open(data.path()).unwrap();
        let project = store.add_project(code.path()).unwrap();
        let mut workspace = crate::domain::Workspace::create_with_params(
            vault_dir.path(),
            &SecretString::from("correct horse battery".to_owned()),
            KdfParams::OWASP_MIN,
        )
        .unwrap();
        let page = workspace
            .create_page("Life note", Some(project.id), None)
            .unwrap();

        // A Projects-only app holds no life scope, so the snapshot is empty
        // even though the vault is open and the page belongs to the project.
        let projects_only = AppScopes {
            sections: BTreeSet::from([PROJECTS_READ.to_owned()]),
            ..Default::default()
        };
        let empty = life_snapshot(workspace.store().conn(), projects_only).unwrap();
        assert!(empty.notes.is_empty());
        assert!(empty.links.is_empty());
        assert!(empty.tags.is_empty());

        // With life:read the same page is part of the project graph.
        let with_life = AppScopes {
            sections: BTreeSet::from([PROJECTS_READ.to_owned(), LIFE_READ.to_owned()]),
            ..Default::default()
        };
        let seen = life_snapshot(workspace.store().conn(), with_life).unwrap();
        assert_eq!(seen.notes, [(page.id, project.id, "Life note".to_owned())]);
    }

    #[test]
    fn the_graph_takes_life_notes_only_from_a_life_snapshot() {
        let mut fixture = fixture(false);
        let page = Uuid::now_v7();
        let snapshot = LifeSnapshot {
            notes: vec![(page, fixture.project, "Design notes".to_owned())],
            links: Vec::new(),
            tags: Vec::new(),
        };
        let id = fixture.project.to_string();
        let input = json!({"id": id});
        let changed = fixture.changed.clone();
        let callback = move || {
            changed.fetch_add(1, Ordering::SeqCst);
        };
        // A Projects-only app: the backend passes no snapshot.
        let without = respond(
            &mut fixture.store,
            &fixture.token,
            "project_graph",
            input.clone(),
            "tool",
            &callback,
            None,
        )
        .unwrap();
        assert!(!without.value.to_string().contains(&page.to_string()));
        // An app with life:read: the backend passes the filtered snapshot.
        let with = respond(
            &mut fixture.store,
            &fixture.token,
            "project_graph",
            input,
            "tool",
            &callback,
            Some(&snapshot),
        )
        .unwrap();
        assert!(with.value.to_string().contains(&page.to_string()));
    }

    #[test]
    fn a_locked_backend_lists_only_the_projects_tools() {
        let names: Vec<String> = crate::door::registry::describe()
            .into_iter()
            .filter(|tool| {
                tool["name"]
                    .as_str()
                    .and_then(crate::door::registry::find)
                    .is_some_and(|found| found.section.answers_locked())
            })
            .map(|tool| tool["name"].as_str().unwrap_or_default().to_owned())
            .collect();
        assert!(names.contains(&"list_projects".to_owned()));
        assert!(!names.contains(&"search".to_owned()));
    }
}
