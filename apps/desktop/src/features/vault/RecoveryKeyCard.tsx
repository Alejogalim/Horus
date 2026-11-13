import { useState } from "react";

interface Props {
  recoveryKey: string;
  /** Label of the button that dismisses the card. */
  doneLabel: string;
  onDone: () => void;
}

/**
 * Shows a recovery key once. The person has to confirm they wrote it down
 * before moving on, because Horus cannot show it again.
 */
export function RecoveryKeyCard({ recoveryKey, doneLabel, onDone }: Props) {
  const [confirmed, setConfirmed] = useState(false);
  return (
    <div className="keycard">
      <p className="keycard-lede">
        This is your recovery key. If you forget your passphrase, it is the only other way into your vault.
      </p>
      <ol className="keycard-key" aria-label="Recovery key">
        {recoveryKey.split("-").map((group, index) => (
          <li key={index}>{group}</li>
        ))}
      </ol>
      <ul className="keycard-rules">
        <li>Write it on paper and keep it somewhere safe.</li>
        <li>Don't store it on this computer or in a photo.</li>
        <li>Anyone who has it can open your vault. Horus can't show it again.</li>
      </ul>
      <label className="check">
        <input type="checkbox" checked={confirmed} onChange={(event) => setConfirmed(event.target.checked)} />
        <span>I have written it down</span>
      </label>
      <button className="btn btn-primary btn-wide" disabled={!confirmed} onClick={onDone}>
        {doneLabel}
      </button>
    </div>
  );
}
