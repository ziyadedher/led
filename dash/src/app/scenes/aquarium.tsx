"use client";

import { TimezoneSelect } from "./clock";
import {
  AQUARIUM_THEMES,
  clampNum,
  DEFAULT_AQUARIUM_CONFIG,
  defaultAquariumConfig,
  oneOf,
  parseTimezone,
  type AquariumScene,
  type AquariumSceneConfig,
  type AquariumTheme,
} from "./types";

import { CheckRow } from "@/app/components/CheckRow";
import { ComposerShell } from "@/app/components/ComposerShell";
import { ControlRow } from "@/app/components/ControlRow";
import { Fader } from "@/app/components/Fader";
import { SegmentedToggle } from "@/app/components/SegmentedToggle";
import { sampleLocalTime } from "@/utils/localTime";
import { useComposerConfig } from "@/utils/useComposerConfig";

const THEME_OPTIONS: { id: AquariumTheme; label: string; blurb: string }[] = [
  { id: "Reef", label: "reef", blurb: "Bright coral and tropical fish" },
  { id: "Lagoon", label: "lagoon", blurb: "Shallow, sandy and turquoise" },
  { id: "Deep", label: "deep", blurb: "Dark water, jellyfish and glowing lures" },
];
const SPEED_PRESETS = [0.5, 1, 2];

/** Read a stored mode_config jsonb back into a typed config (ranges mirror Rust). */
export function parseAquariumConfig(raw: unknown): AquariumSceneConfig {
  if (!raw || typeof raw !== "object") return defaultAquariumConfig();
  const obj = raw as Record<string, unknown>;
  const d = DEFAULT_AQUARIUM_CONFIG;
  return {
    theme: oneOf(obj.theme, AQUARIUM_THEMES, d.theme),
    fish: clampNum(obj.fish, 0, 12, d.fish, true),
    speed: clampNum(obj.speed, 0.25, 3, d.speed),
    follow_daylight:
      typeof obj.follow_daylight === "boolean" ? obj.follow_daylight : d.follow_daylight,
    bubbles: typeof obj.bubbles === "boolean" ? obj.bubbles : d.bubbles,
    timezone: parseTimezone(obj.timezone),
  };
}

/** Render frame: config + local wall-clock time (drives the lighting). */
export function aquariumSceneFromConfig(config: AquariumSceneConfig): AquariumScene {
  return { ...config, now: sampleLocalTime(config.timezone) };
}

export function AquariumComposer({
  panelId,
  config,
}: {
  panelId: string;
  config: AquariumSceneConfig;
}) {
  const [draft, update] = useComposerConfig<AquariumSceneConfig>(panelId, "aquarium", config);
  return (
    <ComposerShell
      title="aquarium"
      status={draft.follow_daylight ? (draft.timezone ?? "local daylight") : "always daytime"}
      ariaLabel="Aquarium configuration"
    >
      <ControlRow label="theme">
        <SegmentedToggle
          ariaLabel="Tank theme"
          options={THEME_OPTIONS}
          value={draft.theme}
          onChange={(theme) => update({ ...draft, theme })}
        />
      </ControlRow>

      <Fader
        label="fish"
        value={draft.fish}
        min={0}
        max={12}
        step={1}
        onChange={(v) => update({ ...draft, fish: Math.round(v) })}
        format={(v) => `${Math.round(v)}`}
        endpoints={["empty", "school"]}
        ariaLabel="Number of fish"
      />

      <Fader
        label="speed"
        value={draft.speed}
        min={0.25}
        max={3}
        step={0.05}
        onChange={(speed) => update({ ...draft, speed })}
        format={(v) => `${v.toFixed(2)}x`}
        endpoints={["drift", "darting"]}
        presets={SPEED_PRESETS}
        presetLabel={(v) => `${v}x`}
        ariaLabel="Swim speed"
      />

      <div className="border-t border-(--color-hairline)" />

      <CheckRow
        label="follow daylight"
        hint="dawn, golden hour and a moonlit night"
        checked={draft.follow_daylight}
        onChange={(follow_daylight) => update({ ...draft, follow_daylight })}
      />

      <CheckRow
        label="bubbles"
        checked={draft.bubbles}
        onChange={(bubbles) => update({ ...draft, bubbles })}
      />

      {draft.follow_daylight ? (
        <ControlRow label="timezone">
          <TimezoneSelect
            value={draft.timezone}
            onChange={(timezone) => update({ ...draft, timezone })}
          />
        </ControlRow>
      ) : null}
    </ComposerShell>
  );
}
