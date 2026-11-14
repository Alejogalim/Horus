import { useEffect, useState } from "react";
import { NO_MARKS, advance, nextWake, saveNotice, type SaveMarks, type SaveState } from "../../lib/saveIndicator";

/**
 * The save indicator under the page title. It is quiet on purpose: a save that
 * finishes quickly says nothing, "Saving…" waits 600 ms before it appears, and
 * "Saved" fades in and leaves two seconds after the last save. Typing another
 * word refreshes it without flipping back and forth, and only an error that is
 * still unresolved is red. The one timer lives here, so a notice expiring
 * re-renders this span and nothing else: not the editor, the word count or the
 * page list.
 *
 * `at` is when the parent saw this state, so nothing reads a clock in render.
 */
export function SaveIndicator({ state, at }: { state: SaveState; at: number }) {
  // What has happened so far: when a save last finished, when one started.
  const [marks, setMarks] = useState<SaveMarks>(NO_MARKS);
  const [seenAt, setSeenAt] = useState(at);
  if (seenAt !== at) {
    // Adjusted in render, the way React asks: a new state is a new fact, and
    // this keeps a keystroke from costing an extra render pass.
    setSeenAt(at);
    setMarks(advance(marks, state, at));
  }

  // The clock only moves when a timer fires; it never runs backwards.
  const [wokeAt, setWokeAt] = useState(at);
  const clock = wokeAt > at ? wokeAt : at;
  const notice = saveNotice(marks, clock);
  const shown = notice.label !== "";

  // The last words stay in place while they fade out, instead of vanishing.
  const [held, setHeld] = useState("");
  if (notice.label && notice.label !== held) setHeld(notice.label);
  const text = held;

  // Wake exactly when the notice would change, and not a moment before.
  useEffect(() => {
    const due = nextWake(marks, clock);
    if (due === null) return;
    const timer = window.setTimeout(() => setWokeAt(performance.now()), Math.max(due - clock, 0));
    return () => window.clearTimeout(timer);
  }, [marks, clock]);

  return (
    <span className="save" data-tone={notice.label === "Not saved" ? "error" : undefined} role="status">
      <span className="save-text" data-shown={shown ? "" : undefined} aria-hidden={shown ? undefined : true}>
        {text}
      </span>
    </span>
  );
}
