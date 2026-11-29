"use client";

/**
 * Layout for every per-mode settings form: rows separated by
 * hairlines, directly on the page. The inspector above already names
 * the mode in large type.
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
  // No plate: settings sit directly on the page under the mode's name.
  // A visible header only appears when the form has its own title
  // (e.g. "New message"); generic "Settings" chrome is redundant.
  return (
    <section className="relative" aria-label={ariaLabel ?? title}>
      {heading ? (
        <header className="mb-3 flex items-baseline justify-between gap-3">
          <h3 className="text-[15px] font-semibold text-(--color-text)">{heading}</h3>
          {status ? (
            <span role="status" className="min-w-0 truncate text-[13px] text-(--color-text-faint)">
              {status}
            </span>
          ) : null}
        </header>
      ) : null}

      {padded ? (
        <div className="divide-y divide-(--color-hairline) [&>*]:py-4 [&>*:first-child]:pt-0">{children}</div>
      ) : (
        children
      )}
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
