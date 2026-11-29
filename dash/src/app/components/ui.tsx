"use client";

/**
 * Shared design-language primitives: section label, numeric readout,
 * status lamp, danger banner, empty/overlay state, and the canonical
 * focus ring. Every scene composer builds on these, so restyling here
 * restyles the whole dash.
 */

/** Canonical focus treatment: a 2px accent outline with an offset,
 * visible against every dark surface. (Callers that used to append
 * `focus-visible:ring-inset` still can; it's a harmless no-op.) */
export const FOCUS_RING =
  "focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-(--color-accent)";

/** Section micro-label classes, for places that need the raw recipe
 * (e.g. as a <label htmlFor>). Prefer <MicroLabel>. */
export const MICRO_LABEL_CLASS =
  "font-sans text-[14px] font-bold text-(--color-text)";

/** Quiet sentence-case group label (no caps, no tracking, no mono). */
export const EYEBROW_CLASS = "text-[13px] font-medium text-(--color-text-faint)";

/**
 * Control/section label. Sentence case and readable; the old `::`
 * sigil is retired (the `sigil` prop is accepted for compatibility and
 * ignored).
 */
export function MicroLabel({
  children,
  as: Tag = "span",
  htmlFor,
  className,
}: {
  children: React.ReactNode;
  as?: "span" | "label" | "div";
  htmlFor?: string;
  sigil?: boolean;
  className?: string;
}) {
  return (
    <Tag
      htmlFor={htmlFor}
      className={`${MICRO_LABEL_CLASS} first-letter:uppercase ${className ?? ""}`}
    >
      {children}
    </Tag>
  );
}

const PIXEL_SIZE = {
  sm: "text-[12.5px] font-medium tabular-nums",
  md: "text-[13.5px] font-medium tabular-nums",
  lg: "font-display text-[20px] font-semibold tabular-nums",
  xl: "font-display text-[26px] font-semibold tabular-nums",
} as const;

/**
 * Numeric/glyph readout. Small sizes use tabular mono (a dot-matrix
 * face is illegible under ~16px); lg/xl use the Doto display face.
 */
export function PixelValue({
  size = "md",
  className,
  children,
}: {
  size?: keyof typeof PIXEL_SIZE;
  className?: string;
  children: React.ReactNode;
}) {
  return (
    <span
      className={`leading-none tabular-nums ${PIXEL_SIZE[size]} ${className ?? ""}`}
    >
      {children}
    </span>
  );
}

export type LampTone = "phosphor" | "accent" | "amber" | "danger" | "faint" | "unlit";

const LAMP_TONE: Record<LampTone, { bg: string; glow: string | null }> = {
  phosphor: { bg: "bg-(--color-phosphor)", glow: "var(--color-phosphor)" },
  accent: { bg: "bg-(--color-accent)", glow: "var(--color-accent)" },
  amber: { bg: "bg-(--color-amber)", glow: "var(--color-amber)" },
  danger: { bg: "bg-(--color-danger)", glow: "var(--color-danger)" },
  faint: { bg: "bg-(--color-text-faint)", glow: null },
  // A dark LED: just its outline (offline panels).
  unlit: { bg: "border-2 border-(--color-border-strong) bg-transparent", glow: null },
};

/** Round status LED. Decorative: state is always also spelled in text. */
export function Lamp({
  tone,
  pulse = false,
  glow = true,
  className,
}: {
  tone: LampTone;
  pulse?: boolean;
  glow?: boolean;
  className?: string;
}) {
  const t = LAMP_TONE[tone];
  return (
    <span
      aria-hidden
      className={[
        "inline-block h-2.5 w-2.5 shrink-0 rounded-full",
        t.bg,
        pulse ? "animate-pulse" : "",
        className ?? "",
      ].join(" ")}
      // A bead with a soft halo of its own colour (Pocket Glow "Bead").
      style={glow && t.glow ? { boxShadow: `0 0 0 3px color-mix(in srgb, ${t.glow} 30%, transparent)` } : undefined}
    />
  );
}

/** Danger banner with role="alert" built in. */
export function Alert({
  children,
  center = false,
  className,
}: {
  children: React.ReactNode;
  center?: boolean;
  className?: string;
}) {
  return (
    <p
      role="alert"
      className={[
        "rounded-(--radius-control) border border-(--color-danger)/40 bg-(--color-danger)/8 px-3 py-2.5",
        "text-[13px] text-(--color-danger) first-letter:uppercase",
        center ? "text-center" : "",
        className ?? "",
      ].join(" ")}
    >
      {children}
    </p>
  );
}

/** Stacked title + detail state block. */
export function EmptyState({
  title,
  detail,
  variant = "block",
  tone = "default",
  className,
}: {
  title: string;
  detail?: string;
  variant?: "block" | "overlay" | "dashed";
  tone?: "default" | "danger";
  className?: string;
}) {
  const chrome = {
    block:
      "flex flex-col items-center gap-1.5 rounded-(--radius-card) border border-dashed border-(--color-border) bg-(--color-surface)/40 px-4 py-10 text-center",
    overlay:
      "pointer-events-none absolute inset-0 flex flex-col items-center justify-center gap-1 bg-black/55 text-center backdrop-blur-[2px]",
    dashed:
      "flex flex-col items-center gap-1 rounded-(--radius-control) border border-dashed border-(--color-border) px-3 py-4 text-center",
  }[variant];
  const titleTone =
    tone === "danger" ? "text-(--color-danger)" : "text-(--color-text-muted)";

  return (
    <div className={`${chrome} ${className ?? ""}`}>
      <p className={`text-[14px] font-medium first-letter:uppercase ${titleTone}`}>
        {title}
      </p>
      {detail ? (
        <p className="max-w-[28ch] text-[13px] text-(--color-text-faint) first-letter:uppercase">
          {detail}
        </p>
      ) : null}
    </div>
  );
}

/** Small inline spinner (CSS only, frozen under reduced motion). */
export function Spinner({ className }: { className?: string }) {
  return (
    <span
      aria-hidden
      className={`inline-block h-3.5 w-3.5 shrink-0 animate-spin rounded-full border-2 border-current border-r-transparent ${className ?? ""}`}
    />
  );
}

/** Keyboard key cap for shortcut hints. */
export function Kbd({ children }: { children: React.ReactNode }) {
  return (
    <kbd className="inline-flex min-w-5 items-center justify-center rounded-[5px] border border-(--color-border-strong) bg-(--color-surface-2) px-1 font-mono text-[11px] leading-[18px] text-(--color-text-dim)">
      {children}
    </kbd>
  );
}
