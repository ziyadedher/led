"use client";

import { TimezoneSelect } from "./clock";
import {
  clampNum,
  DEFAULT_TETRIS_CONFIG,
  defaultTetrisConfig,
  oneOf,
  parseTimezone,
  TETRIS_PALETTES,
  type TetrisPalette,
  type TetrisScene,
  type TetrisSceneConfig,
} from "./types";

import { CheckRow } from "@/app/components/CheckRow";
import { ComposerShell } from "@/app/components/ComposerShell";
import { ControlRow } from "@/app/components/ControlRow";
import { Fader } from "@/app/components/Fader";
import { SegmentedToggle } from "@/app/components/SegmentedToggle";
import { SolidColorPicker } from "@/app/components/SolidColorPicker";
import { parseRgb } from "@/utils/color";
import { sampleLocalTime } from "@/utils/localTime";
import { useComposerConfig } from "@/utils/useComposerConfig";

const SPEED_PRESETS = [0.5, 1, 2];

const PALETTE_OPTIONS: { id: TetrisPalette; label: string }[] = TETRIS_PALETTES.map((p) => ({
  id: p,
  label: p.toLowerCase(),
}));

/** Read a stored mode_config jsonb back into a typed config (ranges mirror Rust). */
export function parseTetrisConfig(raw: unknown): TetrisSceneConfig {
  if (!raw || typeof raw !== "object") return defaultTetrisConfig();
  const obj = raw as Record<string, unknown>;
  const d = DEFAULT_TETRIS_CONFIG;
  return {
    palette: oneOf(obj.palette, TETRIS_PALETTES, d.palette),
    color: parseRgb(obj.color, d.color),
    cell: clampNum(obj.cell, 2, 3, d.cell, true),
    format: oneOf(obj.format, ["H24", "H12"] as const, d.format),
    speed: clampNum(obj.speed, 0.25, 4, d.speed),
    seconds_bar: typeof obj.seconds_bar === "boolean" ? obj.seconds_bar : d.seconds_bar,
    timezone: parseTimezone(obj.timezone),
  };
}

/**
 * Render frame: config + local wall-clock time in the panel's zone.
 * The preview re-injects `now` every animation frame (setLocalTime),
 * so the drop animates smoothly between these 1 Hz rebuilds.
 */
export function tetrisSceneFromConfig(config: TetrisSceneConfig): TetrisScene {
  return { ...config, now: sampleLocalTime(config.timezone) };
}

export function TetrisComposer({ panelId, config }: { panelId: string; config: TetrisSceneConfig }) {
  const [draft, update] = useComposerConfig<TetrisSceneConfig>(panelId, "tetris", config);
  return (
    <ComposerShell
      title="tetris"
      status={draft.timezone ?? "local time"}
      ariaLabel="Tetris clock configuration"
    >
      <ControlRow label="format">
        <SegmentedToggle<"H24" | "H12">
          ariaLabel="Time format"
          options={[
            { id: "H24", label: "24h" },
            { id: "H12", label: "12h" },
          ]}
          value={draft.format}
          onChange={(format) => update({ ...draft, format })}
        />
      </ControlRow>

      <ControlRow label="palette">
        <SegmentedToggle
          ariaLabel="Block palette"
          options={PALETTE_OPTIONS}
          value={draft.palette}
          onChange={(palette) => update({ ...draft, palette })}
        />
      </ControlRow>

      <ControlRow label="block size" hint="large fills the width">
        <SegmentedToggle<"2" | "3">
          ariaLabel="Block size"
          options={[
            { id: "2", label: "small" },
            { id: "3", label: "large" },
          ]}
          value={draft.cell === 2 ? "2" : "3"}
          onChange={(v) => update({ ...draft, cell: Number(v) })}
        />
      </ControlRow>

      <Fader
        label="drop speed"
        value={draft.speed}
        min={0.25}
        max={4}
        step={0.05}
        onChange={(speed) => update({ ...draft, speed })}
        format={(v) => `${v.toFixed(2)}x`}
        endpoints={["leisurely", "hard drop"]}
        presets={SPEED_PRESETS}
        presetLabel={(v) => `${v}x`}
        ariaLabel="Drop speed"
      />

      <CheckRow
        label="seconds bar"
        hint="a thin bar fills across each minute"
        checked={draft.seconds_bar}
        onChange={(seconds_bar) => update({ ...draft, seconds_bar })}
      />

      <ControlRow label="timezone">
        <TimezoneSelect value={draft.timezone} onChange={(timezone) => update({ ...draft, timezone })} />
      </ControlRow>

      {draft.palette === "Mono" ? (
        <SolidColorPicker value={draft.color} onChange={(color) => update({ ...draft, color })} />
      ) : null}

      <p className="text-[12.5px] text-(--color-text-faint)">
        Changed digits rebuild every minute; the whole board clears on the hour.
      </p>
    </ComposerShell>
  );
}
