import type { ColourMode } from "./graphModel";

export interface LegendItem {
  label: string;
  /** Palette slot, drawn with the `graph-swatch-<slot>` classes. */
  slot: number;
}

interface Props {
  /** How many edges away from the selected node stay fully visible (1 to 3). */
  depth: number;
  onDepth: (depth: number) => void;
  colourBy: ColourMode;
  onColourBy: (mode: ColourMode) => void;
  legend: LegendItem[];
}

/** The small overlay in the bottom-left corner of the graph canvas. */
export function GraphControls({ depth, onDepth, colourBy, onColourBy, legend }: Props) {
  return (
    <div className="graph-controls" role="group" aria-label="Graph controls">
      <div className="graph-controls-row">
        <span className="graph-controls-label">Focus</span>
        <label className="graph-depth">
          <span className="sr-only">Focus depth</span>
          <input
            type="range"
            min={1}
            max={3}
            step={1}
            value={depth}
            aria-label="Focus depth"
            onChange={(event) => onDepth(Number(event.target.value))}
          />
          <span className="graph-depth-value">{depth}</span>
        </label>
      </div>

      <div className="graph-controls-row">
        <span className="graph-controls-label">Colour</span>
        <div className="graph-modes" role="group" aria-label="Colour files by">
          <button className="toggle" aria-pressed={colourBy === "language"} onClick={() => onColourBy("language")}>
            language
          </button>
          <button className="toggle" aria-pressed={colourBy === "folder"} onClick={() => onColourBy("folder")}>
            folder
          </button>
        </div>
      </div>

      {legend.length > 0 && (
        <ul className="graph-legend">
          {legend.map((item) => (
            <li key={`${item.slot}:${item.label}`}>
              <span className={`graph-swatch graph-swatch-${item.slot}`} aria-hidden="true" />
              {item.label}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
