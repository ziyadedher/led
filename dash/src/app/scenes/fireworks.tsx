"use client";

import {
  clampNum,
  DEFAULT_FIREWORKS_CONFIG,
  defaultFireworksConfig,
  FIREWORKS_PALETTES,
  FIREWORKS_SHAPES,
  oneOf,
  type FireworksPalette,
  type FireworksSceneConfig,
  type FireworksShape,
} from "./types";

import { CheckRow } from "@/app/components/CheckRow";
import { ComposerShell } from "@/app/components/ComposerShell";
import { ControlRow } from "@/app/components/ControlRow";
import { Fader } from "@/app/components/Fader";
import { SegmentedToggle } from "@/app/components/SegmentedToggle";
import { useComposerConfig } from "@/utils/useComposerConfig";

const PALETTE_OPTIONS: { id: FireworksPalette; label: string }[] = FIREWORKS_PALETTES.map((p) => ({
  id: p,
  label: p.toLowerCase(),
}));
const SHAPE_OPTIONS: { id: FireworksShape; label: string }[] = FIREWORKS_SHAPES.map((s) => ({
  id: s,
  label: s === "Mix" ? "mix" : s.toLowerCase(),
}));
const FINALE_PRESETS = [0, 5, 10, 30];

/** Read a stored mode_config jsonb back into a typed config (ranges mirror Rust). */
export function parseFireworksConfig(raw: unknown): FireworksSceneConfig {
  if (!raw || typeof raw !== "object") return defaultFireworksConfig();
  const obj = raw as Record<string, unknown>;
  const d = DEFAULT_FIREWORKS_CONFIG;
  return {
    density: clampNum(obj.density, 0.25, 3, d.density),
    palette: oneOf(obj.palette, FIREWORKS_PALETTES, d.palette),
    shape: oneOf(obj.shape, FIREWORKS_SHAPES, d.shape),
    finale_minutes: clampNum(obj.finale_minutes, 0, 120, d.finale_minutes, true),
    ground: typeof obj.ground === "boolean" ? obj.ground : d.ground,
  };
}

export function FireworksComposer({
  panelId,
  config,
}: {
  panelId: string;
  config: FireworksSceneConfig;
}) {
  const [draft, update] = useComposerConfig<FireworksSceneConfig>(panelId, "fireworks", config);
  return (
    <ComposerShell
      title="fireworks"
      status={draft.finale_minutes > 0 ? `finale every ${draft.finale_minutes} min` : "no finale"}
      ariaLabel="Fireworks configuration"
    >
      <ControlRow label="burst">
        <SegmentedToggle
          ariaLabel="Burst shape"
          options={SHAPE_OPTIONS}
          value={draft.shape}
          onChange={(shape) => update({ ...draft, shape })}
        />
      </ControlRow>

      <ControlRow label="palette">
        <SegmentedToggle
          ariaLabel="Fireworks palette"
          options={PALETTE_OPTIONS}
          value={draft.palette}
          onChange={(palette) => update({ ...draft, palette })}
        />
      </ControlRow>

      <div className="border-t border-(--color-hairline)" />

      <Fader
        label="density"
        value={draft.density}
        min={0.25}
        max={3}
        step={0.05}
        onChange={(density) => update({ ...draft, density })}
        format={(v) => `${v.toFixed(2)}x`}
        endpoints={["sparse", "barrage"]}
        ariaLabel="Launch density"
      />

      <Fader
        label="finale every"
        value={draft.finale_minutes}
        min={0}
        max={120}
        step={1}
        onChange={(v) => update({ ...draft, finale_minutes: Math.round(v) })}
        format={(v) => (Math.round(v) === 0 ? "never" : `${Math.round(v)} min`)}
        presets={FINALE_PRESETS}
        presetLabel={(v) => (v === 0 ? "off" : `${v}m`)}
        ariaLabel="Minutes between finales"
      />

      <CheckRow
        label="hills"
        hint="a dark skyline silhouette along the bottom"
        checked={draft.ground}
        onChange={(ground) => update({ ...draft, ground })}
      />
    </ComposerShell>
  );
}
