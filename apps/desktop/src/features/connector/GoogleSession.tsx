import type { ConnectorStatus, SignInStatus } from "../../lib/ipc";

export const SIGN_IN_OPEN = new Set(["launching", "waiting", "ready", "finishing", "closed"]);
export const SIGN_IN_POLLING = new Set(["launching", "waiting", "ready", "finishing"]);

export function googleSessionText(
  status: ConnectorStatus | null,
  signIn: SignInStatus | null,
): string {
  if (!status) return "Checking Google\u2026";
  if (!status.available) return "Google connector not installed";
  if (signIn) {
    if (signIn.state === "launching") return "Starting the sign-in window\u2026";
    if (signIn.state === "waiting") {
      return `Waiting for sign-in \u00b7 Gmail ${signIn.gmail ? "ok" : "\u2026"} \u00b7 Classroom ${
        signIn.classroom ? "ok" : "\u2026"
      }`;
    }
    if (signIn.state === "ready") return "Signed in \u2014 click Done to save";
    if (signIn.state === "finishing") return "Closing the window and checking the session\u2026";
    if (signIn.state === "closed") return "Sign-in window closed \u2014 click Done to check";
    if (signIn.state === "failed") return signIn.message ?? "Google sign-in failed";
  }
  return status.hasSession ? "Signed in" : "Not signed in";
}

interface Props {
  status: ConnectorStatus | null;
  signIn: SignInStatus | null;
  busy: boolean;
  error: string | null;
  onStart: () => void;
  onFinish: () => void;
  onCancel: () => void;
  onSignOut?: () => void;
  compact?: boolean;
}

/**
 * The manual Google sign-in panel shared by the Connector tab and the Inbox.
 * Sign-in happens once in a headed Camoufox window; Horus then reads headlessly.
 */
export function GoogleSessionPanel({
  status,
  signIn,
  busy,
  error,
  onStart,
  onFinish,
  onCancel,
  onSignOut,
  compact = false,
}: Props) {
  const signInOpen = Boolean(signIn && SIGN_IN_OPEN.has(signIn.state));
  const canFinish = Boolean(signIn && (signIn.state === "ready" || signIn.state === "closed"));
  const sessionReady = Boolean(status?.hasSession || signIn?.state === "ready");
  const dotState = !status?.available || !sessionReady ? "idle" : "ok";
  const label = googleSessionText(status, signIn);

  return (
    <section
      className={compact ? "connector-session connector-session-compact" : "connector-session"}
      aria-label="Google session"
    >
      {!compact && (
        <div className="connector-session-head">
          <h2>Google session</h2>
          <p>
            Sign in once in the Camoufox window. Horus keeps the profile and reads Gmail and
            Classroom headlessly. Read-only.
          </p>
        </div>
      )}
      <div className="connector-session-row">
        <div className="connector-session-status">
          <span className="org-dot" data-state={dotState} />
          <span>{label}</span>
        </div>
        <div className="connector-session-actions">
          {!signInOpen && !sessionReady && (
            <button
              className="btn btn-primary"
              onClick={onStart}
              disabled={busy || !status?.available}
            >
              {busy ? "Opening\u2026" : "Sign in with Google"}
            </button>
          )}
          {!signInOpen && sessionReady && (
            <>
              <button
                className="btn btn-quiet"
                onClick={onStart}
                disabled={busy || !status?.available}
              >
                Sign in again
              </button>
              {onSignOut && (
                <button className="btn btn-quiet" onClick={onSignOut} disabled={busy}>
                  Sign out
                </button>
              )}
            </>
          )}
          {signInOpen && (
            <>
              <button
                className="btn btn-primary"
                onClick={onFinish}
                disabled={busy || !canFinish}
              >
                {busy ? "Checking\u2026" : "Done"}
              </button>
              <button
                className="btn btn-quiet"
                onClick={onCancel}
                disabled={busy || signIn?.state === "finishing"}
              >
                Cancel
              </button>
            </>
          )}
        </div>
      </div>
      {signIn?.message && <p className="org-meta">{signIn.message}</p>}
      {error && <p className="connector-session-error">{error}</p>}
    </section>
  );
}
