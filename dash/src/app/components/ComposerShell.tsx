"use client";

/**
 * Visual chrome for every per-mode settings form: a machined plate
 * with a small header (title + live status) and a padded body. The
 * inspector above it already names the mode in large type, so the
 * header stays quiet.
 */
export function ComposerShell({
  title,
  heading,
  status,
  ariaLabel,
  padded = true,
  children,
}: {
  /** Accessible fallback name for the section. */
  title: string;
  /** Visible header text; defaults to "Settings". */
  heading?: string;
  /** Right-aligned status text (announced politely). */
  status?: string;
  ariaLabel?: string;
  /** Set false when the body needs to manage its own padding. */
  padded?: boolean;
  children: React.ReactNode;
}) {
  return (
    <section className="plate relative" aria-label={ariaLabel ?? title}>
      <header className="flex items-center justify-between gap-3 border-b border-(--color-hairline) px-4 py-3">
        <h3 className="text-[13px] font-semibold text-(--color-text)">
          {heading ?? "Settings"}
        </h3>
        {status ? (
          <span
            role="status"
            className="min-w-0 truncate font-mono text-[11px] text-(--color-text-faint)"
          >
            {status}
          </span>
        ) : null}
      </header>

      {padded ? <div className="space-y-5 px-4 py-4">{children}</div> : children}
    </section>
  );
}

/**
 * Corner tick marks for a framed object (the matrix bezel). Kept as a
 * subtle registration-mark motif.
 */
export function CornerBracket({
  pos,
  size = "sm",
  className,
}: {
  pos: "tl" | "tr" | "bl" | "br";
  size?: "sm" | "lg";
  className?: string;
}) {
  const SIDES = {
    sm: {
      tl: "-left-px -top-px h-2.5 w-2.5 border-l border-t rounded-tl-[6px]",
      tr: "-right-px -top-px h-2.5 w-2.5 border-r border-t rounded-tr-[6px]",
      bl: "-bottom-px -left-px h-2.5 w-2.5 border-b border-l rounded-bl-[6px]",
      br: "-bottom-px -right-px h-2.5 w-2.5 border-b border-r rounded-br-[6px]",
    },
    lg: {
      tl: "-left-2 -top-2 h-4 w-4 border-l border-t rounded-tl-[10px]",
      tr: "-right-2 -top-2 h-4 w-4 border-r border-t rounded-tr-[10px]",
      bl: "-bottom-2 -left-2 h-4 w-4 border-b border-l rounded-bl-[10px]",
      br: "-bottom-2 -right-2 h-4 w-4 border-b border-r rounded-br-[10px]",
    },
  } as const;
  return (
    <span
      aria-hidden
      className={`pointer-events-none absolute z-10 border-(--color-border-strong) ${SIDES[size][pos]} ${className ?? ""}`}
    />
  );
}
