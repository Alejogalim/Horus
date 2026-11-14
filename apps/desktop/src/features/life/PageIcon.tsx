import { Icon, ICON_NAMES, type IconName } from "../../components/Icon";

/** Emoji offered by the page icon picker. */
export const EMOJI_CHOICES = [
  "📚",
  "📝",
  "🧪",
  "🧠",
  "🎯",
  "🌱",
  "☀️",
  "⭐",
  "🔥",
  "💡",
  "📌",
  "🗓️",
  "✅",
  "❓",
  "🎵",
  "🧭",
  "🌍",
  "⚙️",
];

const KNOWN = new Set<string>(ICON_NAMES);

/** An emoji or `icon:<name>`, or nothing when the page has no icon. */
export function PageIcon({ icon, className }: { icon: string | null; className?: string }) {
  if (!icon) return null;
  if (icon.startsWith("icon:")) {
    const name = icon.slice("icon:".length);
    if (!KNOWN.has(name)) return null;
    return (
      <span className={`page-icon ${className ?? ""}`} aria-hidden="true">
        <Icon name={name as IconName} />
      </span>
    );
  }
  return (
    <span className={`page-icon page-icon-emoji ${className ?? ""}`} aria-hidden="true">
      {icon}
    </span>
  );
}

/** The symbol a link can show without React: emoji as is, app icons as a glyph. */
const LINK_GLYPH: Record<string, string> = {
  life: "▤",
  projects: "◈",
  organizer: "▦",
  folder: "▣",
  map: "◫",
  pin: "⚲",
  shield: "⛉",
  apps: "▦",
  search: "⌕",
  keyboard: "⌨",
  lock: "⚿",
  alert: "!",
  check: "✓",
};

/** The text an inline page link puts before its title. */
export function pageIconGlyph(icon: string | null | undefined): string {
  if (!icon) return "";
  return icon.startsWith("icon:") ? (LINK_GLYPH[icon.slice(5)] ?? "") : icon;
}
