"use client";

import { MicroLabel } from "./ui";

/**
 * Labeled control row: label (plus optional hint) on the left, the
 * control on the right. Wraps under the label on narrow screens so a
 * wide segmented control never forces horizontal overflow at 360px.
 */
export function ControlRow({
  label,
  hint,
  children,
}: {
  label: string;
  hint?: string;
  children: React.ReactNode;
}) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
      <span className="flex min-w-0 flex-col gap-0.5">
        <MicroLabel>{label}</MicroLabel>
        {hint ? (
          <span className="text-[12px] text-(--color-text-faint) first-letter:uppercase">
            {hint}
          </span>
        ) : null}
      </span>
      <div className="flex max-w-full min-w-0 items-center">{children}</div>
    </div>
  );
}
