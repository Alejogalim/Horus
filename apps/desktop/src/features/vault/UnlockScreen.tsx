import { useEffect, useState, type SubmitEventHandler } from "react";
import { ParticleField } from "../../components/ParticleField";
import { HorusMark } from "../../components/HorusMark";
import { Icon } from "../../components/Icon";
import { IpcCallError, ipc, type Backup, type PassphraseStrength } from "../../lib/ipc";
import { prefersReducedMotion } from "../../lib/transition";
import { PassphraseMeter } from "./PassphraseMeter";
import { RecoveryKeyCard } from "./RecoveryKeyCard";

const MIN_LENGTH = 8;
/** Length of the gate's leaving animation in index.css. */
const LEAVE_MS = 420;

const BACKUP_DATE = new Intl.DateTimeFormat("en-GB", {
  day: "numeric",
  month: "long",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
});

interface Props {
  mode: "create" | "unlock";
  onUnlocked: () => void;
}

/** What the panel under the emblem is showing. */
type View =
  | { name: "main" }
  | { name: "recover" }
  | { name: "restore"; chosen: Backup | null }
  | { name: "key"; recoveryKey: string };

function messageFor(error: unknown): string {
  if (error instanceof IpcCallError) {
    switch (error.code) {
      case "wrong_passphrase":
        return "That passphrase doesn't open this vault. Check it and try again.";
      case "passphrase_too_short":
        return `Use at least ${MIN_LENGTH} characters.`;
      case "recovery_key_invalid":
        return "That isn't a valid recovery key. Check it for typos: it has 14 groups of 4 characters.";
      case "no_recovery_key":
        return "This vault was created without a recovery key, so it can only be opened with its passphrase.";
      case "corrupt":
        return "The vault files are damaged or come from a newer version of Horus.";
      default:
        return "Horus couldn't open the vault. Try again.";
    }
  }
  return "Horus couldn't open the vault. Try again.";
}

