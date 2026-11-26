/**
 * The document preview: PDF through pdf.js, DOCX/ODT as sanitised HTML,
 * spreadsheets as a read-only table, images inline, and a clear message for the
 * kinds Horus cannot show. Every byte comes from a Rust command; nothing is
 * fetched from the network.
 */
import type { PDFDocumentLoadingTask } from "pdfjs-dist";
import { useEffect, useRef, useState } from "react";

import { base64ToBytes } from "../../lib/base64";
import {
  IpcCallError,
  ipc,
  type DocumentItem,
  type DocumentTablePreview,
} from "../../lib/ipc";

// pdf.js is loaded only when a PDF is opened, and its worker is a file
// bundled with the app, allowed by `script-src 'self'`. Nothing is fetched
// from a network and the CSP is unchanged.

/** A long PDF is rendered up to this many pages; the rest wait in the file. */
const MAX_PDF_PAGES = 40;
const PDF_SCALE = 1.5;

function messageOf(error: unknown, fallback: string): string {
  return error instanceof IpcCallError ? error.message : fallback;
}

export function DocumentPreview({
  document,
  onReport,
}: {
  document: DocumentItem;
  onReport: (message: string) => void;
}) {
  switch (document.preview) {
    case "pdf":
      return <PdfPreview documentId={document.id} onReport={onReport} />;
    case "html":
      return <HtmlPreview documentId={document.id} onReport={onReport} />;
    case "table":
      return <TablePreview documentId={document.id} onReport={onReport} />;
    case "image":
      return <ImagePreview documentId={document.id} onReport={onReport} />;
    case "markdown":
      return (
        <div className="doc-preview-empty">
          <p className="panel-text">
            This Markdown file is editable right here — press &quot;Edit in Horus&quot; above.
          </p>
        </div>
      );
    default:
      return (
        <div className="doc-preview-empty">
          <p className="panel-text">
            Horus can&apos;t show this kind of file. It is stored encrypted and exported byte for byte;
            open it in your editor to read it.
          </p>
        </div>
      );
  }
}

function PdfPreview({ documentId, onReport }: { documentId: string; onReport: (message: string) => void }) {
  const host = useRef<HTMLDivElement>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    let loading: PDFDocumentLoadingTask | null = null;
    void (async () => {
      try {
        const preview = await ipc.documentPreviewBytes(documentId);
        const data = base64ToBytes(preview.data);
        const [pdfjs, worker] = await Promise.all([
          import("pdfjs-dist"),
          import("pdfjs-dist/build/pdf.worker.min.mjs?url"),
        ]);
        pdfjs.GlobalWorkerOptions.workerSrc = worker.default;
        loading = pdfjs.getDocument({
          data,
          disableAutoFetch: true,
          disableStream: true,
        });
        const pdf = await loading.promise;
        if (cancelled || !host.current) return;
        host.current.replaceChildren();
        const pages = Math.min(pdf.numPages, MAX_PDF_PAGES);
        for (let number = 1; number <= pages; number += 1) {
          if (cancelled) return;
          const page = await pdf.getPage(number);
          const viewport = page.getViewport({ scale: PDF_SCALE });
          const canvas = document.createElement("canvas");
          canvas.className = "doc-pdf-page";
          canvas.width = Math.floor(viewport.width);
          canvas.height = Math.floor(viewport.height);
          canvas.setAttribute("aria-label", `Page ${number}`);
          const context = canvas.getContext("2d");
          if (!context) throw new Error("no canvas");
          await page.render({ canvas, canvasContext: context, viewport }).promise;
          if (cancelled) return;
          host.current.append(canvas);
        }
        if (pdf.numPages > pages) {
          const note = document.createElement("p");
          note.className = "doc-preview-note";
          note.textContent = `Showing the first ${pages} of ${pdf.numPages} pages.`;
          host.current.append(note);
        }
      } catch (caught) {
        if (cancelled) return;
        setError(messageOf(caught, "This PDF couldn't be shown. Open it in your editor."));
      } finally {
        if (!cancelled) setLoading(false);
      }
    })();
    return () => {
      cancelled = true;
      void loading?.destroy();
    };
  }, [documentId, onReport]);

  if (error) return <p className="doc-preview-error">{error}</p>;
  return (
    <div className="doc-pdf" ref={host} role="document" aria-busy={loading}>
      {loading && <p className="doc-preview-note">Reading the PDF…</p>}
    </div>
  );
}

