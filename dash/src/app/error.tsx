"use client";

import { useEffect } from "react";

import { AccentButton } from "@/app/components/AccentButton";

/**
 * Route-root error boundary. A malformed `mode_config` (or any render
 * throw) is contained here instead of blanking the whole dashboard;
 * Try again re-attempts the failed subtree.
 */
export default function Error({
  error,
  reset,
}: {
  error: Error & { digest?: string };
  reset: () => void;
}) {
  useEffect(() => {
    console.error(error);
  }, [error]);

  return (
    <div className="flex min-h-dvh items-center justify-center px-4">
      <section
        role="alert"
        aria-label="Dashboard error"
        className="plate w-full max-w-md space-y-4 p-5"
      >
        <div className="space-y-1">
          <h1 className="text-[17px] font-semibold text-(--color-text)">Something went wrong</h1>
          <p className="text-[14px] text-(--color-text-dim)">
            The dashboard hit an error it couldn&apos;t recover from. Your panels are fine.
          </p>
        </div>
        <p className="rounded-(--radius-control) bg-(--color-bg)/70 px-3 py-2 font-mono text-[12px] break-words text-(--color-text-muted)">
          {error.message || "Unknown error"}
          {error.digest ? <span className="ml-2 text-(--color-text-faint)">· {error.digest}</span> : null}
        </p>
        <AccentButton glyph="↻" label="Try again" onClick={reset} />
      </section>
    </div>
  );
}
