import { useEffect, useState } from "react";
import { Icon } from "../../components/Icon";
import { ipc, type Page, type TemplateSummary } from "../../lib/ipc";

interface Props {
  /** The page a new copy goes inside, or null for the top level. */
  parentId: string | null;
  /** The open page, which can be saved as a template. */
  selected: Page | null;
  onClose: () => void;
  onReport: (message: string) => void;
  /** Called with a page made from a template, so the shell can open it. */
  onCreated: (page: Page) => void;
}

/**
 * Built-in and saved templates. "New page from template" copies the body and
 * children; saving the open page snapshots it into the vault.
 */
export function TemplatesPanel({ parentId, selected, onClose, onReport, onCreated }: Props) {
  const [templates, setTemplates] = useState<TemplateSummary[] | null>(null);
  const [name, setName] = useState(selected ? `${selected.title || "Untitled"} template` : "");
  const [busy, setBusy] = useState(false);

  const reload = () => {
    ipc.templateList().then(setTemplates, () => onReport("The templates couldn't be read."));
  };
  useEffect(() => {
    ipc.templateList().then(setTemplates, () => onReport("The templates couldn't be read."));
  }, [onReport]);

  const create = async (template: TemplateSummary) => {
    setBusy(true);
    try {
      const page = await ipc.templateCreate(template.id, parentId);
      onCreated(page);
      onClose();
    } catch {
      onReport("That template couldn't be used.");
    } finally {
      setBusy(false);
    }
  };

  const save = async () => {
    if (!selected || !name.trim()) return;
    setBusy(true);
    try {
      await ipc.templateSave(selected.id, name.trim());
      setName("");
      reload();
      onReport("Saved as a template. It stays in this vault.");
    } catch {
      onReport("The page couldn't be saved as a template.");
    } finally {
      setBusy(false);
    }
  };

  const remove = async (template: TemplateSummary) => {
    try {
      await ipc.templateDelete(template.id);
      reload();
    } catch {
      onReport("The template couldn't be removed.");
    }
  };

  return (
    <div className="overlay" onMouseDown={onClose}>
      <div
        className="sheet templates"
        role="dialog"
        aria-label="Templates"
        onMouseDown={(event) => event.stopPropagation()}
      >
        <header className="sheet-head">
          <h2>Templates</h2>
          <button className="icon-btn" onClick={onClose} title="Close">
            <Icon name="close" />
            <span className="sr-only">Close</span>
          </button>
        </header>
        <section>
          <h3 className="sheet-title">New page from a template</h3>
          {templates === null ? (
            <p className="panel-text">Reading templates…</p>
          ) : (
            <ul className="template-list">
              {templates.map((template) => (
                <li key={template.id} className="template-row">
                  <button className="template-use" disabled={busy} onClick={() => void create(template)}>
                    <Icon name="plus" />
                    <span className="template-name">{template.name}</span>
                    <span className="template-meta">
                      {template.builtin ? "built in" : `${template.pages} ${template.pages === 1 ? "page" : "pages"}`}
                    </span>
                  </button>
                  {!template.builtin && (
                    <button
                      className="row-btn row-btn-danger"
                      title="Remove this template"
                      onClick={() => void remove(template)}
                    >
                      <Icon name="trash" />
                      <span className="sr-only">Remove {template.name}</span>
                    </button>
                  )}
                </li>
              ))}
            </ul>
          )}
        </section>
        <section>
          <h3 className="sheet-title">Save this page as a template</h3>
          {selected ? (
            <form
              className="template-save"
              onSubmit={(event) => {
                event.preventDefault();
                void save();
              }}
            >
              <input
                className="field-input"
                value={name}
                aria-label="Template name"
                placeholder="Template name"
                maxLength={200}
                onChange={(event) => setName(event.target.value)}
              />
              <button className="btn btn-primary" type="submit" disabled={busy || !name.trim()}>
                Save template
              </button>
            </form>
          ) : (
            <p className="panel-text">Open a page first, then save it here.</p>
          )}
          <p className="panel-text">
            A template keeps the page's text, subpages and icons. Pages made from it are independent copies.
          </p>
        </section>
      </div>
    </div>
  );
}
