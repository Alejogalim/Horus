/** Colour theme. Only the preference is stored; never any vault content. */
export type Theme = "dark" | "light";

const KEY = "horus.theme";

function apply(theme: Theme): void {
  document.documentElement.dataset.theme = theme;
}

export function initTheme(): Theme {
  let theme: Theme = window.matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
  try {
    const stored = localStorage.getItem(KEY);
    if (stored === "dark" || stored === "light") theme = stored;
  } catch {
    // Storage can be unavailable; the system preference is a fine default.
  }
  apply(theme);
  return theme;
}

export function currentTheme(): Theme {
  return document.documentElement.dataset.theme === "light" ? "light" : "dark";
}

export function setTheme(theme: Theme): void {
  apply(theme);
  try {
    localStorage.setItem(KEY, theme);
  } catch {
    // Not persisted; the choice still holds for this session.
  }
}
