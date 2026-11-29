"use client";

import { Squares2X2Icon } from "@heroicons/react/20/solid";
import { useEffect, useState } from "react";

import { MODES } from "./types";

import { FOCUS_RING, Spinner } from "@/app/components/ui";
import type { PanelMode } from "@/utils/actions";
import { ensurePosters, usePosters } from "@/utils/matrix/posters";
import { readRecents } from "@/utils/useModeSwitch";

/**
 * The mode switcher at the top of the inspector: the mode on the panel,
 * the last few you used (one tap to go back), and a way into every
 * mode. Each tile is a tiny screen showing that mode.
 */
export function ModeStrip({
  current,
  pending,
  onPick,
  onOpenAll,
}: {
  current: PanelMode;
  pending: PanelMode | null;
  onPick: (m: PanelMode) => void;
  onOpenAll: () => void;
}) {
  const [recents, setRecents] = useState<PanelMode[]>([]);
  const posters = usePosters();

  useEffect(() => {
    const list = readRecents().filter((id) => id !== current && MODES.some((m) => m.id === id));
    // eslint-disable-next-line react-hooks/set-state-in-effect -- localStorage is client-only
    setRecents(list);
    ensurePosters([current, ...list]);
  }, [current]);

  const shown = [current, ...recents].slice(0, 4);

  return (
    <nav aria-label="Modes" className="space-y-3">
      <div>
        <h3 className="mb-2 text-[13px] font-semibold text-(--color-text-muted)">Recent</h3>
        <ul className="grid grid-cols-4 gap-2.5">
          {shown.map((id) => {
            const m = MODES.find((x) => x.id === id);
            if (!m) return null;
            const poster = posters.get(id);
            const on = id === current;
            return (
              <li key={id} className="min-w-0">
                <button
                  type="button"
                  onClick={() => (on ? undefined : onPick(id))}
                  aria-current={on ? "true" : undefined}
                  className={`group flex w-full flex-col items-center gap-1.5 rounded-(--radius-sm) ${FOCUS_RING}`}
                >
                  <span
                    className={[
                      "relative block aspect-square w-full overflow-hidden rounded-(--radius-sm) bg-(--color-screen) transition-transform",
                      on
                        ? "outline-2 outline-offset-2 outline-(--color-accent)"
                        : "outline-1 outline-(--color-border) can-hover:group-hover:-translate-y-0.5",
                    ].join(" ")}
                  >
                    {poster && poster !== "none" ? (
                      // eslint-disable-next-line @next/next/no-img-element
                      <img src={poster} alt="" className="h-full w-full object-cover" />
                    ) : null}
                    {pending === id ? (
                      <span className="absolute inset-0 grid place-items-center bg-black/50">
                        <Spinner />
                      </span>
                    ) : null}
                  </span>
                  <span
                    className={`w-full truncate text-center text-[12px] leading-4 ${on ? "font-bold text-(--color-accent-deep)" : "text-(--color-text-muted) group-hover:text-(--color-text)"}`}
                  >
                    {m.label}
                  </span>
                </button>
              </li>
            );
          })}
          {/* Keep the row's rhythm before there are four recents. */}
          {Array.from({ length: Math.max(0, 4 - shown.length) }, (_, i) => (
            <li key={`empty-${i}`} aria-hidden>
              <span className="block aspect-square w-full rounded-(--radius-sm) border-(length:--pg-bw) border-dashed border-(--color-border)" />
            </li>
          ))}
        </ul>
      </div>
      <button
        type="button"
        onClick={onOpenAll}
        aria-keyshortcuts="M"
        className={`pg-key w-full gap-2 ${FOCUS_RING}`}
      >
        <Squares2X2Icon aria-hidden className="h-5 w-5 text-(--color-accent-deep)" />
        Browse all {MODES.length} modes
      </button>
    </nav>
  );
}
