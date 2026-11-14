/**
 * Reads the summary and git details of the cards on screen. The data comes
 * from `projectInfo`, which the backend fills with real calls.
 */
import { useEffect, useState } from "react";
import { IpcCallError, type Project } from "../../lib/ipc";
import { projectInfo, type GitInfo, type ProjectSummary } from "../../lib/projectInfo";

export interface ProjectDetails {
  summary: ProjectSummary | null;
  git: GitInfo | null;
  /** The folder is missing, so nothing could be read. */
  unavailable: boolean;
  /** The read failed for another reason. */
  failed: boolean;
}

export const NOTHING: ProjectDetails = { summary: null, git: null, unavailable: false, failed: false };

async function read(project: Project): Promise<ProjectDetails> {
  if (!project.available) return { ...NOTHING, unavailable: true };
  try {
    const summary = await projectInfo.summary(project.id);
    // A folder that is not a repository, or a machine without git, has none.
    const git = await projectInfo.git(project.id).catch(() => null);
    return { summary, git, unavailable: false, failed: false };
  } catch (error) {
    const unavailable = error instanceof IpcCallError && error.code === "unavailable";
    return { ...NOTHING, unavailable, failed: !unavailable };
  }
}

/**
 * Details by project id, for every project passed in. Read again when the list
 * changes (a new folder, after "Choose folder again") and when the window
 * regains focus, so the panels follow the disk.
 */
export function useProjectDetails(projects: Project[]): Map<string, ProjectDetails> {
  const [details, setDetails] = useState<Map<string, ProjectDetails>>(new Map());
  /** Bumped on window focus, to read everything once more. */
  const [nonce, setNonce] = useState(0);

  useEffect(() => {
    const onFocus = () => setNonce((current) => current + 1);
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, []);

  useEffect(() => {
    let live = true;
    void Promise.all(projects.map(read)).then((results) => {
      if (!live) return;
      const next = new Map<string, ProjectDetails>();
      projects.forEach((project, index) => next.set(project.id, results[index] ?? NOTHING));
      setDetails(next);
    });
    return () => {
      live = false;
    };
  }, [projects, nonce]);

  return details;
}
