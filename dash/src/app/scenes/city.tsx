"use client";

import { TimezoneSelect } from "./clock";
import {
  CITY_THEMES,
  clampNum,
  DEFAULT_CITY_CONFIG,
  defaultCityConfig,
  oneOf,
  parseTimezone,
  type CityScene,
  type CitySceneConfig,
  type CityTheme,
} from "./types";

import { CheckRow } from "@/app/components/CheckRow";
import { ComposerShell } from "@/app/components/ComposerShell";
import { ControlRow } from "@/app/components/ControlRow";
import { SegmentedToggle } from "@/app/components/SegmentedToggle";
import { FOCUS_RING, MicroLabel } from "@/app/components/ui";
import { sampleLocalTime } from "@/utils/localTime";
import { useComposerConfig } from "@/utils/useComposerConfig";

const THEME_OPTIONS: { id: CityTheme; label: string }[] = CITY_THEMES.map((t) => ({
  id: t,
  label: t.toLowerCase(),
}));
const U32_MAX = 0xffff_ffff;

/** Read a stored mode_config jsonb back into a typed config (ranges mirror Rust). */
export function parseCityConfig(raw: unknown): CitySceneConfig {
  if (!raw || typeof raw !== "object") return defaultCityConfig();
  const obj = raw as Record<string, unknown>;
  const d = DEFAULT_CITY_CONFIG;
  return {
    seed: clampNum(obj.seed, 0, U32_MAX, d.seed, true),
    theme: oneOf(obj.theme, CITY_THEMES, d.theme),
    traffic: typeof obj.traffic === "boolean" ? obj.traffic : d.traffic,
    timelapse: typeof obj.timelapse === "boolean" ? obj.timelapse : d.timelapse,
    timezone: parseTimezone(obj.timezone),
  };
}

/** Render frame: config + local wall-clock time (drives windows, sky, traffic). */
export function citySceneFromConfig(config: CitySceneConfig): CityScene {
  return { ...config, now: sampleLocalTime(config.timezone) };
}

export function CityComposer({ panelId, config }: { panelId: string; config: CitySceneConfig }) {
  const [draft, update] = useComposerConfig<CitySceneConfig>(panelId, "city", config);
  return (
    <ComposerShell
      title="city"
      status={draft.timelapse ? "timelapse · a day every 4 min" : (draft.timezone ?? "local time")}
      ariaLabel="Night city configuration"
    >
      <ControlRow label="theme">
        <SegmentedToggle
          ariaLabel="City theme"
          options={THEME_OPTIONS}
          value={draft.theme}
          onChange={(theme) => update({ ...draft, theme })}
        />
      </ControlRow>

      <div>
        <MicroLabel as="div" className="mb-2">
          skyline
        </MicroLabel>
        <div className="flex items-center gap-2">
          <input
            type="number"
            inputMode="numeric"
            min={0}
            max={U32_MAX}
            step={1}
            aria-label="Skyline seed"
            value={draft.seed}
            onChange={(e) => {
              const n = Number(e.target.value);
              if (!Number.isFinite(n)) return;
              update({ ...draft, seed: clampNum(n, 0, U32_MAX, draft.seed, true) });
            }}
            className={`h-10 w-36 rounded-(--radius-control) border border-(--color-border) bg-(--color-bg)/60 px-3 font-mono text-[16px] sm:text-[14px] text-(--color-text) coarse:h-11 ${FOCUS_RING}`}
          />
          <button
            type="button"
            onClick={() => update({ ...draft, seed: Math.floor(Math.random() * 100_000) })}
            className={`h-10 rounded-(--radius-control) border border-(--color-border) px-3 text-[13px] font-medium text-(--color-text-muted) hover:bg-(--color-surface-3) hover:text-(--color-text) coarse:h-11 ${FOCUS_RING}`}
          >
            New skyline
          </button>
        </div>
      </div>

      <div className="border-t border-(--color-hairline)" />

      <CheckRow
        label="traffic"
        hint="cars follow the rush hours"
        checked={draft.traffic}
        onChange={(traffic) => update({ ...draft, traffic })}
      />

      <CheckRow
        label="timelapse"
        hint="ignore the clock and run a whole day every 4 minutes"
        checked={draft.timelapse}
        onChange={(timelapse) => update({ ...draft, timelapse })}
      />

      {draft.timelapse ? null : (
        <ControlRow label="timezone">
          <TimezoneSelect
            value={draft.timezone}
            onChange={(timezone) => update({ ...draft, timezone })}
          />
        </ControlRow>
      )}
    </ComposerShell>
  );
}
