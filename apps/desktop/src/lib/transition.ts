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
 * Switches theme behind a wipe: a layer in the next theme's background colour
 * grows from `origin` until it covers the window, `apply` flips the theme
 * underneath, and the layer fades away.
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
  const wipe = document.createElement("div");
  wipe.className = "theme-wipe";
  wipe.dataset.theme = next;
  wipe.style.setProperty("--wipe-x", `${origin.x}px`);
  wipe.style.setProperty("--wipe-y", `${origin.y}px`);
  let applied = false;
  wipe.addEventListener("animationend", () => {
    if (!applied) {
      applied = true;
      apply();
      wipe.classList.add("theme-wipe-out");
    } else {
      wipe.remove();
    }
  });
  document.body.append(wipe);
}
