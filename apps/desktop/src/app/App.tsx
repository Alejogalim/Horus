import { useEffect, useState } from "react";
import { HorusMark } from "../components/HorusMark";
import { UnlockScreen } from "../features/vault/UnlockScreen";
import { LifeScreen } from "../features/life/LifeScreen";
import { ipc, type VaultStatus } from "../lib/ipc";
import { withTransition } from "../lib/transition";

type View = VaultStatus | "loading" | "failed";

export function App() {
  const [view, setView] = useState<View>("loading");

  useEffect(() => {
    ipc
      .vaultStatus()
      .then(setView)
      .catch(() => setView("failed"));
  }, []);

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
  if (view === "unlocked") return <LifeScreen />;
  return (
    <UnlockScreen
      mode={view === "no_vault" ? "create" : "unlock"}
      onUnlocked={() => withTransition(() => setView("unlocked"), "enter")}
    />
  );
}
