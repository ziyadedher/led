"use client";

import { FOCUS_RING, Spinner } from "./ui";

/**
 * The one primary action per context (Send, Apply crop, Retry). A lit
 * key: solid LED orange with dark ink. `glyph` is kept for
 * compatibility and rendered as a small leading mark.
 */
export function AccentButton({
  glyph,
  label,
  hint,
  kbd,
  type = "button",
  disabled = false,
  busy = false,
  onClick,
}: {
  glyph?: string;
  label: string;
  hint?: string;
  kbd?: string;
  type?: "button" | "submit";
  disabled?: boolean;
  busy?: boolean;
  onClick?: () => void;
}) {
  return (
    <button
      type={type}
      disabled={disabled}
      aria-busy={busy || undefined}
      onClick={onClick}
      className={[
        // Pocket Glow primary key: bubblegum face pressing into its edge.
        "pg-key pg-key--primary group relative min-h-12 w-full gap-2.5",
        FOCUS_RING,
      ].join(" ")}
    >
      {busy ? (
        <Spinner />
      ) : glyph ? (
        <span aria-hidden className="text-[13px] leading-none">
          {glyph}
        </span>
      ) : null}
      <span>{label}</span>
      {kbd ? (
        <kbd className="ml-1 hidden rounded-[5px] border border-current/30 px-1.5 font-mono text-[11px] font-medium opacity-70 can-hover:inline">
          {kbd}
        </kbd>
      ) : hint ? (
        <span className="ml-1 text-[12px] font-medium opacity-70">{hint}</span>
      ) : null}
    </button>
  );
}

/** Secondary/ghost button for non-primary actions. */
export function GhostButton({
  children,
  onClick,
  disabled,
  tone = "default",
  className,
  ariaLabel,
  type = "button",
  pressed,
}: {
  children: React.ReactNode;
  onClick?: () => void;
  disabled?: boolean;
  tone?: "default" | "danger" | "accent";
  className?: string;
  ariaLabel?: string;
  type?: "button" | "submit";
  pressed?: boolean;
}) {
  const toneCls = {
    default:
      "border-(--color-border) text-(--color-text-muted) hover:border-(--color-border-strong) hover:bg-(--color-surface-3) hover:text-(--color-text)",
    danger:
      "border-(--color-danger)/40 text-(--color-danger) hover:bg-(--color-danger)/10",
    accent:
      "border-(--color-accent)/50 text-(--color-accent-deep) hover:bg-(--color-accent)/10",
  }[tone];
  return (
    <button
      type={type}
      onClick={onClick}
      disabled={disabled}
      aria-label={ariaLabel}
      aria-pressed={pressed}
      className={[
        "inline-flex min-h-9 items-center justify-center gap-1.5 rounded-(--radius-control) border px-3 text-[13px] font-medium transition-colors coarse:min-h-11",
        "disabled:cursor-not-allowed disabled:opacity-40",
        FOCUS_RING,
        toneCls,
        className ?? "",
      ].join(" ")}
    >
      {children}
    </button>
  );
}
