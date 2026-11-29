"use client";

import {
  clampNum,
  DEFAULT_SORT_CONFIG,
  defaultSortConfig,
  oneOf,
  SORT_ALGORITHMS,
  SORT_PALETTES,
  SORT_STYLES,
  type SortAlgorithm,
  type SortPalette,
  type SortSceneConfig,
  type SortStyle,
} from "./types";

import { CheckRow } from "@/app/components/CheckRow";
import { ComposerShell } from "@/app/components/ComposerShell";
import { ControlRow } from "@/app/components/ControlRow";
import { Fader } from "@/app/components/Fader";
import { SegmentedToggle } from "@/app/components/SegmentedToggle";
import { FOCUS_RING, MicroLabel } from "@/app/components/ui";
import { useRovingRadio } from "@/app/components/useRovingRadio";
import { useComposerConfig } from "@/utils/useComposerConfig";

const ALGORITHM_LABELS: Record<SortAlgorithm, string> = {
  Cycle: "all ten",
  Bubble: "bubble",
  Cocktail: "cocktail",
  Insertion: "insertion",
  Selection: "selection",
  Shell: "shell",
  Comb: "comb",
  Quick: "quick",
  Heap: "heap",
  Merge: "merge",
  Radix: "radix",
};
const STYLE_OPTIONS: { id: SortStyle; label: string }[] = SORT_STYLES.map((s) => ({
  id: s,
  label: s === "Wheel" ? "colour wheel" : s.toLowerCase(),
}));
const PALETTE_OPTIONS: { id: SortPalette; label: string }[] = SORT_PALETTES.map((p) => ({
  id: p,
  label: p.toLowerCase(),
}));
const SPEED_PRESETS = [0.5, 1, 2];

/** Read a stored mode_config jsonb back into a typed config (ranges mirror Rust). */
export function parseSortConfig(raw: unknown): SortSceneConfig {
  if (!raw || typeof raw !== "object") return defaultSortConfig();
  const obj = raw as Record<string, unknown>;
  const d = DEFAULT_SORT_CONFIG;
  return {
    algorithm: oneOf(obj.algorithm, SORT_ALGORITHMS, d.algorithm),
    style: oneOf(obj.style, SORT_STYLES, d.style),
    palette: oneOf(obj.palette, SORT_PALETTES, d.palette),
    speed: clampNum(obj.speed, 0.25, 4, d.speed),
    labels: typeof obj.labels === "boolean" ? obj.labels : d.labels,
  };
}

export function SortComposer({ panelId, config }: { panelId: string; config: SortSceneConfig }) {
  const [draft, update] = useComposerConfig<SortSceneConfig>(panelId, "sort", config);
  const algoRadio = useRovingRadio(SORT_ALGORITHMS, draft.algorithm, (algorithm) =>
    update({ ...draft, algorithm }),
  );
  return (
    <ComposerShell
      title="sort"
      status={draft.algorithm === "Cycle" ? "cycling algorithms" : `${ALGORITHM_LABELS[draft.algorithm]} sort`}
      ariaLabel="Sorting configuration"
    >
      <div>
        <MicroLabel as="div" className="mb-3">
          algorithm
        </MicroLabel>
        <div
          role="radiogroup"
          aria-label="Sorting algorithm"
          onKeyDown={algoRadio.onKeyDown}
          className="grid grid-cols-3 gap-px overflow-hidden rounded-(--radius-control) border border-(--color-border) bg-(--color-border) sm:grid-cols-4"
        >
          {SORT_ALGORITHMS.map((a, i) => {
            const active = a === draft.algorithm;
            return (
              <button
                key={a}
                {...algoRadio.itemProps(a, i)}
                className={[
                  "min-h-10 truncate px-2 py-2 text-center text-[13px] transition-colors first-letter:uppercase coarse:min-h-11",
                  FOCUS_RING,
                  "focus-visible:ring-inset",
                  active
                    ? "bg-(--color-accent)/12 text-(--color-accent)"
                    : "bg-(--color-surface)/70 text-(--color-text-muted) hover:bg-(--color-surface-2) hover:text-(--color-text)",
                ].join(" ")}
              >
                {ALGORITHM_LABELS[a]}
              </button>
            );
          })}
        </div>
        <p className="mt-2 text-[12px] text-(--color-text-faint)">
          Picking one restarts the show.
        </p>
      </div>

      <ControlRow label="style">
        <SegmentedToggle
          ariaLabel="Drawing style"
          options={STYLE_OPTIONS}
          value={draft.style}
          onChange={(style) => update({ ...draft, style })}
        />
      </ControlRow>

      <ControlRow label="palette">
        <SegmentedToggle
          ariaLabel="Sort palette"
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
        endpoints={["step by step", "blur"]}
        presets={SPEED_PRESETS}
        presetLabel={(v) => `${v}x`}
        ariaLabel="Sorting speed"
      />

      <CheckRow
        label="labels"
        hint="show each algorithm's name as it starts"
        checked={draft.labels}
        onChange={(labels) => update({ ...draft, labels })}
      />
    </ComposerShell>
  );
}
