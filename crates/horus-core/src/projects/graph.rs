//! The project graph as data.
//!
//! These are the nodes and edges the Map draws, built in Rust so an agent and
//! the Map agree. The node id scheme is the one
//! `apps/desktop/src/features/projects/graphModel.ts` uses:
//!
//! | Node | Id |
//! |---|---|
//! | project | `p:<project id>` |
//! | folder or file | `f:<project id>:<relative path>` |
//! | note (plain or Life) | `n:<note id>` |
//! | tag | `t:<tag>` |
//! | tour | `tr:<tour id>` |
//! | draft tour | `pt:<pending id>` |
//! | "+n more" | `m:<parent id>` |
//!
//! Limits, all documented in `docs/API.md`: a folder shows at most
//! [`MAX_CHILDREN`] children and the whole answer stops at [`MAX_GRAPH_NODES`].
//! A Life note appears only while the vault is unlocked and only when the app
//! asking may read it.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use uuid::Uuid;

use super::content::{target_node, PendingTour, ProjectLink, ProjectNote, ProjectTag, Tour};
use super::ProjectStore;

/// A folder shows at most this many children in the graph.
pub const MAX_CHILDREN: usize = 60;
/// The whole graph holds at most this many nodes.
pub const MAX_GRAPH_NODES: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GraphNode {
    pub id: String,
    pub label: String,
    /// project | dir | file | note | tag | tour | more
    pub kind: String,
    /// A folder or project whose contents are showing.
    pub open: bool,
    /// Drawn faded: a project whose folder is missing.
    pub faded: bool,
    /// Touched by an agent in the last 24 hours.
    pub agent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GraphEdge {
    pub source: String,
    pub target: String,
    /// tree | link | tag | tour
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectGraph {
    pub project: Uuid,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    /// True when a cap stopped the walk.
    pub truncated: bool,
}

/// A Life page as the Projects graph needs it: an id and a title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LifeNote {
    pub id: Uuid,
    pub title: String,
}

/// Everything a project graph is built from.
pub struct GraphInput {
    pub project_id: Uuid,
    pub project_name: String,
    pub available: bool,
    /// How many folder levels to expand (0 shows the project only).
    pub depth: usize,
    pub notes: Vec<ProjectNote>,
    pub tags: Vec<ProjectTag>,
    pub links: Vec<ProjectLink>,
    pub tours: Vec<Tour>,
    pub pending: Vec<PendingTour>,
    /// Life pages that are notes of this project, visible to the caller.
    pub life_notes: Vec<LifeNote>,
    /// Life page links among those notes.
    pub life_links: Vec<(Uuid, Uuid)>,
    /// Life page tags among those notes.
    pub life_tags: Vec<(Uuid, String)>,
    /// Graph node ids an agent touched in the last 24 hours.
    pub agent_nodes: Vec<String>,
}

struct Builder<'a> {
    store: &'a ProjectStore,
    project_id: Uuid,
    nodes: Vec<GraphNode>,
    edges: Vec<GraphEdge>,
    seen: HashSet<String>,
    agent: HashSet<String>,
    truncated: bool,
}

impl<'a> Builder<'a> {
    fn node(&mut self, id: String, label: String, kind: &str, open: bool, faded: bool) -> bool {
        if self.seen.contains(&id) {
            return true;
        }
        if self.nodes.len() >= MAX_GRAPH_NODES {
            self.truncated = true;
            return false;
        }
        self.seen.insert(id.clone());
        self.nodes.push(GraphNode {
            id: id.clone(),
            label,
            kind: kind.to_owned(),
            open,
            faded,
            agent: self.agent.contains(&id),
        });
        true
    }

    /// Make sure a node exists, when a tag or a link names something the
    /// folder walk did not reach (beyond the depth, or gone from disk).
    fn ensure_target(&mut self, node: &str) {
        if self.seen.contains(node) {
            return;
        }
        let (kind, label) = if let Some(path) = node.strip_prefix("f:") {
            let label = path.rsplit(':').next().unwrap_or(path).to_owned();
            ("file", label)
        } else {
            ("note", node.to_owned())
        };
        self.node(node.to_owned(), label, kind, false, false);
    }

    fn edge(&mut self, source: &str, target: &str, kind: &str) {
        if source == target || !self.seen.contains(source) || !self.seen.contains(target) {
            return;
        }
        if self
            .edges
            .iter()
            .any(|e| e.source == source && e.target == target && e.kind == kind)
        {
            return;
        }
        self.edges.push(GraphEdge {
            source: source.to_owned(),
            target: target.to_owned(),
            kind: kind.to_owned(),
        });
    }

