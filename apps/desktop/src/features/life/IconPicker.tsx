import { Icon } from "../../components/Icon";
import { EMOJI_CHOICES } from "./PageIcon";
import { ICON_NAMES } from "../../components/Icon";

interface Props {
  /** The page's current icon, so the picker can show it as chosen. */
  value: string | null;
  onPick: (icon: string | null) => void;
  onClose: () => void;
}

const APP_ICONS = ICON_NAMES.filter((name) =>
  ["life", "projects", "organizer", "folder", "map", "pin", "shield", "apps", "search", "keyboard", "lock", "check", "alert"].includes(
    name,
  ),
);

/** Choose an emoji or one of the app's own icons for a page. */
export function IconPicker({ value, onPick, onClose }: Props) {
  return (
    <div className="overlay" onMouseDown={onClose}>
      <div
        className="sheet icon-picker"
        role="dialog"
        aria-label="Page icon"
        onMouseDown={(event) => event.stopPropagation()}
      >
        <header className="sheet-head">
          <h2>Page icon</h2>
          <button className="icon-btn" onClick={onClose} title="Close">
            <Icon name="close" />
            <span className="sr-only">Close</span>
          </button>
        </header>
        <p className="panel-text">An emoji, or one of the app's icons.</p>
        <div className="icon-grid" role="listbox" aria-label="Emoji">
          {EMOJI_CHOICES.map((emoji) => (
            <button
              key={emoji}
              role="option"
              aria-selected={value === emoji}
              className="icon-choice"
              onClick={() => onPick(emoji)}
            >
              <span className="page-icon-emoji">{emoji}</span>
            </button>
          ))}
        </div>
        <div className="icon-grid" role="listbox" aria-label="App icons">
          {APP_ICONS.map((name) => (
            <button
              key={name}
              role="option"
              aria-selected={value === `icon:${name}`}
              className="icon-choice"
              title={name}
              onClick={() => onPick(`icon:${name}`)}
            >
              <Icon name={name} />
            </button>
          ))}
        </div>
        <div className="confirm-actions">
          <button className="btn btn-quiet" onClick={() => onPick(null)} disabled={!value}>
            Remove icon
          </button>
          <button className="btn btn-primary" onClick={onClose}>
            Done
          </button>
        </div>
      </div>
    </div>
  );
}
