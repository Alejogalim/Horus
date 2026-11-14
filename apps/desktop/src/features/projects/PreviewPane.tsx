/**
 * The preview pane on the right of the project page: a text file with line
 * numbers and syntax colours, or a picture sized to fit. The webview never
 * sees a path outside the project: `readText` and `readImage` resolve it in
 * Rust and refuse anything that escapes the folder.
 */
import { useEffect, useMemo, useState } from "react";
import { Icon } from "../../components/Icon";
import { IpcCallError } from "../../lib/ipc";
import { projectInfo, type TextPreview } from "../../lib/projectInfo";
import { isImagePath, languageFor } from "./files";
import { highlight } from "./highlight";

/** A finished read, tagged with the file it came from. */
type Loaded = { request: string } & (
  | { kind: "text"; preview: TextPreview }
  | { kind: "image"; url: string }
  | { kind: "error"; message: string }
);

interface Props {
  projectId: string;
  /** Relative to the project root; null shows the empty state. */
  relPath: string | null;
  /** Opens the file with another program. */
  onOpen: (relPath: string) => void;
  /** Notices the file could not be read, so the screen can report it too. */
  onError?: (message: string) => void;
}

const describe = (error: unknown): string => {
  if (error instanceof IpcCallError) {
    if (error.code === "unavailable") return "This file can't be found right now.";
    if (error.code === "invalid_input") return "That file can't be shown.";
  }
  return "This file couldn't be read.";
};

/** Above this size the file is shown as plain text: colouring it costs a stall. */
const HIGHLIGHT_LIMIT = 100 * 1024;

/** Line numbers, sized to the same rows as the code, hidden from readers. */
function Gutter({ lines }: { lines: number }) {
  const numbers = useMemo(
    () => Array.from({ length: lines }, (_, index) => index + 1).join("\n"),
    [lines],
  );
  return (
    <pre className="preview-lines" aria-hidden="true">
      {numbers}
    </pre>
  );
}

export function PreviewPane({ projectId, relPath, onOpen, onError }: Props) {
  const [loaded, setLoaded] = useState<Loaded | null>(null);

  useEffect(() => {
    if (!relPath) return;
    let live = true;
    const request = relPath;
    const image = isImagePath(relPath);
    const read = image
      ? projectInfo.readImage(projectId, request).then<Loaded>((url) => ({ request, kind: "image", url }))
      : projectInfo.readText(projectId, request).then<Loaded>((preview) => ({ request, kind: "text", preview }));
    read.then(
      (next) => {
        if (live) setLoaded(next);
      },
      (error: unknown) => {
        if (!live) return;
        const message = describe(error);
        setLoaded({ request, kind: "error", message });
        onError?.(message);
      },
    );
    return () => {
      live = false;
    };
  }, [projectId, relPath, onError]);

  if (!relPath) {
    return (
      <div className="preview-empty">
        <Icon name="life" />
        <p className="project-none">Choose a file to read it here.</p>
      </div>
    );
  }

  const name = relPath.slice(relPath.lastIndexOf("/") + 1);
  // A read for an earlier file is stale: show the wait until the new one lands.
  const current = loaded !== null && loaded.request === relPath ? loaded : null;

  return (
    <div className="preview">
      <header className="preview-head">
        <span className="preview-name" title={relPath}>
          {name}
        </span>
        <button className="btn btn-quiet preview-open" onClick={() => onOpen(relPath)}>
          Open
        </button>
      </header>
      <p className="preview-path" title={relPath}>
        {relPath}
      </p>

      {current === null && <p className="project-none preview-note">Reading…</p>}
      {current?.kind === "error" && <p className="project-none preview-note">{current.message}</p>}

      {current?.kind === "image" && (
        <div className="preview-image">
          <img src={current.url} alt={name} />
        </div>
      )}

      {current?.kind === "text" && current.preview.binary && (
        <p className="project-none preview-note">Binary file, so there is nothing to show.</p>
      )}

      {current?.kind === "text" && !current.preview.binary && (
        <TextBody preview={current.preview} relPath={relPath} />
      )}
    </div>
  );
}

function TextBody({ preview, relPath }: { preview: TextPreview; relPath: string }) {
  const language = languageFor(relPath);
  const lines = useMemo(
    () => (preview.text === "" ? 0 : preview.text.split("\n").length - (preview.text.endsWith("\n") ? 1 : 0)),
    [preview.text],
  );
  // Colouring a big file stalls the UI thread, so it stays plain text; and the
  // result is kept per text and language, so a parent re-render costs nothing.
  const html = useMemo(() => {
    if (!language || preview.text.length > HIGHLIGHT_LIMIT) return null;
    return highlight(preview.text, language);
  }, [preview.text, language]);

  return (
    <>
      {preview.truncated && <p className="project-foot preview-note">Showing the first 256 KB.</p>}
      {preview.size === 0 ? (
        <p className="project-none preview-note">This file is empty.</p>
      ) : (
        <div className="preview-body">
          <Gutter lines={lines} />
          {html !== null ? (
            // The only HTML here is what highlight.js produced, and it escapes its input.
            <pre className="preview-code hljs">
              <code dangerouslySetInnerHTML={{ __html: html }} />
            </pre>
          ) : (
            <pre className="preview-code">
              <code>{preview.text}</code>
            </pre>
          )}
        </div>
      )}
    </>
  );
}
