"use client";

import {
  clampNum,
  DEFAULT_MAZE_CONFIG,
  defaultMazeConfig,
  MAZE_ALGORITHMS,
  MAZE_PALETTES,
  MAZE_SOLVERS,
  oneOf,
  type MazeAlgorithm,
  type MazePalette,
  type MazeSceneConfig,
  type MazeSolver,
} from "./types";

import { ComposerShell } from "@/app/components/ComposerShell";
import { ControlRow } from "@/app/components/ControlRow";
import { Fader } from "@/app/components/Fader";
import { SegmentedToggle } from "@/app/components/SegmentedToggle";
import { useComposerConfig } from "@/utils/useComposerConfig";

const ALGORITHM_OPTIONS: { id: MazeAlgorithm; label: string; blurb: string }[] = [
  { id: "Cycle", label: "cycle", blurb: "Take turns with all three carvers" },
  { id: "Backtracker", label: "backtracker", blurb: "Long winding corridors" },
  { id: "Prim", label: "prim", blurb: "Grows outward like a crystal" },
  { id: "Kruskal", label: "kruskal", blurb: "Islands of passage that join up" },
];
const SOLVER_OPTIONS: { id: MazeSolver; label: string; blurb: string }[] = [
  { id: "Flood", label: "flood", blurb: "Breadth-first wave from the entrance" },
  { id: "Mouse", label: "mouse", blurb: "A wall-following mouse feels its way" },
];
const PALETTE_OPTIONS: { id: MazePalette; label: string }[] = MAZE_PALETTES.map((p) => ({
  id: p,
  label: p.toLowerCase(),
}));
const SPEED_PRESETS = [0.5, 1, 2];

/** Read a stored mode_config jsonb back into a typed config (ranges mirror Rust). */
export function parseMazeConfig(raw: unknown): MazeSceneConfig {
  if (!raw || typeof raw !== "object") return defaultMazeConfig();
  const obj = raw as Record<string, unknown>;
  const d = DEFAULT_MAZE_CONFIG;
  return {
    algorithm: oneOf(obj.algorithm, MAZE_ALGORITHMS, d.algorithm),
    solver: oneOf(obj.solver, MAZE_SOLVERS, d.solver),
    palette: oneOf(obj.palette, MAZE_PALETTES, d.palette),
    speed: clampNum(obj.speed, 0.25, 4, d.speed),
  };
}

export function MazeComposer({ panelId, config }: { panelId: string; config: MazeSceneConfig }) {
  const [draft, update] = useComposerConfig<MazeSceneConfig>(panelId, "maze", config);
  return (
    <ComposerShell title="maze" status="living simulation" ariaLabel="Maze configuration">
      <ControlRow label="carver" hint="changing it starts a new maze">
        <SegmentedToggle
          ariaLabel="Maze carving algorithm"
          options={ALGORITHM_OPTIONS}
          value={draft.algorithm}
          onChange={(algorithm) => update({ ...draft, algorithm })}
        />
      </ControlRow>

      <ControlRow label="solver">
        <SegmentedToggle
          ariaLabel="Maze solver"
          options={SOLVER_OPTIONS}
          value={draft.solver}
          onChange={(solver) => update({ ...draft, solver })}
        />
      </ControlRow>

      <ControlRow label="palette">
        <SegmentedToggle
          ariaLabel="Maze palette"
          options={PALETTE_OPTIONS}
          value={draft.palette}
          onChange={(palette) => update({ ...draft, palette })}
        />
      </ControlRow>

      <div className="border-t border-(--color-hairline)" />

      <Fader
        label="speed"
        value={draft.speed}
        min={0.25}
        max={4}
        step={0.05}
        onChange={(speed) => update({ ...draft, speed })}
        format={(v) => `${v.toFixed(2)}x`}
        endpoints={["stroll", "sprint"]}
        presets={SPEED_PRESETS}
        presetLabel={(v) => `${v}x`}
        ariaLabel="Maze speed"
      />
    </ComposerShell>
  );
}
