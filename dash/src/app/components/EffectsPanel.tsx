"use client";

import { MicroLabel } from "@/app/components/ui";

/** Single source of truth: at/above this length the marquee is
 * auto-enabled (a static message this long won't fit the panel).
 * page.tsx imports this so the force-enable threshold can't drift. */
export const FORCE_ENABLE_MARQUEE_LENGTH = 12;
const MAX_SPEED = 50;

export type EffectsState = {
  marqueeSpeed: number;
};

export function EffectsPanel({
  value,
  onChange,
  messageLength,
  autoForcedSpeed = 10,
}: {
  value: EffectsState;
  onChange: (e: EffectsState) => void;
  messageLength: number;
  /** Speed the page substitutes on the wire when the marquee is
   * auto-forced but the stored speed is still 0. Must match the
   * page's AUTO_FORCED_DEFAULT so the readout shows what transmits. */
  autoForcedSpeed?: number;
}) {
  const isForced = messageLength >= FORCE_ENABLE_MARQUEE_LENGTH;
  const min = isForced ? 1 : 0;
  // Forced + stored 0 means the page transmits `autoForcedSpeed`, so
  // that's what we display.
  const displayValue = isForced
    ? value.marqueeSpeed === 0
      ? autoForcedSpeed
      : Math.max(value.marqueeSpeed, min)
    : value.marqueeSpeed;
  const pct = ((displayValue - min) / (MAX_SPEED - min)) * 100;
  const readout = displayValue === 0 ? "Off" : `${displayValue}`;

  return (
    <div className="space-y-1.5">
      <div className="flex items-baseline justify-between gap-3">
        <MicroLabel>Scroll speed</MicroLabel>
        <span className="font-mono text-[13px] font-medium tabular-nums text-(--color-text)">
          {readout}
        </span>
      </div>
      <div className="flex items-center gap-3">
        <span className="w-12 shrink-0 text-[12px] text-(--color-text-faint)">
          {isForced ? "Slow" : "Off"}
        </span>
        <input
          type="range"
          min={min}
          max={MAX_SPEED}
          value={displayValue}
          onChange={(e) => onChange({ marqueeSpeed: Number(e.target.value) })}
          className="fader min-w-0 flex-1"
          style={
            { ["--fader-pos" as string]: `${pct}%` } as React.CSSProperties
          }
          aria-label="Scroll speed"
          aria-valuetext={readout}
        />
        <span className="w-12 shrink-0 text-right text-[12px] text-(--color-text-faint)">
          Fast
        </span>
      </div>
      {isForced ? (
        <p className="text-[12px] text-(--color-amber-text)">
          Long messages always scroll so they fit the panel.
        </p>
      ) : null}
    </div>
  );
}
