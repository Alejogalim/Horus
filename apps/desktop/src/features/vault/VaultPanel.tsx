import { useEffect, useState, type SubmitEventHandler } from "react";
import { Icon } from "../../components/Icon";
import {
  AUTO_LOCK_CHOICES,
  autoLockLabel,
  autoLockMinutes,
  setAutoLockMinutes,
} from "../../lib/autoLock";
import { IpcCallError, ipc, type Backup } from "../../lib/ipc";
import { RecoveryKeyCard } from "./RecoveryKeyCard";

const MIN_LENGTH = 8;

const BACKUP_DATE = new Intl.DateTimeFormat("en-GB", {
  day: "numeric",
  month: "short",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
});

function size(bytes: number): string {
  return bytes < 1024 * 1024 ? `${Math.max(1, Math.round(bytes / 1024))} KB` : `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

interface Note {
  text: string;
  bad: boolean;
}

function Status({ note }: { note: Note | null }) {
  if (!note) return null;
  return (
    <p className={note.bad ? "notice" : "panel-ok"} role={note.bad ? "alert" : "status"}>
      <Icon name={note.bad ? "alert" : "check"} />
      {note.text}
    </p>
  );
}

interface Props {
  onClose: () => void;
  /** Tells the shell the auto-lock choice changed. */
  onAutoLockChange: (minutes: number) => void;
}

/** Vault settings: passphrase, recovery key, auto-lock and backups. */
export function VaultPanel({ onClose, onAutoLockChange }: Props) {
  const [busy, setBusy] = useState<"passphrase" | "recovery" | "backup" | null>(null);
  const [passNote, setPassNote] = useState<Note | null>(null);
  const [keyNote, setKeyNote] = useState<Note | null>(null);
  const [backupNote, setBackupNote] = useState<Note | null>(null);
  const [hasKey, setHasKey] = useState<boolean | null>(null);
  const [newKey, setNewKey] = useState<string | null>(null);
  const [minutes, setMinutes] = useState(autoLockMinutes);
  const [backups, setBackups] = useState<Backup[] | null>(null);
  const [location, setLocation] = useState("");

  useEffect(() => {
    ipc.vaultHasRecoveryKey().then(setHasKey, () => undefined);
    ipc.backupList().then(setBackups, () => setBackups([]));
    ipc.vaultLocation().then(setLocation, () => undefined);
  }, []);

  // Passphrases are read from the form and sent once, never kept in state.
  const changePassphrase: SubmitEventHandler<HTMLFormElement> = async (event) => {
    event.preventDefault();
    const form = event.currentTarget;
    const data = new FormData(form);
    const current = String(data.get("current") ?? "");
    const next = String(data.get("next") ?? "");
    const repeat = String(data.get("repeat") ?? "");
    form.reset();
    if (next !== repeat) {
      setPassNote({ text: "The two new passphrases don't match.", bad: true });
      return;
    }
    setBusy("passphrase");
    setPassNote(null);
    try {
      await ipc.vaultChangePassphrase(current, next);
      setPassNote({ text: "Passphrase changed. Your recovery key still works.", bad: false });
    } catch (error) {
      const code = error instanceof IpcCallError ? error.code : "internal";
      setPassNote({
        text:
          code === "wrong_passphrase"
            ? "The current passphrase isn't right. Nothing was changed."
            : code === "passphrase_too_short"
              ? `Use at least ${MIN_LENGTH} characters.`
              : "The passphrase couldn't be changed. Nothing was changed.",
        bad: true,
      });
    } finally {
      setBusy(null);
    }
  };

  const createKey: SubmitEventHandler<HTMLFormElement> = async (event) => {
    event.preventDefault();
    const form = event.currentTarget;
    const passphrase = String(new FormData(form).get("passphrase") ?? "");
    form.reset();
    setBusy("recovery");
    setKeyNote(null);
    try {
      setNewKey(await ipc.vaultNewRecoveryKey(passphrase));
      setHasKey(true);
    } catch (error) {
      setKeyNote({
        text:
          error instanceof IpcCallError && error.code === "wrong_passphrase"
            ? "That passphrase isn't right. Your recovery key was not changed."
            : "A new recovery key couldn't be created.",
        bad: true,
      });
    } finally {
      setBusy(null);
    }
  };

  const backupNow = async () => {
    setBusy("backup");
    setBackupNote(null);
    try {
      await ipc.backupNow();
      setBackups(await ipc.backupList());
      setBackupNote({ text: "Backup made.", bad: false });
    } catch {
      setBackupNote({ text: "The backup couldn't be made.", bad: true });
    } finally {
      setBusy(null);
    }
  };

  const chooseMinutes = (value: number) => {
    setAutoLockMinutes(value);
    setMinutes(value);
    onAutoLockChange(value);
  };

  return (
    <div className="overlay" onMouseDown={onClose}>
      <div className="sheet panel" role="dialog" aria-label="Vault" onMouseDown={(event) => event.stopPropagation()}>
        <header className="sheet-head">
          <h2>Vault</h2>
          <button className="icon-btn" onClick={onClose} title="Close (Esc)">
            <Icon name="close" />
            <span className="sr-only">Close</span>
          </button>
        </header>

        <div className="panel-body">
          <section className="panel-section">
            <h3 className="sheet-title">Passphrase</h3>
            <form className="panel-form" onSubmit={changePassphrase}>
              <label className="field">
                <span className="field-label">Current passphrase</span>
                <input name="current" type="password" required autoComplete="current-password" className="field-input" />
              </label>
              <label className="field">
                <span className="field-label">New passphrase</span>
                <input
                  name="next"
                  type="password"
                  required
                  minLength={MIN_LENGTH}
                  autoComplete="new-password"
                  className="field-input"
                />
              </label>
              <label className="field">
                <span className="field-label">Repeat new passphrase</span>
                <input name="repeat" type="password" required autoComplete="new-password" className="field-input" />
              </label>
              <Status note={passNote} />
              <button type="submit" className="btn btn-quiet" disabled={busy !== null}>
                {busy === "passphrase" ? "Changing…" : "Change passphrase"}
              </button>
            </form>
          </section>

          <section className="panel-section">
            <h3 className="sheet-title">Recovery key</h3>
            {newKey ? (
              <RecoveryKeyCard recoveryKey={newKey} doneLabel="Done" onDone={() => setNewKey(null)} />
            ) : (
              <>
                <p className="panel-text">
                  {hasKey === false
                    ? "This vault has no recovery key yet. Without one, a forgotten passphrase means the vault can never be opened."
                    : "The key you wrote down when you created the vault opens it if you forget the passphrase. If you lost that paper, make a new key: the old one stops working."}
                </p>
                <form className="panel-form" onSubmit={createKey}>
                  <label className="field">
                    <span className="field-label">Passphrase</span>
                    <input
                      name="passphrase"
                      type="password"
                      required
                      autoComplete="current-password"
                      className="field-input"
                    />
                  </label>
                  <Status note={keyNote} />
                  <button type="submit" className="btn btn-quiet" disabled={busy !== null}>
                    {busy === "recovery" ? "Creating…" : hasKey === false ? "Create a recovery key" : "Create a new recovery key"}
                  </button>
                </form>
              </>
            )}
          </section>

          <section className="panel-section">
            <h3 className="sheet-title">Auto-lock</h3>
            <p className="panel-text">Lock the vault when the keyboard and pointer have been still for a while.</p>
            <div className="choices" role="radiogroup" aria-label="Lock after">
              {AUTO_LOCK_CHOICES.map((choice) => (
                <button
                  key={choice}
                  role="radio"
                  aria-checked={minutes === choice}
                  className="choice"
                  onClick={() => chooseMinutes(choice)}
                >
                  {autoLockLabel(choice)}
                </button>
              ))}
            </div>
          </section>

          <section className="panel-section">
            <h3 className="sheet-title">Backups</h3>
            <p className="panel-text">
              One is made each day you unlock the vault, and the newest 7 are kept. They are encrypted like the vault
              and live on this disk, so copy the folder elsewhere to be safe if the disk fails. To go back to one,
              lock the vault and choose “Restore a backup”.
            </p>
            {location && <p className="panel-path">{location}/backups</p>}
            <ul className="backup-list">
              {backups?.map((backup) => (
                <li key={backup.name} className="backup-row backup-row-static">
                  <span>{BACKUP_DATE.format(new Date(backup.createdAt))}</span>
                  <span className="backup-size">{size(backup.sizeBytes)}</span>
                </li>
              ))}
              {backups?.length === 0 && <li className="inspector-none">No backups yet</li>}
            </ul>
            <Status note={backupNote} />
            <button className="btn btn-quiet" disabled={busy !== null} onClick={() => void backupNow()}>
              {busy === "backup" ? "Backing up…" : "Back up now"}
            </button>
          </section>
        </div>
      </div>
    </div>
  );
}
