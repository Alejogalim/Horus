import { useEffect, useState } from "react";
import { HorusMark } from "../components/HorusMark";
import { UnlockScreen } from "../features/vault/UnlockScreen";
import { Shell } from "./Shell";
import { ipc, onLockPending, onVaultLocked, type VaultStatus } from "../lib/ipc";
import { saveAll } from "../lib/saveRegistry";

type View = VaultStatus | "loading" | "failed";

export function App() {
  const [view, setView] = useState<View>("loading");

  useEffect(() => {
    ipc
      .vaultStatus()
      .then(setView)
      .catch(() => setView("failed"));
  }, []);

  // An automatic lock asks the page to save first. Even a failed save answers,
  // because the security lock must not wait on the editor; Rust locks after
  // 1.5 s whether or not the answer arrives.
  useEffect(
    () =>
      onLockPending(() => {
        void saveAll()
          .catch(() => undefined)
          .finally(() => {
            void ipc.lockSaveDone().catch(() => undefined);
          });
      }),
    [],
  );

  // The vault can lock itself while the owner is away (sleep, screen lock,
  // idle). Reloading discards every decrypted value and shows the gate again.
  useEffect(() => onVaultLocked(() => window.location.reload()), []);

  if (view === "loading") {
    return (
      <div className="splash" role="status" aria-label="Opening Horus">
        <HorusMark state="busy" />
      </div>
    );
  }
  if (view === "failed") {
    return (
      <div className="splash">
        <HorusMark state="closed" />
        <p role="alert" className="splash-error">
          Horus could not start its secure backend. Close the app and open it again.
        </p>
      </div>
    );
  }
  if (view === "unlocked") return <Shell />;
  return (
    <UnlockScreen
      mode={view === "no_vault" ? "create" : "unlock"}
      onUnlocked={() => setView("unlocked")}
    />
  );
}
