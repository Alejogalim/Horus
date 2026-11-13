import { useEffect, useState, type SubmitEventHandler } from "react";
import { ParticleField } from "../../components/ParticleField";
import { HorusMark } from "../../components/HorusMark";
import { Icon } from "../../components/Icon";
import { IpcCallError, ipc } from "../../lib/ipc";
import { prefersReducedMotion } from "../../lib/transition";

const MIN_LENGTH = 8;
/** Length of the gate's leaving animation in index.css. */
const LEAVE_MS = 420;

interface Props {
  mode: "create" | "unlock";
  onUnlocked: () => void;
}

function messageFor(error: unknown): string {
  if (error instanceof IpcCallError) {
    switch (error.code) {
      case "wrong_passphrase":
        return "That passphrase doesn't open this vault. Check it and try again.";
      case "passphrase_too_short":
        return `Use at least ${MIN_LENGTH} characters.`;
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
  const creating = mode === "create";
  const [location, setLocation] = useState<string | null>(null);

  useEffect(() => {
    ipc.vaultLocation().then(setLocation, () => undefined);
  }, []);

  const fail = (message: string) =>
    setFailure((previous) => ({ message, attempt: (previous?.attempt ?? 0) + 1 }));

  // The passphrase is read straight from the form, sent once, and the inputs
  // are cleared; it is never kept in component state.
  const submit: SubmitEventHandler<HTMLFormElement> = async (event) => {
    event.preventDefault();
    const form = event.currentTarget;
    const data = new FormData(form);
    const passphrase = String(data.get("passphrase") ?? "");
    const confirm = String(data.get("confirm") ?? "");
    form.reset();

    if (creating && passphrase !== confirm) {
      fail("The two passphrases don't match. Type them again.");
      return;
    }
    setBusy(true);
    setFailure(null);
    try {
      await (creating ? ipc.vaultCreate(passphrase) : ipc.vaultUnlock(passphrase));
      // Let the gate dissolve before the workspace replaces it.
      setLeaving(true);
      window.setTimeout(onUnlocked, prefersReducedMotion() ? 0 : LEAVE_MS);
    } catch (e) {
      fail(messageFor(e));
      setBusy(false);
    }
  };

  return (
    <main className="gate" data-leaving={leaving || undefined}>
      <div className="gate-sun" />
      <ParticleField />
      <div className="gate-panel">
        <HorusMark state={busy ? "busy" : "idle"} />
        <h1 className="gate-title">{creating ? "Create your vault" : "Unlock your vault"}</h1>
        <p className="gate-lede">
          {creating
            ? "Everything you write in Horus is encrypted with this passphrase. It can't be recovered yet, so keep it somewhere safe."
            : "Your notes stay encrypted on this device until you enter the passphrase."}
        </p>
        <form onSubmit={submit} className="gate-form">
          <label className="field">
            <span className="field-label">Passphrase</span>
            <input
              name="passphrase"
              type="password"
              required
              minLength={creating ? MIN_LENGTH : undefined}
              autoFocus
              disabled={busy}
              autoComplete={creating ? "new-password" : "current-password"}
              aria-invalid={failure ? true : undefined}
              className="field-input"
            />
            {creating && <span className="field-hint">At least {MIN_LENGTH} characters.</span>}
          </label>
          {creating && (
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
          <button type="submit" disabled={busy} className="btn btn-primary btn-wide">
            {busy
              ? creating
                ? "Creating vault…"
                : "Unlocking…"
              : creating
                ? "Create vault"
                : "Unlock vault"}
          </button>
        </form>
        {location && (
          <p className="gate-where">
            {creating ? "Will be stored on this device in" : "Stored on this device in"} <span>{location}</span>
          </p>
        )}
      </div>
    </main>
  );
}
