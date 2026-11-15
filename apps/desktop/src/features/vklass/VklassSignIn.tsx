import { useState, type FormEvent } from "react";
import { IpcCallError, ipc, type ConnectorStatus } from "../../lib/ipc";

function readableError(error: unknown): string {
  if (error instanceof IpcCallError) return error.message;
  return "Vklass could not be reached.";
}

interface Props {
  busy: boolean;
  onBusy: (busy: boolean) => void;
  onError: (message: string) => void;
  onSignedIn: (status: ConnectorStatus) => void | Promise<void>;
}

export function VklassSignIn({ busy, onBusy, onError, onSignedIn }: Props) {
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!username.trim() || !password) {
      onError("Enter your Vklass username and password.");
      return;
    }
    onBusy(true);
    try {
      const next = await ipc.vklassSetCredentials(username, password);
      setPassword("");
      await onSignedIn(next);
    } catch (error) {
      onError(readableError(error));
    } finally {
      onBusy(false);
    }
  };

  return (
    <form className="org-auth" onSubmit={(event) => void submit(event)}>
      <div className="org-auth-head">
        <h2>Sign in to Vklass</h2>
        <p>
          The connector logs in on this device and keeps its browser session in{" "}
          <code>connectors/vklass/.session</code>. Your password is not stored in the Horus vault.
        </p>
      </div>
      <div className="org-form">
        <label className="field">
          <span className="field-label">Username</span>
          <input
            className="field-input"
            value={username}
            onChange={(event) => setUsername(event.target.value)}
            autoComplete="username"
            spellCheck={false}
            disabled={busy}
          />
        </label>
        <label className="field">
          <span className="field-label">Password</span>
          <input
            className="field-input"
            type="password"
            value={password}
            onChange={(event) => setPassword(event.target.value)}
            autoComplete="current-password"
            disabled={busy}
          />
        </label>
        <button className="btn btn-primary" type="submit" disabled={busy}>
          {busy ? "Signing in\u2026" : "Sign in and sync"}
        </button>
      </div>
    </form>
  );
}