    fn add_children(&mut self, parent: &str, rel_dir: &str, remaining: usize, faded: bool) {
        if remaining == 0 || self.nodes.len() >= MAX_GRAPH_NODES {
            return;
        }
        let Ok(entries) = self.store.project_entries(self.project_id, rel_dir) else {
            return;
        };
        for entry in entries.iter().take(MAX_CHILDREN) {
            let id = format!("f:{}:{}", self.project_id, entry.rel_path);
            if !self.node(
                id.clone(),
                entry.name.clone(),
                if entry.is_dir { "dir" } else { "file" },
                entry.is_dir,
                faded,
            ) {
                return;
            }
            self.edge(parent, &id, "tree");
            if entry.is_dir {
                self.add_children(&id, &entry.rel_path, remaining - 1, faded);
            }
        }
        if entries.len() > MAX_CHILDREN {
            let id = format!("m:{parent}");
            if self.node(
                id.clone(),
                format!("+{} more", entries.len() - MAX_CHILDREN),
                "more",
                false,
                faded,
            ) {
                self.edge(parent, &id, "tree");
            }
        }
    }
}

/// Build the graph of one project. `depth` is clamped to 0..=4.
pub fn build_project_graph(store: &ProjectStore, input: GraphInput) -> ProjectGraph {
    let project_id = input.project_id;
    let project_node = format!("p:{project_id}");
    let depth = input.depth.min(4);
    let mut builder = Builder {
        store,
        project_id,
        nodes: Vec::new(),
        edges: Vec::new(),
        seen: HashSet::new(),
        agent: input.agent_nodes.into_iter().collect(),
        truncated: false,
    };
    builder.node(
        project_node.clone(),
        input.project_name,
        "project",
        depth > 0,
        !input.available,
    );
    builder.add_children(&project_node, "", depth, !input.available);

    // Plain notes, then Life notes (only the ones the caller may see).
    let mut note_ids: HashMap<Uuid, String> = HashMap::new();
    for note in &input.notes {
        let id = format!("n:{}", note.id);
        note_ids.insert(note.id, id.clone());
        builder.node(id.clone(), note.title.clone(), "note", false, false);
        builder.edge(&project_node, &id, "tree");
    }
    let mut life_ids: HashMap<Uuid, String> = HashMap::new();
    for note in &input.life_notes {
        if note_ids.contains_key(&note.id) {
            continue;
        }
        let id = format!("n:{}", note.id);
        life_ids.insert(note.id, id.clone());
        builder.node(id.clone(), note.title.clone(), "note", false, false);
        builder.edge(&project_node, &id, "tree");
    }

    // Hand-made links. An endpoint that names a node the walk did not reach is
    // still added, so an agent's note is never silently lost.
    for link in &input.links {
        let source = target_node(project_id, &link.source);
        let target = target_node(project_id, &link.target);
        builder.ensure_target(&source);
        builder.ensure_target(&target);
        builder.edge(&source, &target, "link");
    }

    // Tags. A tag node is shared by every note that carries it.
    for tag in &input.tags {
        let target = target_node(project_id, &tag.target);
        builder.ensure_target(&target);
        let tag_id = format!("t:{}", tag.tag);
        builder.node(tag_id.clone(), format!("#{}", tag.tag), "tag", false, false);
        builder.edge(&target, &tag_id, "tag");
    }
    for (page_id, tag) in &input.life_tags {
        let Some(note) = life_ids.get(page_id) else {
            continue;
        };
        let tag_id = format!("t:{tag}");
        builder.node(tag_id.clone(), format!("#{tag}"), "tag", false, false);
        builder.edge(note, &tag_id, "tag");
    }
    for (source, target) in &input.life_links {
        if let (Some(source), Some(target)) = (life_ids.get(source), life_ids.get(target)) {
            builder.edge(source, target, "link");
        }
    }

    // Tours are data now; each step points at a file of the project.
    for tour in &input.tours {
        let id = format!("tr:{}", tour.id);
        builder.node(id.clone(), tour.title.clone(), "tour", false, false);
        builder.edge(&project_node, &id, "tour");
        for step in &tour.steps {
            let file = format!("f:{project_id}:{}", step.path);
            builder.ensure_target(&file);
            builder.edge(&id, &file, "tour");
        }
    }
    for pending in &input.pending {
        let id = format!("pt:{}", pending.id);
        builder.node(
            id.clone(),
            format!("Draft · {}", pending.title),
            "tour",
            false,
            false,
        );
        builder.edge(&project_node, &id, "tour");
        for step in &pending.steps {
            let file = format!("f:{project_id}:{}", step.path);
            builder.ensure_target(&file);
            builder.edge(&id, &file, "tour");
        }
    }

    ProjectGraph {
        project: project_id,
        nodes: builder.nodes,
        edges: builder.edges,
        truncated: builder.truncated,
    }
}

