"use client";

import { Cog6ToothIcon } from "@heroicons/react/24/outline";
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
  onShowSettings,
}: {
  realtimeStatus: RealtimeStatus;
  onShowShortcuts: () => void;
  onShowSettings: () => void;
}) {
  const { data } = panels.get.useSWR();
  const now = useNow(5_000);
  const rows = useMemo(() => data ?? [], [data]);
  const online = rows.filter((r) => !isOffline(r.last_seen, now)).length;
  return (
    <header className="pt-safe z-30 bg-(--color-bg)/85 backdrop-blur-xl">
      <div className="flex h-14 items-center gap-3 px-4 lg:px-6">
        {/* Wordmark: a 5×5 pixel heart lit in bubblegum, then the name. */}
        <h1 className="flex min-w-0 items-center gap-2.5">
          <PixelHeart />
          <span className="truncate font-display text-[20px] leading-6 text-(--color-text)">
            ziyad&apos;s leds
          </span>
        </h1>

        <span className="flex-1" />

        {rows.length > 0 ? (
          <span className="hidden items-center gap-2 text-[13px] font-bold text-(--color-text-muted) sm:flex">
            <span
              aria-hidden
              className={`h-2.5 w-2.5 rounded-full ${online > 0 ? "bg-(--color-phosphor) shadow-[0_0_0_3px_var(--color-phosphor-fade)]" : "border-2 border-(--color-border-strong)"}`}
            />
            {online} of {rows.length} online
          </span>
        ) : null}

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
          className={`pg-key pg-key--small hidden lg:inline-flex ${FOCUS_RING}`}
        >
          Shortcuts
        </button>
        <button
          type="button"
          onClick={onShowSettings}
          aria-label="Settings"
          title="Settings"
          className={`pg-key pg-key--small pg-key--icon h-10 w-10 ${FOCUS_RING}`}
        >
          <Cog6ToothIcon aria-hidden className="h-5 w-5" />
        </button>
      </div>
    </header>
  );
}

const HEART = "0101011111111110111000100";

/** The logo: a tiny LED panel showing a heart. */
function PixelHeart() {
  return (
    <span
      aria-hidden
      className="grid shrink-0 grid-cols-[repeat(5,4px)] auto-rows-[4px] gap-[1.5px] rounded-[8px] bg-(--color-screen) p-1 shadow-[0_2px_0_0_var(--color-bezel-edge)]"
    >
      {HEART.split("").map((c, i) => (
        <i
          key={i}
          className={`rounded-full ${c === "1" ? "bg-(--color-accent) shadow-[0_0_4px_var(--color-accent)]" : "bg-white/10"}`}
        />
      ))}
    </span>
  );
}
