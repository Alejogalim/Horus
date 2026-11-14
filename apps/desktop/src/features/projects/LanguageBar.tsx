import type { Language } from "../../lib/projectInfo";
import { percentOf } from "./dashboard";

/** One colour per language, cycled; the CSS gives each class its fill. */
export const languageClass = (index: number) => `lang-${index % 6}`;

function describe(languages: Language[]): string {
  const total = languages.reduce((sum, language) => sum + language.bytes, 0);
  if (total === 0) return "No files counted yet";
  return languages
    .slice(0, 3)
    .map((language) => `${language.name} ${percentOf(language.bytes, total)}%`)
    .join(", ");
}

/**
 * The language bar. Widths and positions are SVG geometry attributes, so no
 * inline styles are needed and the CSP stays strict.
 */
export function LanguageBar({ languages }: { languages: Language[] }) {
  const total = languages.reduce((sum, language) => sum + Math.max(0, language.bytes), 0);
  const segments = languages.map((language, index) => {
    const before = languages
      .slice(0, index)
      .reduce((sum, other) => sum + Math.max(0, other.bytes), 0);
    const share = (bytes: number) => (total > 0 ? (Math.max(0, bytes) / total) * 100 : 0);
    return { key: `${language.name}-${index}`, left: share(before), width: share(language.bytes) };
  });

  return (
    <div className="lang-bar" role="img" aria-label={describe(languages)}>
      {total > 0 && (
        <svg viewBox="0 0 100 6" preserveAspectRatio="none" aria-hidden="true">
          {segments.map((segment, index) => (
            <rect
              key={segment.key}
              className={`lang-seg ${languageClass(index)}`}
              x={segment.left}
              y="0"
              width={segment.width}
              height="6"
            />
          ))}
        </svg>
      )}
    </div>
  );
}
