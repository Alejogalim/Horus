/** A small confirmation sheet, in the same shape the rest of Horus uses. */
export function Confirm({
  title,
  text,
  confirmLabel,
  onConfirm,
  onCancel,
}: {
  title: string;
  text: string;
  confirmLabel: string;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  return (
    <div className="overlay" onMouseDown={onCancel}>
      <div
        className="sheet confirm"
        role="alertdialog"
        aria-label={title}
        onMouseDown={(event) => event.stopPropagation()}
      >
        <h2 className="confirm-title">{title}</h2>
        <p className="panel-text">{text}</p>
        <div className="confirm-actions">
          <button className="btn btn-primary" autoFocus onClick={onConfirm}>
            {confirmLabel}
          </button>
          <button className="btn btn-quiet" onClick={onCancel}>
            Keep it
          </button>
        </div>
      </div>
    </div>
  );
}