export function UnlockScreen({ mode, onUnlocked }: Props) {
  // `attempt` re-keys the error so its shake replays on every failure.
  const [failure, setFailure] = useState<{ message: string; attempt: number } | null>(null);
  const [busy, setBusy] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const [view, setView] = useState<View>({ name: "main" });
  const [location, setLocation] = useState<string | null>(null);
  const [backups, setBackups] = useState<Backup[]>([]);
  const [passphraseValue, setPassphraseValue] = useState("");
  const [strength, setStrength] = useState<PassphraseStrength | null>(null);
  const [allowWeak, setAllowWeak] = useState(false);
  const creating = mode === "create";
  const newPassphrase = creating || view.name === "recover";
  const weak = newPassphrase && passphraseValue.length >= MIN_LENGTH && strength !== null && strength.level < 2;

  useEffect(() => {
    ipc.vaultLocation().then(setLocation, () => undefined);
    ipc.backupList().then(setBackups, () => undefined);
  }, []);

  const fail = (message: string) =>
    setFailure((previous) => ({ message, attempt: (previous?.attempt ?? 0) + 1 }));

  const show = (next: View) => {
    setFailure(null);
    // A new form starts with an empty field, whatever was typed before.
    setPassphraseValue("");
    setStrength(null);
    setAllowWeak(false);
    setView(next);
  };

  // Let the gate dissolve before the workspace replaces it.
  const enter = () => {
    setLeaving(true);
    window.setTimeout(onUnlocked, prefersReducedMotion() ? 0 : LEAVE_MS);
  };

  // Secrets are read straight from the form, sent once, and the inputs are
  // cleared; they are never kept in component state.
  const submit: SubmitEventHandler<HTMLFormElement> = async (event) => {
    event.preventDefault();
    const form = event.currentTarget;
    const data = new FormData(form);
    const passphrase = passphraseValue;
    const confirm = String(data.get("confirm") ?? "");
    const recoveryKey = String(data.get("recovery") ?? "");
    const recovering = view.name === "recover";
    form.reset();
    setPassphraseValue("");
    setStrength(null);
    setAllowWeak(false);

    if ((creating || recovering) && passphrase !== confirm) {
      fail("The two passphrases don't match. Type them again.");
      return;
    }
    setBusy(true);
    setFailure(null);
    try {
      if (recovering) {
        await ipc.vaultRecover(recoveryKey, passphrase);
        enter();
      } else if (creating) {
        // The vault is open now; show its recovery key before going in.
        setView({ name: "key", recoveryKey: await ipc.vaultCreate(passphrase) });
        setBusy(false);
      } else {
        await ipc.vaultUnlock(passphrase);
        enter();
      }
    } catch (e) {
      fail(
        recovering && e instanceof IpcCallError && e.code === "wrong_passphrase"
          ? "That recovery key doesn't belong to this vault."
          : messageFor(e),
      );
      setBusy(false);
    }
  };

  const restore = async (backup: Backup) => {
    setBusy(true);
    setFailure(null);
    try {
      await ipc.backupRestore(backup.name, backup.source);
      // Start over: the vault on disk is a different one now.
      window.location.reload();
    } catch {
      fail("The backup couldn't be restored. Your current vault was not changed.");
      setBusy(false);
    }
  };

  const title =
    view.name === "key"
      ? "Save your recovery key"
      : view.name === "recover"
        ? "Recover your vault"
        : view.name === "restore"
          ? "Restore a backup"
          : creating
            ? "Create your vault"
            : "Unlock your vault";

  const lede =
    view.name === "recover"
      ? "Enter the recovery key you wrote down, then choose a new passphrase."
      : view.name === "restore"
        ? "A backup opens with the passphrase the vault had when the backup was made."
        : view.name === "main"
          ? creating
            ? "Everything you write in Horus is encrypted with this passphrase. You'll get a recovery key to write down in case you forget it."
            : "Your notes stay encrypted on this device until you enter the passphrase."
          : null;

  return (
    <main className="gate" data-leaving={leaving || undefined}>
      <div className="gate-sun" />
      <ParticleField />
      <div className="gate-panel" data-wide={view.name === "key" || undefined}>
        <HorusMark state={busy ? "busy" : "idle"} />
        <h1 className="gate-title">{title}</h1>
        {lede && <p className="gate-lede">{lede}</p>}

        {view.name === "key" && (
          <RecoveryKeyCard recoveryKey={view.recoveryKey} doneLabel="Open my vault" onDone={enter} />
        )}

        {(view.name === "main" || view.name === "recover") && (
          <form onSubmit={submit} className="gate-form" key={view.name}>
            {view.name === "recover" && (
              <label className="field">
                <span className="field-label">Recovery key</span>
                <textarea
                  name="recovery"
                  required
                  rows={3}
                  autoFocus
                  disabled={busy}
                  spellCheck={false}
                  autoComplete="off"
                  autoCapitalize="characters"
                  placeholder="XXXX-XXXX-XXXX-…"
                  className="field-input field-key"
                />
              </label>
            )}
            <label className="field">
              <span className="field-label">{view.name === "recover" ? "New passphrase" : "Passphrase"}</span>
              <input
                name="passphrase"
                type="password"
                required
                minLength={newPassphrase ? MIN_LENGTH : undefined}
                autoFocus={view.name === "main"}
                disabled={busy}
                autoComplete={newPassphrase ? "new-password" : "current-password"}
                aria-invalid={failure ? true : undefined}
                className="field-input"
                value={passphraseValue}
                onChange={(event) => {
                  setPassphraseValue(event.target.value);
                  setAllowWeak(false);
                }}
              />
              {newPassphrase && <span className="field-hint">At least {MIN_LENGTH} characters.</span>}
            </label>
            {newPassphrase && <PassphraseMeter value={passphraseValue} onStrength={setStrength} />}
            {weak && !allowWeak && (
              <p className="strength-weak" role="status">
                <Icon name="alert" />
                This passphrase would be easy to guess.
                <button type="button" className="link" onClick={() => setAllowWeak(true)}>
                  Use it anyway
                </button>
              </p>
            )}
            {newPassphrase && (
              <label className="field">
                <span className="field-label">Repeat passphrase</span>
                <input
                  name="confirm"
                  type="password"
                  required
                  disabled={busy}
                  autoComplete="new-password"
                  className="field-input"
                />
              </label>
            )}
            {failure && (
              <p key={failure.attempt} role="alert" className="notice notice-shake">
                <Icon name="alert" />
                {failure.message}
              </p>
            )}
            <button
              type="submit"
              disabled={busy || (weak && !allowWeak)}
              className="btn btn-primary btn-wide"
            >
              {view.name === "recover"
                ? busy
                  ? "Recovering…"
                  : "Recover and unlock"
                : busy
                  ? creating
                    ? "Creating vault…"
                    : "Unlocking…"
                  : creating
                    ? "Create vault"
                    : "Unlock vault"}
            </button>
          </form>
        )}

        {view.name === "restore" && (
          <div className="gate-form">
            {view.chosen ? (
              <>
                <p className="gate-confirm">
                  Replace the vault on this device with the backup from{" "}
                  <strong>{BACKUP_DATE.format(new Date(view.chosen.createdAt))}</strong>? Anything written after
                  that will no longer be in the vault. The current files are kept in the backups folder, not
                  deleted.
                </p>
                {failure && (
                  <p key={failure.attempt} role="alert" className="notice notice-shake">
                    <Icon name="alert" />
                    {failure.message}
                  </p>
                )}
                <button
                  className="btn btn-primary btn-wide"
                  disabled={busy}
                  onClick={() => view.chosen && void restore(view.chosen)}
                >
                  {busy ? "Restoring…" : "Restore this backup"}
                </button>
                <button
                  className="btn btn-quiet btn-wide"
                  disabled={busy}
                  onClick={() => show({ name: "restore", chosen: null })}
                >
                  Choose another
                </button>
              </>
            ) : (
              <ul className="backup-list">
                {backups.map((backup) => (
                  <li key={backup.name}>
                    <button className="backup-row" onClick={() => show({ name: "restore", chosen: backup })}>
                      {BACKUP_DATE.format(new Date(backup.createdAt))}
                      {backup.source === "second" && <span className="backup-where"> · second folder</span>}
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}

        {view.name !== "key" && (
          <p className="gate-links">
            {view.name !== "main" && (
              <button className="link" disabled={busy} onClick={() => show({ name: "main" })}>
                Back
              </button>
            )}
            {view.name === "main" && !creating && (
              <button className="link" disabled={busy} onClick={() => show({ name: "recover" })}>
                Forgot your passphrase?
              </button>
            )}
            {view.name === "main" && backups.length > 0 && (
              <button className="link" disabled={busy} onClick={() => show({ name: "restore", chosen: null })}>
                Restore a backup
              </button>
            )}
          </p>
        )}

        {location && view.name === "main" && (
          <p className="gate-where">
            {creating ? "Will be stored on this device in" : "Stored on this device in"} <span>{location}</span>
          </p>
        )}
      </div>
    </main>
  );
}
