/**
 * The Horus eye. Its strokes draw themselves on first paint; `state` drives
 * the iris: resting, turning while the vault key is derived, or closed.
 */
export function HorusMark({ state = "idle" }: { state?: "idle" | "busy" | "closed" }) {
  return (
    <svg
      className="mark"
      data-state={state}
      viewBox="0 0 64 48"
      fill="none"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path className="mark-line mark-brow" pathLength={1} d="M6 12C20 4 44 4 60 14" />
      <g className="mark-eye">
        <path className="mark-line" pathLength={1} d="M8 24C20 12 44 12 58 24" />
        <path className="mark-line" pathLength={1} d="M8 24C22 34 42 34 58 24" />
        <circle className="mark-iris" cx="32" cy="23.5" r="6.5" />
        <path className="mark-glint" pathLength={1} d="M28.5 21a4.5 4.5 0 0 1 4-2.6" />
      </g>
      <path className="mark-line mark-tear" pathLength={1} d="M30 31.5L28 44" />
      <path
        className="mark-line mark-tear"
        pathLength={1}
        d="M36 31.5C40 42 50 44 54 38C56 34 51 32 50 36"
      />
    </svg>
  );
}
