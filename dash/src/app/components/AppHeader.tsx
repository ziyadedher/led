"use client";

import { useMemo } from "react";

import { LiveDot } from "./LiveDot";
import { FOCUS_RING } from "./ui";

import { panels, type RealtimeStatus } from "@/utils/actions";
import { isOffline } from "@/utils/offline";
import { useNow } from "@/utils/useNow";

/**
 * Top bar: dot-matrix wordmark, a plain-language fleet summary, the
 * realtime sync state and (desktop) the shortcuts button. Pads for the
 * notch under viewport-fit=cover.
 */
export function AppHeader({
  realtimeStatus,
  onShowShortcuts,
}: {
  realtimeStatus: RealtimeStatus;
  onShowShortcuts: () => void;
}) {
  const { data } = panels.get.useSWR();
  const now = useNow(5_000);
  const rows = useMemo(() => data ?? [], [data]);
  const online = rows.filter((r) => !isOffline(r.last_seen, now)).length;
  return (
    <header className="pt-safe z-30 border-b border-(--color-hairline) bg-(--color-bg)/90 backdrop-blur-xl">
      <div className="flex h-14 items-center gap-3 px-4 lg:px-6">
        {/* Wordmark, then the fleet itself: one LED per panel, lit when
            that panel is online. The logo is the status. */}
        <h1 className="flex min-w-0 items-baseline gap-3">
          <span className="truncate font-display text-[16px] leading-none font-semibold text-(--color-text)">
            ziyad&apos;s leds
          </span>
          {rows.length > 0 ? (
            <span
              className="flex items-center gap-[5px] self-center"
              role="img"
              aria-label={`${online} of ${rows.length} panels online`}
              title={`${online} of ${rows.length} panels online`}
            >
              {rows.map((r) =>
                isOffline(r.last_seen, now) ? (
                  <span key={r.id} className="h-[7px] w-[7px] rounded-full border border-(--color-border-strong)" />
                ) : (
                  <span
                    key={r.id}
                    className="h-[7px] w-[7px] rounded-full bg-(--color-accent) shadow-[0_0_6px_var(--color-accent)]"
                  />
                ),
              )}
            </span>
          ) : null}
        </h1>

        <span className="flex-1" />

        {/* Only speak up when the live connection isn't healthy. */}
        {realtimeStatus === "live" ? (
          <span className="sr-only">
            <LiveDot status={realtimeStatus} compact />
          </span>
        ) : (
          <LiveDot status={realtimeStatus} compact={false} />
        )}

        <button
          type="button"
          onClick={onShowShortcuts}
          aria-label="Keyboard shortcuts"
          className={`hidden h-8 items-center rounded-(--radius-control) px-2 text-[13px] text-(--color-text-faint) hover:text-(--color-text) lg:flex ${FOCUS_RING}`}
        >
          Shortcuts
        </button>
      </div>
    </header>
  );
}
