import { useMemo, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../components/Icon";
import type {
  FileEntry,
  Page,
  PendingTour,
  Project,
  ProjectContent,
  ProjectTour,
} from "../../lib/ipc";
import type { ProjectFile } from "../../lib/projectInfo";
import { countLabel, formatBytes, percentOf, relativeTime, shortenFilePath } from "./dashboard";
import { recentFiles } from "./files";
import { FileTree } from "./FileTree";
import { languageClass, LanguageBar } from "./LanguageBar";
import { PreviewPane } from "./PreviewPane";
import { useProjectDetails } from "./projectData";
import { findTourNote } from "./tour";

interface Props {
  project: Project;
  pages: Page[];
  /** The plain project data: notes, tags, links, tours and activity. */
  content: ProjectContent | null;
  /** Expanded folders and their contents, shared with the Map. */
  open: Map<string, FileEntry[]>;
  /** Every file of the project; null while it is being read. */
  files: ProjectFile[] | null;
  /** The file shown in the preview, relative to the project folder. */
  preview: string | null;
  onBack: () => void;
  onMap: () => void;
  onStartTour: () => void;
  /** Follows a tour that is stored as data. */
  onStartTourId: (tour: ProjectTour) => void;
  /** Writes a plain Markdown note owned by the person. */
  onNewNoteSave: (markdown: string) => Promise<boolean>;
  onAcceptTour: (draft: PendingTour) => void;
  onRejectTour: (draft: PendingTour) => void;
  onOpenFolder: () => void;
  onOpenFile: (relPath: string) => void;
  onToggleFolder: (relDir: string) => void;
  onPreview: (relPath: string) => void;
  /** Expands a file's folders, then previews it. */
  onRevealFile: (relPath: string) => void;
  onRelink: () => void;
  onRename: (name: string) => Promise<boolean>;
  onNewNote: () => void;
  onOpenPage: (pageId: string) => void;
  onReport: (message: string) => void;
}

/** A project's name, editable in place. Saves on blur or Enter. */
function NameField({ value, onSave }: { value: string; onSave: (name: string) => Promise<boolean> }) {
  const [draft, setDraft] = useState(value);
  // A rename from elsewhere replaces the draft unless it is what was just typed.
  const [shown, setShown] = useState(value);
  /** Set by Escape, so blurring after it does not save the discarded text. */
  const skip = useRef(false);
  if (shown !== value) {
    setShown(value);
    if (draft.trim() === shown.trim()) setDraft(value);
  }

  const commit = () => {
    if (skip.current) {
      skip.current = false;
      return;
    }
    const next = draft.replace(/\s+/g, " ").trim();
    if (!next || next === value) {
      setDraft(value);
      return;
    }
    void onSave(next).then((saved) => {
      if (!saved) setDraft(value);
    });
  };

  return (
    <input
      className="project-name"
      value={draft}
      aria-label="Project name"
      spellCheck={false}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={commit}
      onKeyDown={(event) => {
        if (event.key === "Enter") {
          event.preventDefault();
          event.currentTarget.blur();
        } else if (event.key === "Escape") {
          skip.current = true;
          setDraft(value);
          event.currentTarget.blur();
        }
      }}
    />
  );
}

function Panel({ title, wide, children }: { title: string; wide?: boolean; children: ReactNode }) {
  return (
    <section className={`project-panel${wide ? " project-panel-wide" : ""}`}>
      <h4 className="project-panel-title">{title}</h4>
      {children}
    </section>
  );
}

const MAX_CHANGES = 20;

/** The full page of one project, opened from its card. */
export function ProjectPage({
  project,
  pages,
  content,
  open,
  files,
  preview,
  onBack,
  onMap,
  onStartTour,
  onOpenFolder,
  onOpenFile,
  onToggleFolder,
  onPreview,
  onRevealFile,
  onRelink,
  onRename,
  onNewNote,
  onOpenPage,
  onReport,
  onStartTourId,
  onNewNoteSave,
  onAcceptTour,
  onRejectTour,
}: Props) {
  /** The note composer, and which plain notes are open. */
  const [composing, setComposing] = useState(false);
  const [draft, setDraft] = useState("");
  const [saving, setSaving] = useState(false);
  const [openNote, setOpenNote] = useState<string | null>(null);
  const list = useMemo(() => [project], [project]);
  const details = useProjectDetails(list);
  const summary = details.get(project.id)?.summary ?? null;
  const git = details.get(project.id)?.git ?? null;
  const loading = details.get(project.id) === undefined;
  const missing = !project.available || details.get(project.id)?.unavailable === true;
  const failed = details.get(project.id)?.failed === true;

  const notes = useMemo(
    () => pages.filter((page) => page.projectId === project.id).sort((a, b) => b.updatedAt - a.updatedAt),
    [pages, project.id],
  );
  const plainNotes = content?.notes ?? [];
  const drafts = content?.pendingTours ?? [];
  const tours = content?.tours ?? [];

  const languages = summary?.languages ?? [];
  const tourNote = useMemo(() => findTourNote(pages, project.id), [pages, project.id]);
  const languageTotal = languages.reduce((sum, language) => sum + language.bytes, 0);
  /** Why there is nothing to show, while reading or if the folder failed. */
  const noDisk = loading ? "Reading…" : failed ? "This folder couldn't be read." : null;
  const recent = useMemo(() => (files ? recentFiles(files, 10) : []), [files]);

  return (
    <div className="project-page">
      <header className="project-head">
        <button className="icon-btn" onClick={onBack} title="Back to all projects">
          <Icon name="back" />
          <span className="sr-only">Back to all projects</span>
        </button>
        <div className="project-heading">
          <NameField key={project.id} value={project.name} onSave={onRename} />
          <p className="project-path">{project.path ?? "No folder on this device"}</p>
          <p className="project-note">
            {summary
              ? `${countLabel(summary.files, "file", "files")} · ${countLabel(summary.dirs, "folder", "folders")} · ${formatBytes(summary.bytes)} · changed ${relativeTime(summary.modifiedAt)}`
              : missing
                ? "The folder is missing, so it can't be read."
                : (noDisk ?? "No files counted yet.")}
          </p>
        </div>
      </header>

      {missing && (
        <div className="project-missing">
          <p>This folder can't be found right now, so its files aren't shown. Its notes are still here.</p>
          <button className="btn btn-primary" onClick={onRelink}>
            Choose folder again
          </button>
        </div>
      )}

      <div className="project-actions">
        <button className="btn btn-primary" onClick={onOpenFolder} disabled={missing}>
          <Icon name="folder" />
          Open folder
        </button>
        <button className="btn btn-quiet" onClick={onMap}>
          <Icon name="map" />
          Map
        </button>
        {tourNote && !missing && (
          <button className="btn btn-quiet" onClick={onStartTour}>
            <Icon name="chevron" />
            Start tour
          </button>
        )}
        {!missing && (
          <button className="btn btn-quiet" onClick={onRelink}>
            Choose folder again
          </button>
        )}
      </div>

      {!missing && (
        <div className="project-explorer">
          <aside className="project-files" aria-label="Files">
            <p className="project-panel-title">
              Files
              <span className="project-files-hint">Ctrl+P</span>
            </p>
            <FileTree
              projectId={project.id}
              open={open}
              selected={preview}
              onToggle={onToggleFolder}
              onSelect={onPreview}
            />
          </aside>
          <PreviewPane
            projectId={project.id}
            relPath={preview}
            onOpen={onOpenFile}
            onError={onReport}
          />
        </div>
      )}

      <div className="project-grid">
        <Panel title={summary?.readme ? `README · ${summary.readme.name}` : "README"} wide>
          {summary?.readme ? (
            <pre className="readme-text">{summary.readme.excerpt}</pre>
          ) : (
            <p className="project-none">{noDisk ?? "This project has no README."}</p>
          )}
        </Panel>

        <Panel title="Recently changed">
          {files === null ? (
            <p className="project-none">{noDisk ?? "Reading the folder…"}</p>
          ) : recent.length === 0 ? (
            <p className="project-none">{noDisk ?? "No files yet."}</p>
          ) : (
            <ul className="recent-list">
              {recent.map((file) => {
                // The file name always reads in full; the folder before it is
                // shortened, and the whole path stays in the tooltip.
                const short = shortenFilePath(file.path);
                const cut = short.lastIndexOf("/");
                return (
                  <li key={file.path}>
                    <button
                      className="recent-row"
                      aria-current={preview === file.path ? "true" : undefined}
                      onClick={() => onRevealFile(file.path)}
                      title={file.path}
                    >
                      <span className="recent-name">
                        {cut >= 0 && <span className="recent-folder">{short.slice(0, cut + 1)}</span>}
                        {cut >= 0 ? short.slice(cut + 1) : short}
                      </span>
                      <span className="recent-when">{relativeTime(file.modifiedAt)}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </Panel>

        <Panel title="Languages">
          {languages.length === 0 ? (
            <p className="project-none">{noDisk ?? "No files counted yet."}</p>
          ) : (
            <>
              <LanguageBar languages={languages} />
              <ul className="lang-list">
                {languages.map((language, index) => (
                  <li key={language.name} className="lang-row">
                    <span className={`lang-swatch ${languageClass(index)}`} aria-hidden="true" />
                    <span className="lang-name">{language.name}</span>
                    <span className="lang-share">{percentOf(language.bytes, languageTotal)}%</span>
                    <span className="lang-size">{formatBytes(language.bytes)}</span>
                  </li>
                ))}
              </ul>
              {summary?.truncated && (
                <p className="project-foot">The folder is large: totals stop at 50,000 entries.</p>
              )}
            </>
          )}
        </Panel>

        <Panel title="Recent commits">
          {git === null ? (
            <p className="project-none">{noDisk ?? "Not a git repository, or git isn't installed."}</p>
          ) : git.commits.length === 0 ? (
            <p className="project-none">No commits yet.</p>
          ) : (
            <ol className="commit-list">
              {git.commits.map((commit) => (
                <li key={commit.hash} className="commit-item">
                  <span className="commit-top">
                    <code className="commit-hash">{commit.hash}</code>
                    <span className="commit-subject" title={commit.subject}>
                      {commit.subject}
                    </span>
                  </span>
                  <span className="commit-meta">
                    {commit.author} · {relativeTime(commit.at)}
                  </span>
                </li>
              ))}
            </ol>
          )}
        </Panel>

        <Panel title="Uncommitted changes">
          {git === null ? (
            <p className="project-none">{noDisk ?? "No changes to show without git."}</p>
          ) : git.changed.length === 0 ? (
            <p className="project-none">Nothing is uncommitted.</p>
          ) : (
            <ul className="changed-list">
              {git.changed.slice(0, MAX_CHANGES).map((change) => (
                <li key={change.path} className="changed-row">
                  <code className="changed-status">{change.status.trim() || "?"}</code>
                  <span className="changed-path" title={change.path}>
                    {change.path}
                  </span>
                </li>
              ))}
              {git.changed.length > MAX_CHANGES && (
                <li className="project-foot">and {git.changed.length - MAX_CHANGES} more</li>
              )}
            </ul>
          )}
        </Panel>

        <Panel title={`Notes · ${notes.length + plainNotes.length}`}>
          {notes.length === 0 && plainNotes.length === 0 ? (
            <p className="project-none">No notes for this project yet.</p>
          ) : (
            <ul className="project-notes">
              {plainNotes.map((note) => (
                <li key={note.id}>
                  <button
                    className="note-link"
                    aria-expanded={openNote === note.id}
                    onClick={() => setOpenNote((current) => (current === note.id ? null : note.id))}
                  >
                    <span className="note-title">
                      {note.title || "Untitled"}
                      {note.originApp && <span className="origin-badge">from {note.originApp}</span>}
                    </span>
                    <span className="note-when">{relativeTime(note.updatedAt)}</span>
                  </button>
                  {openNote === note.id && <pre className="note-plain">{note.markdown}</pre>}
                </li>
              ))}
              {notes.map((page) => (
                <li key={page.id}>
                  <button className="note-link" onClick={() => onOpenPage(page.id)}>
                    <span className="note-title">{page.title || "Untitled"}</span>
                    <span className="note-when">{relativeTime(page.updatedAt)}</span>
                  </button>
                </li>
              ))}
            </ul>
          )}
          {composing ? (
            <div className="note-compose">
              <textarea
                className="note-input"
                value={draft}
                placeholder="Write a note in Markdown…"
                aria-label="New project note"
                rows={5}
                onChange={(event) => setDraft(event.target.value)}
              />
              <div className="note-compose-actions">
                <button
                  className="btn btn-primary"
                  disabled={saving || draft.trim() === ""}
                  onClick={async () => {
                    setSaving(true);
                    const saved = await onNewNoteSave(draft);
                    setSaving(false);
                    if (saved) {
                      setDraft("");
                      setComposing(false);
                    }
                  }}
                >
                  Save note
                </button>
                <button
                  className="btn btn-quiet"
                  onClick={() => {
                    setComposing(false);
                    setDraft("");
                  }}
                >
                  Cancel
                </button>
              </div>
            </div>
          ) : (
            <button
              className="btn btn-quiet project-note-btn"
              onClick={() => {
                setComposing(true);
                onNewNote();
              }}
            >
              <Icon name="plus" />
              New note
            </button>
          )}
        </Panel>

        {drafts.length > 0 && (
          <Panel title={`Tours waiting · ${drafts.length}`} wide>
            <p className="project-none">
              An app drafted these walks through the project. Accept one to make it playable.
            </p>
            <ul className="project-notes">
              {drafts.map((tour) => (
                <li key={tour.id} className="draft-tour">
                  <span className="note-title">
                    {tour.title}
                    <span className="origin-badge">from {tour.originApp}</span>
                  </span>
                  <span className="note-when">
                    {countLabel(tour.steps.length, "stop", "stops")}
                  </span>
                  <span className="draft-actions">
                    <button className="btn btn-primary" onClick={() => onAcceptTour(tour)}>
                      Accept
                    </button>
                    <button className="btn btn-quiet" onClick={() => onRejectTour(tour)}>
                      Reject
                    </button>
                  </span>
                </li>
              ))}
            </ul>
          </Panel>
        )}

        {tours.length > 0 && (
          <Panel title={`Tours · ${tours.length}`}>
            <ul className="project-notes">
              {tours.map((tour) => (
                <li key={tour.id}>
                  <button className="note-link" onClick={() => onStartTourId(tour)}>
                    <span className="note-title">
                      {tour.title}
                      {tour.originApp && <span className="origin-badge">from {tour.originApp}</span>}
                    </span>
                    <span className="note-when">
                      {countLabel(tour.steps.length, "stop", "stops")}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          </Panel>
        )}

        {content && content.apps.length > 0 && (
          <Panel title="What apps added">
            <ul className="agent-list">
              {content.apps.map((app) => (
                <li key={app.appName} className="agent-row">
                  <span className="agent-name">{app.appName}</span>
                  <span className="agent-what">
                    {[
                      app.notes > 0 ? countLabel(app.notes, "note", "notes") : null,
                      app.tags > 0 ? countLabel(app.tags, "tag", "tags") : null,
                      app.links > 0 ? countLabel(app.links, "link", "links") : null,
                      app.tourSteps > 0 ? countLabel(app.tourSteps, "tour step", "tour steps") : null,
                    ]
                      .filter(Boolean)
                      .join(", ")}
                  </span>
                </li>
              ))}
            </ul>
            <p className="project-foot">Marked in the graph for a day after each write.</p>
          </Panel>
        )}
      </div>
    </div>
  );
}
