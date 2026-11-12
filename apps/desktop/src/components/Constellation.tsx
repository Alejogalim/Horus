/**
 * Backdrop for the unlock screen: a small linked graph, the shape the
 * workspace itself takes once projects and pages are connected. Purely
 * decorative; lines draw in once and nodes glow slowly.
 */
const NODES: readonly (readonly [x: number, y: number, r: number, hue: number])[] = [
  [120, 140, 5, 2],
  [290, 90, 3, 5],
  [250, 300, 7, 1],
  [90, 470, 4, 4],
  [330, 560, 5, 3],
  [180, 690, 3, 2],
  [900, 110, 6, 4],
  [1080, 210, 4, 1],
  [960, 330, 3, 2],
  [1110, 480, 7, 5],
  [880, 610, 4, 6],
  [1040, 700, 3, 3],
];

const EDGES: readonly (readonly [from: number, to: number])[] = [
  [0, 1],
  [0, 2],
  [1, 2],
  [2, 3],
  [2, 4],
  [3, 4],
  [4, 5],
  [6, 7],
  [6, 8],
  [7, 8],
  [8, 9],
  [9, 10],
  [10, 11],
  [9, 11],
];

export function Constellation() {
  return (
    <svg
      className="constellation"
      viewBox="0 0 1200 800"
      preserveAspectRatio="xMidYMid slice"
      aria-hidden="true"
    >
      {EDGES.map(([from, to]) => {
        const a = NODES[from];
        const b = NODES[to];
        if (!a || !b) return null;
        return (
          <line
            key={`${from}-${to}`}
            className="constellation-edge"
            pathLength={1}
            x1={a[0]}
            y1={a[1]}
            x2={b[0]}
            y2={b[1]}
          />
        );
      })}
      {NODES.map(([x, y, r, hue]) => (
        <circle key={`${x}-${y}`} className="constellation-node" data-hue={hue} cx={x} cy={y} r={r} />
      ))}
    </svg>
  );
}
