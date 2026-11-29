"use client";

import { useState } from "react";

import { CheckRow } from "@/app/components/CheckRow";
import { Fader } from "@/app/components/Fader";
import { SolidColorPicker } from "@/app/components/SolidColorPicker";
import { SegmentedToggle } from "@/app/components/SegmentedToggle";
import { MicroLabel } from "@/app/components/ui";
import { LED_ORANGE } from "@/utils/color";

export type ColorState =
  | {
      mode: "rgb";
      rgb: { r: number; g: number; b: number };
    }
  | {
      mode: "rainbow";
      perLetter: boolean;
      speed: number;
    };

type RgbState = Extract<ColorState, { mode: "rgb" }>;
type RainbowState = Extract<ColorState, { mode: "rainbow" }>;

const DEFAULT_RGB: RgbState = { mode: "rgb", rgb: LED_ORANGE };
const DEFAULT_RAINBOW: RainbowState = {
  mode: "rainbow",
  perLetter: false,
  speed: 16,
};

export function ColorPicker({
  value,
  onChange,
}: {
  value: ColorState;
  onChange: (c: ColorState) => void;
}) {
  // Remember the last-seen sub-state for each mode so toggling
  // rgb→rainbow→rgb restores the user's color (and the rainbow
  // speed/per-letter) instead of hard-resetting to LED-orange. The
  // stashes are updated through `commit` (an event-handler path), and
  // the incoming `value` seeds whichever mode is currently active.
  const [lastRgb, setLastRgb] = useState<RgbState>(
    value.mode === "rgb" ? value : DEFAULT_RGB,
  );
  const [lastRainbow, setLastRainbow] = useState<RainbowState>(
    value.mode === "rainbow" ? value : DEFAULT_RAINBOW,
  );

  // Forward an edit to the parent and stash it as the last-known
  // sub-state for its mode.
  const commit = (next: ColorState) => {
    if (next.mode === "rgb") setLastRgb(next);
    else setLastRainbow(next);
    onChange(next);
  };

  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between">
        <MicroLabel>color</MicroLabel>
        <SegmentedToggle
          ariaLabel="Color style"
          options={[
            { id: "rgb", label: "Solid" },
            { id: "rainbow", label: "Rainbow" },
          ]}
          value={value.mode}
          onChange={(m) => onChange(m === "rainbow" ? lastRainbow : lastRgb)}
        />
      </div>

      {value.mode === "rgb" ? (
        <SolidColorPicker
          value={value.rgb}
          onChange={(rgb) => commit({ mode: "rgb", rgb })}
        />
      ) : (
        <div className="space-y-3">
          <div
            aria-hidden
            className="h-2 w-full rounded-full"
            style={{
              background:
                "linear-gradient(90deg, var(--color-swatch-rose), var(--color-swatch-amber), var(--color-swatch-sun), var(--color-swatch-lime), var(--color-swatch-cyan), var(--color-swatch-azure), var(--color-swatch-violet), var(--color-swatch-rose))",
            }}
          />
          <Fader
            label="speed"
            value={value.speed}
            min={1}
            max={50}
            step={1}
            onChange={(speed) => commit({ ...value, speed })}
            format={(v) => String(v).padStart(2, "0")}
            endpoints={["slow", "fast"]}
            ariaLabel="Rainbow speed"
          />
          <CheckRow
            sigil={false}
            label="Per-letter phase"
            checked={value.perLetter}
            onChange={(perLetter) => commit({ ...value, perLetter })}
          />
        </div>
      )}
    </div>
  );
}
