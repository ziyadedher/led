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
          <span className="text-[12px] text-(--color-text-faint) first-letter:uppercase">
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
      className={`group relative inline-flex h-9 w-12 shrink-0 items-center justify-center rounded-full coarse:h-11 ${FOCUS_RING}`}
    >
      <span
        aria-hidden
        className={[
          "relative inline-flex h-6 w-11 items-center rounded-full border transition-colors",
          checked
            ? "border-(--color-accent) bg-(--color-accent)/25"
            : "border-(--color-border-strong) bg-(--color-surface-3)",
        ].join(" ")}
      >
        <span
          className={[
            "inline-block h-[18px] w-[18px] rounded-full transition-transform duration-150",
            checked
              ? "translate-x-[22px] bg-(--color-accent) shadow-[0_0_8px_var(--color-accent)]"
              : "translate-x-[3px] bg-(--color-text-dim)",
          ].join(" ")}
        />
      </span>
    </Switch>
  );
}
