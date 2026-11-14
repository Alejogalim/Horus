import { lazy, Suspense, useState } from "react";
import { Icon } from "../../components/Icon";
import type { CollectionEntry, CollectionField, Page } from "../../lib/ipc";
import { Confirm } from "./Confirm";
import { FieldInput } from "./Fields";

const PageEditor = lazy(() =>
  import("../life/PageEditor").then((module) => ({ default: module.PageEditor })),
);

interface Props {
  page: Page;
  entry: CollectionEntry;
  fields: CollectionField[];
  linkChoices: CollectionEntry[];
  pageCount: number;
  onBack: () => void;
  onRename: (pageId: string, title: string) => void;
  onSaveValue: (entryId: string, fieldId: string, value: unknown) => void;
  onDelete: (entryId: string) => void;
  onOpenEntry: (entryId: string) => void;
  onReport: (message: string) => void;
}

/**
 * One entry: its fields above its text, then the ordinary page editor, so the
 * entry is a page in every sense. The "linked from" panel is the reverse side
 * of every relation that points here.
 */
export function EntryPane({
  page,
  entry,
  fields,
  linkChoices,
  pageCount,
  onBack,
  onRename,
  onSaveValue,
  onDelete,
  onOpenEntry,
  onReport,
}: Props) {
  const [confirmDelete, setConfirmDelete] = useState(false);
  return (
    <div className="entry-pane">
      <div className="entry-bar">
        <button className="btn btn-quiet" onClick={onBack}>
          <Icon name="back" />
          All entries
        </button>
        <button
          className="btn btn-quiet btn-danger"
          onClick={() => setConfirmDelete(true)}
        >
          <Icon name="trash" />
          Delete entry
        </button>
      </div>

      {fields.length > 0 && (
        <section className="entry-fields" aria-label="Fields">
          <h2 className="entry-fields-title">Fields</h2>
          <dl className="entry-field-grid">
            {fields.map((field) => (
              <div key={field.id} className="entry-field">
                <dt>{field.name}</dt>
                <dd>
                  <FieldInput
                    field={field}
                    value={entry.values[field.id]}
                    linkChoices={linkChoices}
                    onChange={(value) => onSaveValue(entry.id, field.id, value)}
                  />
                </dd>
              </div>
            ))}
          </dl>
        </section>
      )}

      {entry.linkedFrom.length > 0 && (
        <section className="entry-relations" aria-label="Linked from">
          <h2 className="entry-fields-title">Linked from</h2>
          <ul className="entry-relations-list">
            {entry.linkedFrom.map((relation) => (
              <li key={`${relation.entryId}:${relation.fieldId}`}>
                <button className="page-link" onClick={() => onOpenEntry(relation.entryId)}>
                  {relation.title || "Untitled"}
                </button>
                <span className="entry-relation-field">{relation.fieldName}</span>
                <button
                  className="row-btn"
                  title="Remove this link"
                  onClick={() => onSaveValue(relation.entryId, relation.fieldId, null)}
                >
                  <Icon name="close" />
                  <span className="sr-only">Remove the link from {relation.title || "that entry"}</span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}

      {confirmDelete && (
        <Confirm
          title="Delete this entry?"
          text={`“${entry.title || "Untitled"}” and its text go to the trash for 30 days.`}
          confirmLabel="Delete entry"
          onConfirm={() => {
            setConfirmDelete(false);
            onDelete(entry.id);
          }}
          onCancel={() => setConfirmDelete(false)}
        />
      )}

      <Suspense
        fallback={
          <div className="skeleton" role="status" aria-label="Opening page">
            <span />
            <span />
            <span />
          </div>
        }
      >
        <PageEditor
          key={page.id}
          page={page}
          onRename={onRename}
          onReport={onReport}
          pageCount={pageCount}
        />
      </Suspense>
    </div>
  );
}