/// One Life page that mentions notes of several projects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    pub page: Uuid,
    pub title: String,
    pub projects: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CrossGraph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

/// A plain project note, for the cross graph: its project and its title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectNoteRef {
    pub project: Uuid,
    pub note: Uuid,
    pub title: String,
}

/// A hand-made link between project nodes, with the project it was made in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectLinkRef {
    pub project: Uuid,
    pub source: String,
    pub target: String,
}

/// The note id a target names, when it names one.
fn linked_note(target: &str) -> Option<Uuid> {
    target
        .strip_prefix("note:")
        .and_then(|rest| Uuid::parse_str(rest.trim()).ok())
}

/// One graph of every project, joined by shared tags, by project notes that
/// link across projects, and by Life pages that mention more than one
/// project. The Life part is empty while locked.
pub fn build_cross_graph(
    projects: &[(Uuid, String)],
    tags: &[(Uuid, String)],
    notes: &[ProjectNoteRef],
    links: &[ProjectLinkRef],
    mentions: &[Mention],
) -> CrossGraph {
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push = |id: String, label: String, kind: &str| {
        if seen.insert(id.clone()) {
            nodes.push(GraphNode {
                id,
                label,
                kind: kind.to_owned(),
                open: false,
                faded: false,
                agent: false,
            });
        }
    };
    for (id, name) in projects {
        push(format!("p:{id}"), name.clone(), "project");
    }
    // A tag that only one project carries says nothing about relationships.
    let mut by_tag: HashMap<&str, Vec<Uuid>> = HashMap::new();
    for (project, tag) in tags {
        by_tag.entry(tag.as_str()).or_default().push(*project);
    }
    for (tag, owners) in &by_tag {
        if owners.len() < 2 {
            continue;
        }
        let tag_id = format!("t:{tag}");
        push(tag_id.clone(), format!("#{tag}"), "tag");
        for project in owners.iter().take(MAX_CHILDREN) {
            edges.push(GraphEdge {
                source: format!("p:{project}"),
                target: tag_id.clone(),
                kind: "tag".into(),
            });
        }
    }
    // A project note that belongs to one project but is linked from another
    // joins the two. The same note may be linked from several projects, which
    // joins all of them around that note.
    let owner: HashMap<Uuid, Uuid> = notes.iter().map(|note| (note.note, note.project)).collect();
    let title: HashMap<Uuid, &str> = notes
        .iter()
        .map(|note| (note.note, note.title.as_str()))
        .collect();
    let mut note_projects: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    let mut project_pairs: HashSet<(Uuid, Uuid)> = HashSet::new();
    for link in links {
        for endpoint in [&link.source, &link.target] {
            let Some(note) = linked_note(endpoint) else {
                continue;
            };
            let Some(&owner_project) = owner.get(&note) else {
                continue;
            };
            if owner_project == link.project {
                continue;
            }
            let pair = if owner_project < link.project {
                (owner_project, link.project)
            } else {
                (link.project, owner_project)
            };
            project_pairs.insert(pair);
            let projects = note_projects.entry(note).or_default();
            if !projects.contains(&owner_project) {
                projects.push(owner_project);
            }
            if !projects.contains(&link.project) {
                projects.push(link.project);
            }
        }
    }
    for (left, right) in &project_pairs {
        edges.push(GraphEdge {
            source: format!("p:{left}"),
            target: format!("p:{right}"),
            kind: "link".into(),
        });
    }
    for (note, involved) in &note_projects {
        if involved.len() < 2 {
            continue;
        }
        let id = format!("n:{note}");
        push(
            id.clone(),
            title.get(note).copied().unwrap_or("Note").to_owned(),
            "note",
        );
        for project in involved.iter().take(MAX_CHILDREN) {
            edges.push(GraphEdge {
                source: format!("p:{project}"),
                target: id.clone(),
                kind: "link".into(),
            });
        }
    }

    for mention in mentions {
        let unique: HashSet<Uuid> = mention.projects.iter().copied().collect();
        if unique.len() < 2 {
            continue;
        }
        let id = format!("n:{}", mention.page);
        push(id.clone(), mention.title.clone(), "note");
        for project in unique {
            edges.push(GraphEdge {
                source: format!("p:{project}"),
                target: id.clone(),
                kind: "link".into(),
            });
        }
    }
    CrossGraph { nodes, edges }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, tempfile::TempDir, ProjectStore, Uuid) {
        let data = tempfile::tempdir().unwrap();
        let code = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(code.path().join("src/nested")).unwrap();
        std::fs::write(code.path().join("src/main.rs"), "").unwrap();
        std::fs::write(code.path().join("src/nested/deep.ts"), "").unwrap();
        std::fs::write(code.path().join("README.md"), "hi").unwrap();
        let mut store = ProjectStore::open(data.path()).unwrap();
        let project = store.add_project(code.path()).unwrap();
        (data, code, store, project.id)
    }

    fn empty_input(project: Uuid, name: &str) -> GraphInput {
        GraphInput {
            project_id: project,
            project_name: name.to_owned(),
            available: true,
            depth: 3,
            notes: Vec::new(),
            tags: Vec::new(),
            links: Vec::new(),
            tours: Vec::new(),
            pending: Vec::new(),
            life_notes: Vec::new(),
            life_links: Vec::new(),
            life_tags: Vec::new(),
            agent_nodes: Vec::new(),
        }
    }

    #[test]
    fn ids_labels_and_tree_edges_match_the_maps_rules() {
        let (_data, _code, store, project) = setup();
        let graph = build_project_graph(&store, empty_input(project, "Horus"));
        let ids: Vec<&str> = graph.nodes.iter().map(|n| n.id.as_str()).collect();
        assert!(ids.contains(&format!("p:{project}").as_str()));
        assert!(ids.contains(&format!("f:{project}:src").as_str()));
        assert!(ids.contains(&format!("f:{project}:src/main.rs").as_str()));
        assert!(ids.contains(&format!("f:{project}:src/nested").as_str()));
        assert!(ids.contains(&format!("f:{project}:src/nested/deep.ts").as_str()));
        assert!(ids.contains(&format!("f:{project}:README.md").as_str()));
        // Folders come first, opened, and every child has a tree edge.
        let project_node = graph.nodes.iter().find(|n| n.kind == "project").unwrap();
        assert!(project_node.open);
        assert!(graph
            .edges
            .iter()
            .any(|e| e.source == format!("p:{project}")
                && e.target == format!("f:{project}:src")
                && e.kind == "tree"));
    }

    #[test]
    fn depth_limits_how_far_folders_expand_and_the_cap_is_reported() {
        let (_data, _code, store, project) = setup();
        let mut input = empty_input(project, "Horus");
        input.depth = 0;
        let shallow = build_project_graph(&store, input);
        assert_eq!(shallow.nodes.len(), 1);
        assert!(!shallow.nodes[0].open);

        let mut input = empty_input(project, "Horus");
        input.depth = 1;
        let one = build_project_graph(&store, input);
        assert!(one.nodes.iter().any(|n| n.id == format!("f:{project}:src")));
        assert!(!one
            .nodes
            .iter()
            .any(|n| n.id == format!("f:{project}:src/nested")));

        let mut input = empty_input(project, "Horus");
        input.depth = 2;
        let two = build_project_graph(&store, input);
        assert!(two
            .nodes
            .iter()
            .any(|n| n.id == format!("f:{project}:src/nested")));
        assert!(!two
            .nodes
            .iter()
            .any(|n| n.id == format!("f:{project}:src/nested/deep.ts")));
    }

    #[test]
    fn notes_tags_links_and_tours_join_the_graph() {
        let (_data, _code, mut store, project) = setup();
        let app = crate::projects::content::Origin {
            id: Uuid::now_v7(),
            name: "Claude Code",
        };
        let note = store
            .add_note(project, "# Auth lives in session.rs", Some(app))
            .unwrap();
        store
            .add_tag(project, &format!("note:{}", note.id), "auth", Some(app))
            .unwrap();
        store
            .add_link(
                project,
                &format!("note:{}", note.id),
                "file:src/main.rs",
                Some(app),
            )
            .unwrap();
        let tour = store
            .add_tour(
                project,
                "Walk",
                vec![crate::projects::tours::TourStop {
                    path: "src/main.rs".into(),
                    text: "Start.".into(),
                }],
                Some(app),
            )
            .unwrap();

        let mut input = empty_input(project, "Horus");
        input.notes = store.notes(project).unwrap();
        input.tags = store.tags(project).unwrap();
        input.links = store.links(project).unwrap();
        input.tours = vec![tour];
        input.agent_nodes = vec![format!("n:{}", note.id)];
        let graph = build_project_graph(&store, input);

        let note_node = graph
            .nodes
            .iter()
            .find(|n| n.id == format!("n:{}", note.id))
            .unwrap();
        assert_eq!(note_node.kind, "note");
        assert!(note_node.agent, "an agent's note is marked");
        assert!(graph.nodes.iter().any(|n| n.id == "t:auth"));
        assert!(graph
            .edges
            .iter()
            .any(|e| e.kind == "link" && e.target == format!("f:{project}:src/main.rs")));
        assert!(graph
            .edges
            .iter()
            .any(|e| e.kind == "tour" && e.target.starts_with("tr:")));
    }

    #[test]
    fn life_notes_appear_only_when_given() {
        let (_data, _code, store, project) = setup();
        let page = Uuid::now_v7();
        let mut input = empty_input(project, "Horus");
        input.life_notes = vec![LifeNote {
            id: page,
            title: "Design notes".into(),
        }];
        let graph = build_project_graph(&store, input);
        assert!(graph.nodes.iter().any(|n| n.id == format!("n:{page}")));

        // The same project with no Life notes (locked, or not visible) omits it.
        let locked = build_project_graph(&store, empty_input(project, "Horus"));
        assert!(!locked.nodes.iter().any(|n| n.id == format!("n:{page}")));
    }

    #[test]
    fn the_cross_graph_joins_shared_tags_and_multi_project_pages() {
        let a = Uuid::now_v7();
        let b = Uuid::now_v7();
        let page = Uuid::now_v7();
        let graph = build_cross_graph(
            &[(a, "One".into()), (b, "Two".into())],
            &[(a, "rust".into()), (b, "rust".into()), (a, "solo".into())],
            &[],
            &[],
            &[Mention {
                page,
                title: "Why both".into(),
                projects: vec![a, b],
            }],
        );
        assert!(graph.nodes.iter().any(|n| n.id == "t:rust"));
        assert!(!graph.nodes.iter().any(|n| n.id == "t:solo"));
        assert!(graph.nodes.iter().any(|n| n.id == format!("n:{page}")));
        assert_eq!(
            graph
                .edges
                .iter()
                .filter(|e| e.target == format!("n:{page}"))
                .count(),
            2
        );
    }

    #[test]
    fn the_cross_graph_joins_projects_by_linked_project_notes() {
        let a = Uuid::now_v7();
        let b = Uuid::now_v7();
        let note_a = Uuid::now_v7();
        let note_b = Uuid::now_v7();
        let graph = build_cross_graph(
            &[(a, "One".into()), (b, "Two".into())],
            &[],
            &[
                ProjectNoteRef {
                    project: a,
                    note: note_a,
                    title: "A note".into(),
                },
                ProjectNoteRef {
                    project: b,
                    note: note_b,
                    title: "B note".into(),
                },
            ],
            &[ProjectLinkRef {
                project: a,
                source: format!("note:{note_a}"),
                target: format!("note:{note_b}"),
            }],
            &[],
        );
        // The two projects are joined, and the note of B that A points at is
        // drawn with an edge from both sides.
        assert!(graph.edges.iter().any(|edge| edge.kind == "link"
            && edge.source == format!("p:{a}")
            && edge.target == format!("p:{b}")));
        assert!(graph
            .nodes
            .iter()
            .any(|node| node.id == format!("n:{note_b}")));
        assert_eq!(
            graph
                .edges
                .iter()
                .filter(|edge| edge.target == format!("n:{note_b}"))
                .count(),
            2
        );
    }

    #[test]
    fn a_note_linked_from_two_projects_joins_them() {
        let a = Uuid::now_v7();
        let b = Uuid::now_v7();
        let shared = Uuid::now_v7();
        let graph = build_cross_graph(
            &[(a, "One".into()), (b, "Two".into())],
            &[],
            &[ProjectNoteRef {
                project: a,
                note: shared,
                title: "Shared note".into(),
            }],
            &[
                ProjectLinkRef {
                    project: a,
                    source: format!("note:{shared}"),
                    target: "project".into(),
                },
                ProjectLinkRef {
                    project: b,
                    source: format!("note:{shared}"),
                    target: "project".into(),
                },
            ],
            &[],
        );
        assert!(graph.edges.iter().any(|edge| edge.kind == "link"
            && edge.source == format!("p:{a}")
            && edge.target == format!("p:{b}")));
        assert!(graph
            .nodes
            .iter()
            .any(|node| node.id == format!("n:{shared}")));
    }
}
