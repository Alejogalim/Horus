/**
 * Screen transitions, done with plain CSS animations. The browser's View
 * Transitions API is deliberately not used: with it, WebKitGTK 2.54 aborted its
 * web process at the moment of unlocking (the abort came from script running
 * right where `document.startViewTransition` was called), taking the window down.
 */

export function prefersReducedMotion(): boolean {
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/**
 * Switches theme behind a growing disc: a round layer in the next theme's
 * background colour spreads from `origin` until it covers the window, `apply`
 * flips the theme underneath, and the layer fades away. The disc is sized to
 * reach the farthest corner and animated with `transform: scale()`, so the
 * whole switch stays on the compositor and nothing repaints per frame.
 */
export function revealTheme(
  next: "dark" | "light",
  origin: { x: number; y: number },
  apply: () => void,
): void {
  if (prefersReducedMotion()) {
    apply();
    return;
  }
  const radius = Math.hypot(
    Math.max(origin.x, window.innerWidth - origin.x),
    Math.max(origin.y, window.innerHeight - origin.y),
  );
  const wipe = document.createElement("div");
  wipe.className = "theme-wipe";
  wipe.dataset.theme = next;
  wipe.style.left = `${origin.x}px`;
  wipe.style.top = `${origin.y}px`;
  wipe.style.width = `${radius * 2}px`;
  wipe.style.height = `${radius * 2}px`;
  let applied = false;
  const finish = () => {
    if (!applied) apply();
    applied = true;
    wipe.remove();
  };
  wipe.addEventListener("animationend", () => {
    if (!applied) {
      applied = true;
      apply();
      wipe.classList.add("theme-wipe-out");
    } else {
      wipe.remove();
    }
  });
  // Backstop: a hidden window may never deliver animationend.
  window.setTimeout(finish, 1000);
  document.body.append(wipe);
}
