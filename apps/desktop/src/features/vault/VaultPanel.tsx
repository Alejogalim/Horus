import { useEffect, useState, type SubmitEventHandler } from "react";
import { Icon } from "../../components/Icon";
import { AUTO_LOCK_CHOICES, AUTO_LOCK_DEFAULT, autoLockLabel } from "../../lib/autoLock";
import { EXPERIMENTAL_WARNING } from "../../lib/experimental";
import {
  IpcCallError,
  ipc,
  onBackupChanged,
  type Backup,
  type HardeningStatus,
  type PassphraseStrength,
  type SemanticStatus,
} from "../../lib/ipc";
import { indexPercent, sizeLabel } from "../../lib/semantic";
import { PassphraseMeter } from "./PassphraseMeter";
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
  /** Tells the shell the model is now loaded, so "by meaning" can appear. */
  onSemanticReady?: () => void;
  /** The Experimental connectors switch, owned by the shell. */
  connectorsEnabled: boolean;
  /** Told whenever the switch was saved, so the shell can hide its section. */
  onConnectorsEnabledChange: (enabled: boolean) => void;
}

/** Vault settings: passphrase, recovery key, auto-lock, system lock, backups. */
export function VaultPanel({
  onClose,
  onSemanticReady,
  connectorsEnabled,
  onConnectorsEnabledChange,
}: Props) {
  const [busy, setBusy] = useState<
    "passphrase" | "recovery" | "backup" | "folder" | "connectors" | null
  >(null);
  const [passNote, setPassNote] = useState<Note | null>(null);
  const [keyNote, setKeyNote] = useState<Note | null>(null);
  const [backupNote, setBackupNote] = useState<Note | null>(null);
  const [connectorsNote, setConnectorsNote] = useState<Note | null>(null);
  const [trayNote, setTrayNote] = useState<Note | null>(null);
  const [hasKey, setHasKey] = useState<boolean | null>(null);
  const [newKey, setNewKey] = useState<string | null>(null);
  const [hardening, setHardening] = useState<HardeningStatus | null>(null);
  const [nextPassphrase, setNextPassphrase] = useState("");
  const [nextStrength, setNextStrength] = useState<PassphraseStrength | null>(null);
  const [allowWeak, setAllowWeak] = useState(false);
  const [backups, setBackups] = useState<Backup[] | null>(null);
  const [location, setLocation] = useState("");
  const [semantic, setSemantic] = useState<SemanticStatus | null>(null);
  const [semanticBusy, setSemanticBusy] = useState<"download" | "prepare" | "index" | null>(null);
  const [semanticNote, setSemanticNote] = useState<Note | null>(null);

  const minutes = hardening?.autoLockMinutes ?? AUTO_LOCK_DEFAULT;
  const lockOnSleep = hardening?.lockOnSleep ?? true;
  const newestBackup = hardening?.newestBackup ?? null;

  useEffect(() => {
    ipc.vaultHasRecoveryKey().then(setHasKey, () => undefined);
    ipc.backupList().then(setBackups, () => setBackups([]));
    ipc.hardeningStatus().then(setHardening, () => undefined);
    ipc.vaultLocation().then(setLocation, () => undefined);
    ipc.semanticStatus().then(
      (status) => {
        setSemantic(status);
        if (status.ready) onSemanticReady?.();
      },
      () => undefined,
    );
  }, [onSemanticReady]);

  // A backup's copy or check moves on by itself; refresh what the panel shows.
  useEffect(
    () =>
      onBackupChanged(() => {
        ipc.backupList().then(setBackups, () => undefined);
        ipc.hardeningStatus().then(setHardening, () => undefined);
      }),
    [],
  );

  // The system lock listeners report readiness a moment after launch, and a
  // backup's check can finish without announcing it. A cheap poll keeps the
  // panel honest.
  useEffect(() => {
    const timer = window.setInterval(() => {
      ipc.hardeningStatus().then(setHardening, () => undefined);
    }, 3000);
    return () => window.clearInterval(timer);
  }, []);

  // While the model downloads, its size on disk is the only honest progress:
  // poll it, since the vault lock is free and status stays cheap.
  useEffect(() => {
    if (semanticBusy !== "download") return;
    const timer = window.setInterval(() => {
      ipc.semanticStatus().then(setSemantic, () => undefined);
    }, 500);
    return () => window.clearInterval(timer);
  }, [semanticBusy]);

  /** Embed the remaining stale pages, one batch per call. */
  const indexAll = async (status: SemanticStatus) => {
    setSemanticBusy("index");
    setSemanticNote(null);
    let current = status;
    try {
      while (current.pendingPages > 0) {
        const batch = await ipc.semanticRefreshBatch();
        current = batch.status;
        setSemantic(current);
        if (batch.indexed === 0) break;
        await new Promise((resolve) => window.setTimeout(resolve, 30));
      }
      setSemanticNote({ text: "Search by meaning is up to date.", bad: false });
    } catch {
      setSemanticNote({ text: "The index couldn't be updated.", bad: true });
    } finally {
      setSemanticBusy(null);
    }
  };

  const downloadModel = async () => {
    setSemanticBusy("download");
    setSemanticNote(null);
    let downloaded: SemanticStatus | null = null;
    try {
      downloaded = await ipc.semanticDownloadModel();
      setSemantic(downloaded);
      setSemanticNote({ text: "Model downloaded. Pages are being indexed.", bad: false });
      if (downloaded.ready) onSemanticReady?.();
    } catch {
      setSemanticNote({ text: "The model couldn't be downloaded.", bad: true });
    } finally {
      setSemanticBusy(null);
    }
    if (downloaded) void indexAll(downloaded);
  };

  const prepareModel = async () => {
    setSemanticBusy("prepare");
    setSemanticNote(null);
    let prepared: SemanticStatus | null = null;
    try {
      prepared = await ipc.semanticPrepare();
      setSemantic(prepared);
      if (prepared.ready) onSemanticReady?.();
    } catch {
      setSemanticNote({ text: "The model couldn't be loaded.", bad: true });
    } finally {
      setSemanticBusy(null);
    }
    if (prepared?.pendingPages) void indexAll(prepared);
  };

  const rebuildIndex = async () => {
    setSemanticBusy("index");
    setSemanticNote(null);
    try {
      const status = await ipc.semanticRebuild();
      setSemantic(status);
      void indexAll(status);
    } catch {
      setSemanticNote({ text: "The index couldn't be cleared.", bad: true });
      setSemanticBusy(null);
    }
  };

  // The passphrase is sent once and cleared; the meter only reads it while it
  // is being typed.
  const changePassphrase: SubmitEventHandler<HTMLFormElement> = async (event) => {
    event.preventDefault();
    const form = event.currentTarget;
    const data = new FormData(form);
    const current = String(data.get("current") ?? "");
    const next = nextPassphrase;
    const repeat = String(data.get("repeat") ?? "");
    form.reset();
    setNextPassphrase("");
    setNextStrength(null);
    setAllowWeak(false);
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
      const backup = await ipc.backupNow();
      setBackups(await ipc.backupList());
      setHardening(await ipc.hardeningStatus());
      setBackupNote({
        text:
          backup.source === "local"
            ? "Backup made. Its check runs in the background."
            : "Backup made.",
        bad: false,
      });
    } catch {
      setBackupNote({ text: "The backup couldn't be made.", bad: true });
    } finally {
      setBusy(null);
    }
  };

  const chooseMinutes = async (value: number) => {
    try {
      setHardening(await ipc.hardeningSetAutoLock(value));
    } catch {
      setPassNote({ text: "The auto-lock choice couldn't be saved.", bad: true });
    }
  };

  const toggleLockOnSleep = async () => {
    const enabled = !(hardening?.lockOnSleep ?? true);
    try {
      setHardening(await ipc.hardeningSetLockOnSleep(enabled));
    } catch {
      setPassNote({ text: "The sleep-lock choice couldn't be saved.", bad: true });
    }
  };

  const toggleCloseToTray = async () => {
    const enabled = !(hardening?.closeToTray ?? false);
    try {
      setHardening(await ipc.hardeningSetCloseToTray(enabled));
      setTrayNote(null);
    } catch {
      setTrayNote({ text: "The close-to-tray choice couldn't be saved.", bad: true });
    }
  };

  const toggleConnectors = async () => {
    const enabled = !connectorsEnabled;
    setBusy("connectors");
    setConnectorsNote(null);
    try {
      await ipc.experimentalSet(enabled);
      onConnectorsEnabledChange(enabled);
    } catch {
      setConnectorsNote({ text: "The switch couldn't be saved.", bad: true });
    } finally {
      setBusy(null);
    }
  };

  const chooseSecondFolder = async () => {
    setBusy("folder");
    setBackupNote(null);
    try {
      const status = await ipc.backupSecondFolderPick();
      if (status) setHardening(status);
    } catch {
      setBackupNote({ text: "That folder couldn't be used.", bad: true });
    } finally {
      setBusy(null);
    }
  };

  const clearSecondFolder = async () => {
    setBusy("folder");
    try {
      setHardening(await ipc.backupSecondFolderClear());
    } catch {
      setBackupNote({ text: "The second folder couldn't be cleared.", bad: true });
    } finally {
      setBusy(null);
    }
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
                  value={nextPassphrase}
                  onChange={(event) => {
                    setNextPassphrase(event.target.value);
                    setAllowWeak(false);
                  }}
                />
              </label>
              <PassphraseMeter value={nextPassphrase} onStrength={setNextStrength} />
              {nextPassphrase.length >= MIN_LENGTH &&
                nextStrength !== null &&
                nextStrength.level < 2 &&
                !allowWeak && (
                  <p className="strength-weak" role="status">
                    <Icon name="alert" />
                    This passphrase would be easy to guess.
                    <button type="button" className="link" onClick={() => setAllowWeak(true)}>
                      Use it anyway
                    </button>
                  </p>
                )}
              <label className="field">
                <span className="field-label">Repeat new passphrase</span>
                <input name="repeat" type="password" required autoComplete="new-password" className="field-input" />
              </label>
              <Status note={passNote} />
              <button
                type="submit"
                className="btn btn-quiet"
                disabled={
                  busy !== null ||
                  (nextPassphrase.length >= MIN_LENGTH &&
                    nextStrength !== null &&
                    nextStrength.level < 2 &&
                    !allowWeak)
                }
              >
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
            <p className="panel-text">
              Lock the vault when the keyboard and pointer have been still for a while. The timer runs in Horus's
              backend, so reloading the window does not reset it; requests from connected apps never count as activity.
            </p>
            <div className="choices" role="radiogroup" aria-label="Lock after">
              {AUTO_LOCK_CHOICES.map((choice) => (
                <button
                  key={choice}
                  role="radio"
                  aria-checked={minutes === choice}
                  className="choice"
                  onClick={() => void chooseMinutes(choice)}
                >
                  {autoLockLabel(choice)}
                </button>
              ))}
            </div>
            <p className="panel-text panel-spaced">Lock when the computer sleeps or the screen locks.</p>
            <button
              role="switch"
              aria-checked={lockOnSleep}
              className="choice"
              onClick={() => void toggleLockOnSleep()}
            >
              {lockOnSleep ? "On" : "Off"}
            </button>
            {hardening && !hardening.systemLockSupported && (
              <p className="panel-text panel-warn">System lock events are not supported yet on this computer.</p>
            )}
            {hardening?.systemLockSupported && !hardening.systemLockAvailable && (
              <p className="panel-text panel-warn">
                System lock events are not available on this computer.
              </p>
            )}
          </section>

          <section className="panel-section">
            <h3 className="sheet-title">Close to tray</h3>
            <p className="panel-text">
              Keep Horus running in the tray when the window closes. Reminders and sync keep working; the door stays
              reachable.
            </p>
            <button
              role="switch"
              aria-checked={hardening?.closeToTray ?? false}
              aria-label="Close to tray"
              className="choice"
              onClick={() => void toggleCloseToTray()}
            >
              {hardening?.closeToTray ? "On" : "Off"}
            </button>
            <Status note={trayNote} />
          </section>

          <section className="panel-section">
            <h3 className="sheet-title">Experimental connectors</h3>
            <p className="panel-text">
              Vklass and Google are read through a browser Horus starts on this computer. The
              connector is early software: a change on the other side can break it, so it stays
              off until you turn it on.
            </p>
            <button
              role="switch"
              aria-checked={connectorsEnabled}
              aria-label="Experimental connectors"
              className="choice"
              disabled={busy !== null}
              onClick={() => void toggleConnectors()}
            >
              {connectorsEnabled ? "On" : "Off"}
            </button>
            <p className="panel-text panel-warn">{EXPERIMENTAL_WARNING}</p>
            <Status note={connectorsNote} />
          </section>

          <section className="panel-section">
            <h3 className="sheet-title">Search by meaning</h3>
            <p className="panel-text">
              Finds pages by what they are about, not by the words they contain. A small model runs on this computer;
              the page text and the vectors stay inside the encrypted vault and nothing is sent anywhere.
            </p>
            {semantic ? (
              <>
                <div className="semantic-status">
                  <span>{semantic.model}</span>
                  <span className="semantic-size">{sizeLabel(semantic.modelBytes)}</span>
                </div>
                {semanticBusy === "download" ? (
                  <>
                    <progress
                      className="semantic-progress"
                      value={indexPercent(semantic.diskBytes, semantic.modelBytes)}
                      max={100}
                      aria-label="Model download progress"
                    />
                    <p className="panel-text semantic-counts">
                      {sizeLabel(semantic.diskBytes)} of {sizeLabel(semantic.modelBytes)}
                    </p>
                  </>
                ) : (
                  semantic.totalPages > 0 && (
                    <>
                      <progress
                        className="semantic-progress"
                        value={indexPercent(semantic.indexedPages, semantic.totalPages)}
                        max={100}
                        aria-label="Pages indexed for search by meaning"
                      />
                      <p className="panel-text semantic-counts">
                        {semantic.indexedPages} of {semantic.totalPages} pages · {semantic.chunks} chunks ·{" "}
                        {sizeLabel(semantic.vectorBytes)} of vectors
                      </p>
                    </>
                  )
                )}
                {semanticBusy === "download" ? (
                  <button className="btn btn-quiet" disabled>
                    Downloading…
                  </button>
                ) : !semantic.downloaded ? (
                  <button className="btn btn-quiet" onClick={() => void downloadModel()}>
                    {`Download model (${sizeLabel(semantic.modelBytes)})`}
                  </button>
                ) : !semantic.ready ? (
                  <button
                    className="btn btn-quiet"
                    disabled={semanticBusy !== null}
                    onClick={() => void prepareModel()}
                  >
                    {semanticBusy === "prepare" ? "Loading…" : "Load model"}
                  </button>
                ) : (
                  <div className="semantic-actions">
                    {semantic.pendingPages > 0 && semanticBusy !== "index" && (
                      <button className="btn btn-quiet" onClick={() => void indexAll(semantic)}>
                        Index {semantic.pendingPages} pages
                      </button>
                    )}
                    <button
                      className="btn btn-quiet"
                      disabled={semanticBusy !== null}
                      onClick={() => void rebuildIndex()}
                    >
                      {semanticBusy === "index" ? "Indexing…" : "Rebuild index"}
                    </button>
                  </div>
                )}
              </>
            ) : (
              <p className="panel-text">Checking the model…</p>
            )}
            <Status note={semanticNote} />
          </section>

          <section className="panel-section">
            <h3 className="sheet-title">Backups</h3>
            <p className="panel-text">
              One is made each day you unlock the vault. Every backup from the last week is kept, then one per week
              for four weeks. Each one is checked once: its database is opened, its project store quick-checked, and
              every encrypted document decrypted to prove its seal. To go back to one, lock the vault and choose
              “Restore a backup”.
            </p>
            {location && <p className="panel-path">{location}/backups</p>}
            <ul className="backup-list">
              {backups?.map((backup) => (
                <li key={`${backup.source}-${backup.name}`} className="backup-row backup-row-static">
                  <span>
                    {BACKUP_DATE.format(new Date(backup.createdAt))}
                    {backup.source === "second" && <span className="backup-where"> · second folder</span>}
                  </span>
                  <span className="backup-size">{size(backup.sizeBytes)}</span>
                </li>
              ))}
              {backups?.length === 0 && <li className="inspector-none">No backups yet</li>}
            </ul>
            {newestBackup && (
              <p
                className={
                  newestBackup.verified === false ? "notice" : "panel-text backup-check"
                }
              >
                <Icon name={newestBackup.verified === false ? "alert" : "check"} />
                {newestBackup.verified === null
                  ? "The newest backup is being checked."
                  : newestBackup.verified
                    ? "The newest backup is verified."
                    : `The newest backup failed its check${newestBackup.failure ? `: ${newestBackup.failure}` : "."}`}
              </p>
            )}
            <p className="panel-text panel-spaced">
              Second folder: {hardening?.secondFolder ?? "not set"}
            </p>
            <div className="choices">
              <button
                className="btn btn-quiet"
                disabled={busy !== null}
                onClick={() => void chooseSecondFolder()}
              >
                {busy === "folder" ? "Choosing…" : hardening?.secondFolder ? "Change folder" : "Choose folder"}
              </button>
              {hardening?.secondFolder && (
                <button
                  className="btn btn-quiet"
                  disabled={busy !== null}
                  onClick={() => void clearSecondFolder()}
                >
                  Stop copying
                </button>
              )}
            </div>
            {hardening?.secondFolderError && (
              <p className="notice">
                <Icon name="alert" />
                Second folder not reachable: {hardening.secondFolderError}
              </p>
            )}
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
