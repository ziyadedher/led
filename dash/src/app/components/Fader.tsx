"use client";

import { FOCUS_RING, MicroLabel } from "./ui";

/**
 * Shared labeled slider. The native `<input type=range>` carries the
 * keyboard model; `.fader` (globals.css) draws the track/thumb and
 * grows the hit area on touch. `presets` renders snap chips.
 */
export function Fader({
  label,
  value,
  min,
  max,
  step = 0.01,
  onChange,
  format = (v) => v.toFixed(2),
  endpoints,
  presets,
  presetLabel = (v) => `${v}`,
  ariaLabel,
  disabled,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  onChange: (next: number) => void;
  format?: (v: number) => string;
  endpoints?: [string, string];
  presets?: number[];
  presetLabel?: (v: number) => string;
  ariaLabel?: string;
  disabled?: boolean;
}) {
  const pct = max > min ? ((value - min) / (max - min)) * 100 : 0;

  return (
    <div className="space-y-1.5">
      <div className="flex items-baseline justify-between gap-3">
        <MicroLabel>{label}</MicroLabel>
        <span className="font-mono text-[13px] font-medium tabular-nums text-(--color-text)">
          {format(value)}
        </span>
      </div>

      {/* Endpoint words sit under the track, so long ones ("hyperspace",
          "murmuration") never squeeze the slider or overflow the card. */}
      <div>
        <input
          type="range"
          min={min}
          max={max}
          step={step}
          value={value}
          disabled={disabled}
          onChange={(e) => onChange(Number(e.target.value))}
          className="fader w-full"
          style={{ ["--fader-pos" as string]: `${pct}%` } as React.CSSProperties}
          aria-label={ariaLabel ?? label}
          aria-valuetext={format(value)}
        />
        {endpoints ? (
          <div aria-hidden className="mt-0.5 flex justify-between gap-3 text-[12px] text-(--color-text-faint)">
            <span className="truncate">{capitalize(endpoints[0])}</span>
            <span className="truncate text-right">{capitalize(endpoints[1])}</span>
          </div>
        ) : null}
      </div>

      {presets && presets.length > 0 ? (
        <div className="flex flex-wrap items-center gap-1.5">
          {presets.map((p) => {
            const active = Math.abs(value - p) < 0.01;
            return (
              <button
                key={p}
                type="button"
                disabled={disabled}
                aria-pressed={active}
                onClick={() => onChange(p)}
                className={[
                  "min-h-8 min-w-11 rounded-full border px-3 font-mono text-[12px] tabular-nums transition-colors coarse:min-h-10",
                  FOCUS_RING,
                  active
                    ? "border-(--color-accent) bg-(--color-accent)/15 text-(--color-accent)"
                    : "border-(--color-border) text-(--color-text-muted) hover:border-(--color-border-strong) hover:text-(--color-text)",
                ].join(" ")}
              >
                {presetLabel(p)}
              </button>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}

const capitalize = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
