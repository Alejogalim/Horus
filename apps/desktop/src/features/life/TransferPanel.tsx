/**
 * Moving pages between Horus and plain Markdown files.
 *
 * Export writes a readable, unencrypted copy of one page tree or of every
 * page, as a folder of `.md` files with their pictures. Import turns a folder
 * of Markdown into pages under one new "Imported" page. Both choose the
 * folder in Rust (the webview never sends a path) and do the work off the UI
 * thread, so a large vault or folder does not freeze the window.
 */
import { useState } from "react";
import { Icon } from "../../components/Icon";
import { ipc, type ExportSummary, type ImportSummary, type Page } from "../../lib/ipc";

interface Props {
  /** The page the menu was opened from, if any: its tree is offered first. */
  page: Page | null;
  onClose: () => void;
  /** Shows a short message, and re-reads the page list after an import. */
  onReport: (message: string) => void;
  onImported: (pageId: string) => void;
}

type Step =
  | { kind: "idle" }
  | { kind: "busy"; what: string }
  | { kind: "exported"; summary: ExportSummary }
  | { kind: "imported"; summary: ImportSummary }
  | { kind: "error"; message: string };

/** `3 pages, 2 pictures` — the numbers of a finished transfer, in words. */
function count(value: number, one: string, many: string): string {
  return `${value} ${value === 1 ? one : many}`;
}

function ExportResult({ summary }: { summary: ExportSummary }) {
  return (
    <div className="panel-section" role="status">
      <p className="panel-ok">
        <Icon name="check" />
        Exported {count(summary.pages, "page", "pages")}
        {summary.pictures > 0 ? ` and ${count(summary.pictures, "picture", "pictures")}` : ""}
        {summary.collections > 0 ? `, with ${count(summary.collections, "collection", "collections")} as CSV` : ""}.
      </p>
      {summary.skipped > 0 && (
        <p className="notice">
          <Icon name="alert" />
          {count(summary.skipped, "file", "files")} could not be written.
        </p>
      )}
      <p className="panel-text">
        The folder holds plain, unencrypted Markdown. Anyone who can read it can read these pages.
      </p>
    </div>
  );
}

function ImportResult({ summary }: { summary: ImportSummary }) {
  return (
    <div className="panel-section" role="status">
      <p className="panel-ok">
        <Icon name="check" />
        Imported {count(summary.pages, "page", "pages")}
        {summary.pictures > 0 ? ` and ${count(summary.pictures, "picture", "pictures")}` : ""}.
      </p>
      <dl className="sheet-grid">
        <div className="sheet-row">
          <dt>Links found</dt>
          <dd>
            {summary.linksResolved + summary.linksUnresolved}
            {summary.linksResolved > 0 && ` · ${summary.linksResolved} linked to a page`}
          </dd>
        </div>
        {summary.linksUnresolved > 0 && (
          <div className="sheet-row">
            <dt>Unresolved</dt>
            <dd>{count(summary.linksUnresolved, "link", "links")} with no page to point at</dd>
          </div>
        )}
        {summary.skipped > 0 && (
          <div className="sheet-row">
            <dt>Skipped</dt>
            <dd>{count(summary.skipped, "file", "files")} that could not be read</dd>
          </div>
        )}
      </dl>
    </div>
  );
}

export function TransferPanel({ page, onClose, onReport, onImported }: Props) {
  const [step, setStep] = useState<Step>({ kind: "idle" });

  const busy = step.kind === "busy";

  const exportFrom = async (pageId: string | null) => {
    const name = pageId && page ? page.title || "Untitled" : "Horus";
    setStep({ kind: "busy", what: "export" });
    try {
      const summary = await ipc.exportPagesMarkdown(pageId, name);
      if (summary) setStep({ kind: "exported", summary });
      else setStep({ kind: "idle" });
    } catch {
      setStep({ kind: "error", message: "The pages couldn't be exported. Try another folder." });
    }
  };

  const importFolder = async () => {
    setStep({ kind: "busy", what: "import" });
    try {
      const summary = await ipc.importMarkdownFolder();
      if (summary) {
        setStep({ kind: "imported", summary });
        onImported(summary.rootPageId);
        onReport(`Imported ${count(summary.pages, "page", "pages")}.`);
      } else {
        setStep({ kind: "idle" });
      }
    } catch {
      setStep({ kind: "error", message: "That folder couldn't be imported. Check it opens as files." });
    }
  };

  return (
    <div className="overlay" onMouseDown={onClose}>
      <div className="sheet panel" role="dialog" aria-label="Markdown" onMouseDown={(event) => event.stopPropagation()}>
        <header className="sheet-head">
          <h2>Markdown</h2>
          <button className="icon-btn" onClick={onClose} title="Close (Esc)">
            <Icon name="close" />
            <span className="sr-only">Close</span>
          </button>
        </header>

        <div className="panel-body">
          <section className="panel-section">
            <h3 className="sheet-title">Export</h3>
            <p className="panel-text">
              A folder of Markdown files and their pictures, laid out like your pages. Plain and unencrypted, so any
              editor can open it.
            </p>
            <div className="confirm-actions">
              <button
                className="btn btn-primary"
                disabled={busy || !page}
                onClick={() => void exportFrom(page ? page.id : null)}
              >
                <Icon name="folder" />
                This page and its subpages
              </button>
              <button className="btn btn-quiet" disabled={busy} onClick={() => void exportFrom(null)}>
                Everything
              </button>
            </div>
          </section>

          <section className="panel-section">
            <h3 className="sheet-title">Import</h3>
            <p className="panel-text">
              A folder of Markdown becomes pages under one new “Imported” page. Folders become parent pages, and
              <code> [[links]] </code> become page links. Front matter is dropped.
            </p>
            <button className="btn btn-primary" disabled={busy} onClick={() => void importFolder()}>
              <Icon name="folder" />
              Choose a folder
            </button>
          </section>

          {step.kind === "busy" && (
            <p className="panel-ok" role="status">
              <Icon name="restore" />
              {step.what === "export" ? "Writing the files…" : "Reading the folder…"}
            </p>
          )}
          {step.kind === "exported" && <ExportResult summary={step.summary} />}
          {step.kind === "imported" && <ImportResult summary={step.summary} />}
          {step.kind === "error" && (
            <p className="notice" role="alert">
              <Icon name="alert" />
              {step.message}
            </p>
          )}
        </div>
      </div>
    </div>
  );
}
