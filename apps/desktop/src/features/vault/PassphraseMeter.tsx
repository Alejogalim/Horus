import { useEffect, useRef, useState } from "react";
import { ipc, type PassphraseStrength } from "../../lib/ipc";

interface Props {
  /** The passphrase being typed. Never stored beyond this component. */
  value: string;
  /** Called whenever the estimate changes, so a form can ask for "Use it anyway". */
  onStrength?: (strength: PassphraseStrength | null) => void;
}

/**
 * A calm four-level meter and a one-line hint. It only advises: the minimum
 * length is the rule, and a weak passphrase can still be used deliberately.
 */
export function PassphraseMeter({ value, onStrength }: Props) {
  // The estimate is tagged with the text it belongs to, so a later edit never
  // shows the previous score while the new one is on its way.
  const [result, setResult] = useState<{ value: string; strength: PassphraseStrength } | null>(
    null,
  );
  // The callback is read through a ref so a parent's inline function does not
  // re-run the estimate on every render.
  const notify = useRef(onStrength);
  useEffect(() => {
    notify.current = onStrength;
  }, [onStrength]);

  useEffect(() => {
    if (!value) {
      notify.current?.(null);
      return;
    }
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void ipc.passphraseStrength(value).then(
        (next) => {
          if (cancelled) return;
          setResult({ value, strength: next });
          notify.current?.(next);
        },
        () => undefined,
      );
    }, 180);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [value]);

  if (!value) return null;
  const strength = result?.value === value ? result.strength : null;
  const level = strength?.level ?? 0;

  return (
    <div className="strength" data-level={level || undefined} aria-live="polite">
      <div
        className="strength-bars"
        role="img"
        aria-label={`Passphrase strength: ${strength?.label ?? "checking"}`}
      >
        {[1, 2, 3, 4].map((step) => (
          <span key={step} className="strength-bar" data-filled={step <= level || undefined} />
        ))}
      </div>
      <p className="strength-line">
        <span className="strength-label" data-level={level || undefined}>
          {strength?.label ?? "Checking…"}
        </span>
        {strength && <span className="strength-hint">{strength.hint}</span>}
      </p>
    </div>
  );
}
