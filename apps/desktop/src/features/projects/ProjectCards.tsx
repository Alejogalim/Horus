import { useMemo, useState } from "react";
import { Icon } from "../../components/Icon";
import { HorusMark } from "../../components/HorusMark";
import type { Page, Project, ProjectContent } from "../../lib/ipc";
import {
  countLabel,
  formatBytes,
  isPinned,
  orderProjects,
  readProjectPrefs,
  relativeTime,
  shortenPath,
  togglePinned,
  writeProjectPrefs,
  type ProjectPrefs,
  type ProjectSort,
} from "./dashboard";
import { LanguageBar } from "./LanguageBar";
import { useProjectDetails, type ProjectDetails } from "./projectData";

interface Props {
  projects: Project[];
  pages: Page[];
  /** Plain project data, so the note count includes agent-written notes. */
  content: Map<string, ProjectContent>;
  adding: boolean;
  onAdd: () => void;
  onOpen: (project: Project) => void;
  onRelink: (project: Project) => void;
}

function Card({
  project,
  details,
  notes,
  pinned,
  onOpen,
  onRelink,
  onTogglePin,
}: {
  project: Project;
  details: ProjectDetails | undefined;
  notes: number;
  pinned: boolean;
  onOpen: (project: Project) => void;
  onRelink: (project: Project) => void;
  onTogglePin: (projectId: string) => void;
}) {
  const summary = details?.summary ?? null;
  const git = details?.git ?? null;
  const missing = !project.available || details?.unavailable === true;
  const lastCommit = git?.commits[0] ?? null;

  return (
    <article className="project-card" data-missing={missing || undefined}>
      <button className="card-open" onClick={() => onOpen(project)} aria-label={`Open ${project.name}`} />
      <header className="card-head">
        <h3 className="card-name">{project.name}</h3>
        <button
          className="card-pin"
          aria-pressed={pinned}
          title={pinned ? "Unpin from the top" : "Pin to the top"}
          onClick={() => onTogglePin(project.id)}
        >
          <Icon name="pin" />
          <span className="sr-only">{pinned ? `Unpin ${project.name}` : `Pin ${project.name}`}</span>
        </button>
      </header>
      <p className="card-path">{project.path ? shortenPath(project.path) : "No folder on this device"}</p>

      {missing ? (
        <>
          <p className="card-stats">
            <span className="card-badge">missing</span>
            <span>{countLabel(notes, "note", "notes")}</span>
          </p>
          <button className="btn btn-quiet card-action" onClick={() => onRelink(project)}>
            Choose folder again
          </button>
        </>
      ) : details === undefined ? (
        <div className="card-skeleton" aria-label="Reading the folder">
          <span />
          <span />
          <span />
        </div>
      ) : details.failed ? (
        <p className="card-note">This folder couldn't be read.</p>
      ) : (
        <>
          <LanguageBar languages={summary?.languages ?? []} />
          <p className="card-stats">
            <span>{countLabel(summary?.files ?? 0, "file", "files")}</span>
            <span>{formatBytes(summary?.bytes ?? 0)}</span>
            <span>{countLabel(notes, "note", "notes")}</span>
          </p>
          <p className="card-note">
            {summary && summary.modifiedAt !== null ? `Changed ${relativeTime(summary.modifiedAt)}` : "No files yet"}
          </p>
        </>
      )}

      {git && !missing && (
        <p className="card-git">
          <span className="card-branch">{git.branch ?? "detached"}</span>
          <span>{lastCommit ? `last commit ${relativeTime(lastCommit.at)}` : "no commits yet"}</span>
        </p>
      )}
    </article>
  );
}

/** The Projects view: one card per project, pinned first, in the chosen order. */
export function ProjectCards({ projects, pages, content, adding, onAdd, onOpen, onRelink }: Props) {
  const [prefs, setPrefs] = useState<ProjectPrefs>(readProjectPrefs);
  const details = useProjectDetails(projects);

  const save = (next: ProjectPrefs) => {
    setPrefs(next);
    writeProjectPrefs(next);
  };

  const notes = useMemo(() => {
    const counts = new Map<string, number>();
    for (const page of pages) {
      if (page.projectId) counts.set(page.projectId, (counts.get(page.projectId) ?? 0) + 1);
    }
    for (const [projectId, data] of content) {
      counts.set(projectId, (counts.get(projectId) ?? 0) + data.notes.length);
    }
    return counts;
  }, [pages, content]);

  const ordered = useMemo(
    () => orderProjects(projects, prefs, (project) => details.get(project.id)?.summary?.modifiedAt ?? 0),
    [projects, prefs, details],
  );

  const setSort = (sort: ProjectSort) => {
    if (sort !== prefs.sort) save({ ...prefs, sort });
  };

  const pinnedCount = projects.filter((project) => isPinned(prefs, project.id)).length;

  if (projects.length === 0) {
    return (
      <div className="blank">
        <HorusMark />
        <h1 className="blank-title">Your projects, side by side</h1>
        <p className="blank-text">
          Choose a folder, or drag one onto this window. Each project gets a card with what is inside it and what
          changed recently; a note is anything you write about it in Horus.
        </p>
        <button className="btn btn-primary" onClick={onAdd} disabled={adding}>
          <Icon name="plus" />
          Add folder
        </button>
      </div>
    );
  }

  return (
    <div className="dashboard">
      <div className="dashboard-bar">
        <p className="dashboard-note">
          {countLabel(projects.length, "project", "projects")}
          {pinnedCount > 0 && ` · ${countLabel(pinnedCount, "pinned", "pinned")}`}
        </p>
        <div className="sort-control" role="group" aria-label="Sort projects">
          {(["recent", "name"] as const).map((value) => (
            <button
              key={value}
              className="sort-btn"
              aria-pressed={prefs.sort === value}
              onClick={() => setSort(value)}
            >
              {value === "recent" ? "Recent" : "Name"}
            </button>
          ))}
        </div>
      </div>

      <ul className="project-cards">
        {ordered.map((project) => (
          <li key={project.id}>
            <Card
              project={project}
              details={details.get(project.id)}
              notes={notes.get(project.id) ?? 0}
              pinned={isPinned(prefs, project.id)}
              onOpen={onOpen}
              onRelink={onRelink}
              onTogglePin={(projectId) => save(togglePinned(prefs, projectId))}
            />
          </li>
        ))}
      </ul>
    </div>
  );
}
