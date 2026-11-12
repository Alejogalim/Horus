import { useId } from "react";

/**
 * The Horus emblem: the eye set inside a sun. `variant="emblem"` is the full
 * drawing (rays, ring, orbiting dots) for large sizes; `variant="glyph"` is the
 * eye alone, for the ribbon. `state` drives the eye: resting, working while the
 * vault key is derived, or closed.
 */
interface Props {
  variant?: "emblem" | "glyph";
  state?: "idle" | "busy" | "closed";
}

const RAY_COUNT = 24;
const ORBIT_COUNT = 12;

/** A swept blade pointing up from radius `from` to `to`, `half` wide at its foot. */
function blade(from: number, to: number, half: number): string {
  const mid = -(from + to) / 2;
  return `M${-half} ${-from}Q${-half * 1.7} ${mid} 0 ${-to}Q${half * 0.3} ${mid} ${half} ${-from}Z`;
}

const LONG = blade(44, 99, 3.6);
const SHORT = blade(44, 79, 2.5);

function Eye() {
  return (
    <g className="mark-eye">
      <path className="mark-line" pathLength={1} d="M-58-20C-30-37 20-37 56-14" />
      <path className="mark-line" pathLength={1} d="M-50 2C-28-22 22-24 50-2L66-5" />
      <path className="mark-line" pathLength={1} d="M-50 2C-24 18 20 18 50-2" />
      <circle className="mark-iris" cx="4" cy="-3" r="11.5" />
      <circle className="mark-glint" cx="0.5" cy="-7" r="2.6" />
      <path className="mark-line mark-late" pathLength={1} d="M-8 16L-12 46" />
      <path className="mark-line mark-late" pathLength={1} d="M6 16C12 40 34 46 40 32C43 24 34 20 31 28" />
    </g>
  );
}

export function HorusMark({ variant = "emblem", state = "idle" }: Props) {
  // The rays pass behind the eye: a mask clears a margin around its strokes.
  const maskId = `mark${useId().replace(/[^a-zA-Z0-9]/g, "")}`;
  if (variant === "glyph") {
    return (
      <svg className="mark mark-glyph" data-state={state} viewBox="-66 -46 140 100" aria-hidden="true">
        <Eye />
      </svg>
    );
  }
  return (
    <svg className="mark mark-emblem" data-state={state} viewBox="-112 -112 224 224" aria-hidden="true">
      <defs>
        <mask id={maskId} maskUnits="userSpaceOnUse" x="-112" y="-112" width="224" height="224">
          <rect x="-112" y="-112" width="224" height="224" fill="#fff" />
          <g fill="none" stroke="#000" strokeWidth="14" strokeLinecap="round" strokeLinejoin="round">
            <path fill="#000" d="M-50 2C-28-22 22-24 50-2C20 18-24 18-50 2Z" />
            <path d="M-58-20C-30-37 20-37 56-14M50-2L66-5M-8 16L-12 46" />
            <path d="M6 16C12 40 34 46 40 32C43 24 34 20 31 28" />
          </g>
        </mask>
      </defs>
      <g mask={`url(#${maskId})`}>
        <g className="mark-turn">
        <g className="mark-rays">
          {Array.from({ length: RAY_COUNT }, (_, i) => (
            <path
              key={i}
              d={i % 2 === 0 ? LONG : SHORT}
              transform={`rotate(${(360 / RAY_COUNT) * i})`}
            />
          ))}
        </g>
        </g>
      </g>
      <g className="mark-orbit">
        {Array.from({ length: ORBIT_COUNT }, (_, i) => (
          <circle
            key={i}
            className={i % 3 === 0 ? "mark-moon mark-moon-full" : "mark-moon"}
            cx="0"
            cy="-106"
            r={i % 3 === 0 ? 2.4 : 1.7}
            transform={`rotate(${(360 / ORBIT_COUNT) * i + 7.5})`}
          />
        ))}
      </g>
      <circle className="mark-ring" cx="0" cy="0" r="106" />
      <Eye />
    </svg>
  );
}
