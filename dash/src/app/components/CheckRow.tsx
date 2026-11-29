"use client";

import { Switch } from "@headlessui/react";

import { FOCUS_RING, MicroLabel } from "./ui";

/**
 * Labeled on/off switch row — a hardware-style toggle with a 44px
 * touch target. (Formerly a tiny checkbox.)
 */
export function CheckRow({
  label,
  hint,
  checked,
  onChange,
}: {
  label: string;
  hint?: string;
  checked: boolean;
  onChange: (next: boolean) => void;
  /** Accepted for compatibility; ignored. */
  sigil?: boolean;
}) {
  return (
    <div className="flex items-center justify-between gap-3">
      <span className="flex min-w-0 flex-col gap-0.5">
        <MicroLabel>{label}</MicroLabel>
        {hint ? (
          <span className="text-[13px] text-(--color-text-faint) first-letter:uppercase">
            {hint}
          </span>
        ) : null}
      </span>
      <Toggle checked={checked} onChange={onChange} label={label} />
    </div>
  );
}

/** Bare switch, for inline use. */
export function Toggle({
  checked,
  onChange,
  label,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
}) {
  return (
    <Switch
      checked={checked}
      onChange={onChange}
      aria-label={label}
      className={`group relative inline-flex h-9 w-[56px] shrink-0 items-center justify-center rounded-full coarse:h-11 ${FOCUS_RING}`}
    >
      <span
        aria-hidden
        className={[
          // Pocket Glow jelly switch: the knob springs across a candy track.
          "relative inline-flex h-8 w-[52px] items-center rounded-full border-2 transition-colors",
          checked
            ? "border-(--color-accent-deep) bg-(--color-accent)"
            : "border-(--color-border-strong) bg-(--color-surface-2)",
        ].join(" ")}
      >
        <span
          className={[
            "inline-block h-[22px] w-[22px] rounded-full bg-(--color-surface) transition-transform duration-200 ease-[cubic-bezier(0.34,1.56,0.64,1)] motion-reduce:transition-none",
            checked
              ? "translate-x-[23px] shadow-[0_2px_0_0_var(--color-accent-deep)]"
              : "translate-x-[3px] shadow-[0_2px_0_0_var(--color-border-strong)]",
          ].join(" ")}
        />
      </span>
    </Switch>
  );
}
