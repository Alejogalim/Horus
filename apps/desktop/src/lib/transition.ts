import { flushSync } from "react-dom";

/**
 * Runs a state update inside a view transition, so the browser animates
 * between the old and new screen (shared elements such as the sidebar's
 * selection pill glide to their new place). Falls back to a plain update when
 * the API is missing or the user prefers reduced motion.
 *
 * `kind` selects a named root animation defined in index.css.
 */
export function withTransition(update: () => void, kind?: "enter"): void {
  const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  if (reduce || typeof document.startViewTransition !== "function") {
    update();
    return;
  }
  const root = document.documentElement;
  if (kind) root.dataset.vt = kind;
  const transition = document.startViewTransition(() => flushSync(update));
  void transition.finished.finally(() => {
    delete root.dataset.vt;
  });
}
