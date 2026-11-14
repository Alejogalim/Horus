//! The owner's side of the plain Projects store: what the screens read and the
//! few things they write.
//!
//! Projects live in `projects.db`, so these commands do not need the vault. The
//! screens are only reachable while it is unlocked, and the commands that read
//! Life notes check the session.

use std::collections::HashMap;

use horus_core::projects::{
    self as plain_projects, ActivityEntry, AppSummary, ProjectLink, ProjectNote, ProjectTag,
    TourStep,
};
use horus_core::projects::{build_cross_graph, Mention, ProjectLinkRef, ProjectNoteRef};
use serde::Serialize;
use specta::Type;
use tauri::State;
use uuid::Uuid;

use crate::commands::AppState;
use crate::error::{ErrorCode, IpcError};

type IpcResult<T> = Result<T, IpcError>;

fn parse_id(text: &str) -> IpcResult<Uuid> {
    Uuid::parse_str(text).map_err(|_| IpcError::new(ErrorCode::InvalidInput, "invalid project id"))
}

#[derive(Debug, Serialize, Type)]
pub struct ProjectNoteDto {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub markdown: String,
    /// The app that wrote it, when an agent did.
    pub origin_app: Option<String>,
    pub created_at: f64,
    pub updated_at: f64,
}

impl From<ProjectNote> for ProjectNoteDto {
    fn from(note: ProjectNote) -> Self {
        Self {
            id: note.id.to_string(),
            project_id: note.project_id.to_string(),
            title: note.title,
            markdown: note.markdown,
            origin_app: note.origin_app,
            created_at: note.created_at as f64,
            updated_at: note.updated_at as f64,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct ProjectTagDto {
    pub target: String,
    pub tag: String,
    pub origin_app: Option<String>,
    pub created_at: f64,
}

impl From<ProjectTag> for ProjectTagDto {
    fn from(tag: ProjectTag) -> Self {
        Self {
            target: tag.target,
            tag: tag.tag,
            origin_app: tag.origin_app,
            created_at: tag.created_at as f64,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct ProjectLinkDto {
    pub id: String,
    pub source: String,
    pub target: String,
    pub origin_app: Option<String>,
    pub created_at: f64,
}

impl From<ProjectLink> for ProjectLinkDto {
    fn from(link: ProjectLink) -> Self {
        Self {
            id: link.id.to_string(),
            source: link.source,
            target: link.target,
            origin_app: link.origin_app,
            created_at: link.created_at as f64,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct TourStepDto {
    pub position: f64,
    pub path: String,
    pub note: String,
    pub origin_app: Option<String>,
    pub created_at: f64,
}

impl From<TourStep> for TourStepDto {
    fn from(step: TourStep) -> Self {
        Self {
            position: step.position as f64,
            path: step.path,
            note: step.note,
            origin_app: step.origin_app,
            created_at: step.created_at as f64,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct TourDto {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub origin_app: Option<String>,
    pub created_at: f64,
    pub updated_at: f64,
    pub steps: Vec<TourStepDto>,
}

impl From<plain_projects::Tour> for TourDto {
    fn from(tour: plain_projects::Tour) -> Self {
        Self {
            id: tour.id.to_string(),
            project_id: tour.project_id.to_string(),
            title: tour.title,
            origin_app: tour.origin_app,
            created_at: tour.created_at as f64,
            updated_at: tour.updated_at as f64,
            steps: tour.steps.into_iter().map(TourStepDto::from).collect(),
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct PendingTourDto {
    pub id: String,
    pub project_id: String,
    pub project_name: String,
    pub title: String,
    pub origin_app: String,
    pub created_at: f64,
    pub steps: Vec<TourStepDto>,
}

impl From<plain_projects::PendingTour> for PendingTourDto {
    fn from(draft: plain_projects::PendingTour) -> Self {
        let origin = draft.origin_app.clone();
        let created_at = draft.created_at;
        let steps = draft
            .steps
            .into_iter()
            .enumerate()
            .map(|(position, step)| TourStepDto {
                position: position as f64,
                path: step.path,
                note: step.text,
                origin_app: Some(origin.clone()),
                created_at: created_at as f64,
            })
            .collect();
        Self {
            id: draft.id.to_string(),
            project_id: draft.project_id.to_string(),
            project_name: draft.project_name,
            title: draft.title,
            origin_app: draft.origin_app,
            created_at: created_at as f64,
            steps,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct ActivityDto {
    pub id: String,
    pub project_id: String,
    pub app_id: String,
    pub app_name: String,
    pub kind: String,
    pub target: String,
    pub label: String,
    pub at: f64,
}

impl From<ActivityEntry> for ActivityDto {
    fn from(entry: ActivityEntry) -> Self {
        Self {
            id: entry.id.to_string(),
            project_id: entry.project_id.to_string(),
            app_id: entry.app_id,
            app_name: entry.app_name,
            kind: entry.kind,
            target: entry.target,
            label: entry.label,
            at: entry.at as f64,
        }
    }
}

#[derive(Debug, Serialize, Type)]
pub struct AppSummaryDto {
    pub app_name: String,
    pub notes: f64,
    pub tags: f64,
    pub links: f64,
    pub tour_steps: f64,
}

impl From<AppSummary> for AppSummaryDto {
    fn from(summary: AppSummary) -> Self {
        Self {
            app_name: summary.app_name,
            notes: summary.notes as f64,
            tags: summary.tags as f64,
            links: summary.links as f64,
            tour_steps: summary.tour_steps as f64,
        }
    }
}

/// Everything the Projects screens show about one project's plain data.
#[derive(Debug, Serialize, Type)]
pub struct ProjectContentDto {
    pub notes: Vec<ProjectNoteDto>,
    pub tags: Vec<ProjectTagDto>,
    pub links: Vec<ProjectLinkDto>,
    pub tours: Vec<TourDto>,
    pub pending_tours: Vec<PendingTourDto>,
    pub activity: Vec<ActivityDto>,
    pub apps: Vec<AppSummaryDto>,
}

#[tauri::command]
#[specta::specta]
pub async fn project_content(
    state: State<'_, AppState>,
    project_id: String,
) -> IpcResult<ProjectContentDto> {
    let id = parse_id(&project_id)?;
    state.with_projects(|store| {
        let since = plain_projects::now_ms() - 24 * 60 * 60 * 1000;
        Ok(ProjectContentDto {
            notes: store.notes(id)?.into_iter().map(Into::into).collect(),
            tags: store.tags(id)?.into_iter().map(Into::into).collect(),
            links: store.links(id)?.into_iter().map(Into::into).collect(),
            tours: store.tours(id)?.into_iter().map(Into::into).collect(),
            pending_tours: store
                .pending_tours(Some(id))?
                .into_iter()
                .map(Into::into)
                .collect(),
            activity: store
                .activity(Some(id), Some(since))?
                .into_iter()
                .map(Into::into)
                .collect(),
            apps: store
                .app_summaries(id)?
                .into_iter()
                .map(Into::into)
                .collect(),
        })
    })
}

/// The owner writes a plain Markdown note into a project, optionally about one
/// of its folders or files (`about` is `folder:<path>` or `file:<path>`; the
/// path is checked against the project root). No origin app.
#[tauri::command]
#[specta::specta]
pub async fn project_note_add(
    state: State<'_, AppState>,
    project_id: String,
    markdown: String,
    about: Option<String>,
) -> IpcResult<ProjectNoteDto> {
    let id = parse_id(&project_id)?;
    state.with_projects(|store| {
        Ok(store
            .add_note_about(id, &markdown, about.as_deref())?
            .into())
    })
}

/// Every draft tour waiting for review, or one project's.
#[tauri::command]
#[specta::specta]
pub async fn project_pending_tours(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> IpcResult<Vec<PendingTourDto>> {
    let id = project_id.as_deref().map(parse_id).transpose()?;
    state.with_projects(|store| {
        Ok(store
            .pending_tours(id)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Turn a draft into a real tour the Map can play.
#[tauri::command]
#[specta::specta]
pub async fn project_accept_tour(state: State<'_, AppState>, id: String) -> IpcResult<TourDto> {
    let id = Uuid::parse_str(&id)
        .map_err(|_| IpcError::new(ErrorCode::InvalidInput, "invalid tour id"))?;
    let tour = state.with_projects(|store| Ok(store.accept_pending_tour(id)?.into()))?;
    Ok(tour)
}

#[tauri::command]
#[specta::specta]
pub async fn project_reject_tour(state: State<'_, AppState>, id: String) -> IpcResult<()> {
    let id = Uuid::parse_str(&id)
        .map_err(|_| IpcError::new(ErrorCode::InvalidInput, "invalid tour id"))?;
    state.with_projects(|store| store.reject_pending_tour(id))
}

#[derive(Debug, Serialize, Type)]
pub struct GraphNodeDto {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub open: bool,
    pub faded: bool,
    pub agent: bool,
}

#[derive(Debug, Serialize, Type)]
pub struct GraphEdgeDto {
    pub source: String,
    pub target: String,
    pub kind: String,
}

#[derive(Debug, Serialize, Type)]
pub struct CrossGraphDto {
    pub nodes: Vec<GraphNodeDto>,
    pub edges: Vec<GraphEdgeDto>,
}

/// One graph of every project, joined by shared tags and by Life pages that
/// mention more than one project. The Life part is only read while unlocked.
#[tauri::command]
#[specta::specta]
pub async fn project_cross_graph(state: State<'_, AppState>) -> IpcResult<CrossGraphDto> {
    // The Life part first, under the session lock only; the plain store is
    // taken afterwards so the two locks are never held the other way round.
    let mentions = life_mentions(&state);
    let (projects, tags, notes, links) = state.with_projects(|store| {
        let projects = store
            .list_projects()?
            .into_iter()
            .map(|project| (project.id, project.name))
            .collect::<Vec<_>>();
        let mut tags = Vec::new();
        let mut notes = Vec::new();
        let mut links = Vec::new();
        for (project, _) in &projects {
            for tag in store.tags(*project)? {
                tags.push((*project, tag.tag));
            }
            for note in store.notes(*project)? {
                notes.push(ProjectNoteRef {
                    project: *project,
                    note: note.id,
                    title: note.title,
                });
            }
            for link in store.links(*project)? {
                links.push(ProjectLinkRef {
                    project: *project,
                    source: link.source,
                    target: link.target,
                });
            }
        }
        Ok((projects, tags, notes, links))
    })?;
    let graph = build_cross_graph(&projects, &tags, &notes, &links, &mentions);
    Ok(CrossGraphDto {
        nodes: graph
            .nodes
            .into_iter()
            .map(|node| GraphNodeDto {
                id: node.id,
                label: node.label,
                kind: node.kind,
                open: node.open,
                faded: node.faded,
                agent: node.agent,
            })
            .collect(),
        edges: graph
            .edges
            .into_iter()
            .map(|edge| GraphEdgeDto {
                source: edge.source,
                target: edge.target,
                kind: edge.kind,
            })
            .collect(),
    })
}

/// Life pages that link to pages belonging to at least two different projects.
fn life_mentions(state: &AppState) -> Vec<Mention> {
    state
        .session()
        .with(|workspace| {
            let conn = workspace.store().conn();
            let mut stmt = conn
                .prepare(
                    "SELECT pl.source_id, target.project_id, source.title
                     FROM page_links pl
                     JOIN pages target ON target.id = pl.target_id
                     JOIN pages source ON source.id = pl.source_id
                     WHERE target.project_id IS NOT NULL
                       AND target.deleted_at IS NULL
                       AND source.deleted_at IS NULL",
                )
                .ok()?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })
                .ok()?;
            let mut grouped: HashMap<Uuid, (String, Vec<Uuid>)> = HashMap::new();
            for row in rows.flatten() {
                let (Ok(source), Ok(project)) = (Uuid::parse_str(&row.0), Uuid::parse_str(&row.1))
                else {
                    continue;
                };
                let entry = grouped
                    .entry(source)
                    .or_insert_with(|| (row.2.clone(), Vec::new()));
                if !entry.1.contains(&project) {
                    entry.1.push(project);
                }
            }
            Some(
                grouped
                    .into_iter()
                    .filter(|(_, (_, projects))| projects.len() > 1)
                    .map(|(page, (title, projects))| Mention {
                        page,
                        title,
                        projects,
                    })
                    .collect(),
            )
        })
        .flatten()
        .unwrap_or_default()
}
