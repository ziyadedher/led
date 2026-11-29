"use client";

import { useId, useRef } from "react";

export type SegmentOption<T extends string> = {
  id: T;
  label: string;
  /** Optional tooltip / longer description. */
  blurb?: string;
};

/**
 * Shared "pick one of N" control — a `role="radiogroup"` of pill
 * segments. Roving tabindex; arrows move + select, Home/End jump.
 * Wraps onto multiple lines instead of overflowing on narrow phones.
 */
export function SegmentedToggle<T extends string>({
  options,
  value,
  onChange,
  ariaLabel,
}: {
  options: SegmentOption<T>[];
  value: T;
  onChange: (next: T) => void;
  ariaLabel?: string;
}) {
  const groupId = useId();
  const refs = useRef<(HTMLButtonElement | null)[]>([]);

  const move = (delta: number) => {
    const idx = options.findIndex((o) => o.id === value);
    const start = idx < 0 ? 0 : idx;
    const next = (start + delta + options.length) % options.length;
    onChange(options[next].id);
    refs.current[next]?.focus();
  };

  const jump = (to: 0 | -1) => {
    const next = to === 0 ? 0 : options.length - 1;
    onChange(options[next].id);
    refs.current[next]?.focus();
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    switch (e.key) {
      case "ArrowRight":
      case "ArrowDown":
        e.preventDefault();
        move(1);
        break;
      case "ArrowLeft":
      case "ArrowUp":
        e.preventDefault();
        move(-1);
        break;
      case "Home":
        e.preventDefault();
        jump(0);
        break;
      case "End":
        e.preventDefault();
        jump(-1);
        break;
    }
  };

  return (
    <div
      role="radiogroup"
      aria-label={ariaLabel}
      onKeyDown={onKeyDown}
      className="flex max-w-full flex-wrap items-center gap-1 rounded-(--radius-control) border border-(--color-border) bg-(--color-bg)/60 p-1"
    >
      {options.map((o, i) => {
        const active = o.id === value;
        return (
          <button
            key={o.id}
            ref={(el) => {
              refs.current[i] = el;
            }}
            type="button"
            role="radio"
            aria-checked={active}
            tabIndex={active ? 0 : -1}
            id={`${groupId}-${o.id}`}
            title={o.blurb}
            onClick={() => onChange(o.id)}
            className={[
              // flex-auto: when a long option list wraps, rows fill edge to edge
              // instead of leaving one ragged orphan.
              "min-h-8 flex-auto rounded-[7px] px-3 text-[13px] font-medium transition-colors first-letter:uppercase coarse:min-h-10",
              "focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-(--color-accent)",
              active
                ? "bg-(--color-accent) text-(--color-accent-ink) shadow-[0_0_14px_-4px_var(--color-accent)]"
                : "text-(--color-text-muted) hover:bg-(--color-surface-3) hover:text-(--color-text)",
            ].join(" ")}
          >
            {o.label}
          </button>
        );
      })}
    </div>
  );
}