function HtmlPreview({ documentId, onReport }: { documentId: string; onReport: (message: string) => void }) {
  const [html, setHtml] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    ipc.documentPreviewHtml(documentId).then(
      (value) => {
        if (!cancelled) setHtml(value);
      },
      (caught: unknown) => {
        if (cancelled) return;
        const message = messageOf(caught, "This document couldn't be shown.");
        setError(message);
        onReport(message);
      },
    );
    return () => {
      cancelled = true;
    };
  }, [documentId, onReport]);

  if (error) return <p className="doc-preview-error">{error}</p>;
  if (html === null) return <p className="doc-preview-note">Reading the document…</p>;
  if (!html) return <p className="doc-preview-note">This document has no readable words.</p>;
  return (
    <div
      className="doc-html"
      role="document"
      // Rust builds this from the file and passes it through the sanitizer:
      // no scripts, no event handlers, no remote images, no links.
      dangerouslySetInnerHTML={{ __html: html }}
    />
  );
}

function TablePreview({ documentId, onReport }: { documentId: string; onReport: (message: string) => void }) {
  const [preview, setPreview] = useState<DocumentTablePreview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [sheet, setSheet] = useState(0);

  useEffect(() => {
    let cancelled = false;
    ipc.documentPreviewTable(documentId).then(
      (value) => {
        if (!cancelled) setPreview(value);
      },
      (caught: unknown) => {
        if (cancelled) return;
        const message = messageOf(caught, "This spreadsheet couldn't be shown.");
        setError(message);
        onReport(message);
      },
    );
    return () => {
      cancelled = true;
    };
  }, [documentId, onReport]);

  if (error) return <p className="doc-preview-error">{error}</p>;
  if (!preview) return <p className="doc-preview-note">Reading the spreadsheet…</p>;
  if (preview.sheets.length === 0)
    return <p className="doc-preview-note">{preview.note ?? "This spreadsheet has no readablesheets."}</p>;
  const active = preview.sheets[Math.min(sheet, preview.sheets.length - 1)];
  if (!active) return null;
  return (
    <div className="doc-table">
      {preview.sheets.length > 1 && (
        <div className="doc-sheet-tabs" role="tablist" aria-label="Sheets">
          {preview.sheets.map((candidate, index) => (
            <button
              key={candidate.name}
              role="tab"
              aria-selected={index === Math.min(sheet, preview.sheets.length - 1)}
              className="doc-sheet-tab"
              onClick={() => setSheet(index)}
            >
              {candidate.name}
            </button>
          ))}
        </div>
      )}
      <div className="doc-table-scroll">
        <table className="doc-table-grid">
          <tbody>
            {active.rows.map((row, rowIndex) => (
              <tr key={rowIndex}>
                {row.map((cell, cellIndex) => (
                  <td key={cellIndex}>{cell}</td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {preview.note && <p className="doc-preview-note">{preview.note}</p>}
    </div>
  );
}

function ImagePreview({ documentId, onReport }: { documentId: string; onReport: (message: string) => void }) {
  const [source, setSource] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    ipc.documentPreviewBytes(documentId).then(
      (preview) => {
        if (!cancelled) setSource(`data:${preview.mime};base64,${preview.data}`);
      },
      (caught: unknown) => {
        if (cancelled) return;
        const message = messageOf(caught, "This picture couldn't be shown.");
        setError(message);
        onReport(message);
      },
    );
    return () => {
      cancelled = true;
    };
  }, [documentId, onReport]);

  if (error) return <p className="doc-preview-error">{error}</p>;
  if (!source) return <p className="doc-preview-note">Opening the picture…</p>;
  return (
    <div className="doc-image">
      {/* A data URL, not a path and not a remote address. */}
      <img src={source} alt="" />
    </div>
  );
}
