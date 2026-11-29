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
  const { online, total } = useMemo(() => {
    const rows = data ?? [];
    return {
      online: rows.filter((r) => !isOffline(r.last_seen, now)).length,
      total: rows.length,
    };
  }, [data, now]);

  return (
    <header className="pt-safe z-30 border-b border-(--color-border)/70 bg-(--color-bg)/85 backdrop-blur-xl">
      <div className="flex h-14 items-center gap-3 px-4 lg:px-6">
        <h1 className="flex min-w-0 items-center gap-2.5">
          <span
            aria-hidden
            className="grid h-7 w-7 shrink-0 grid-cols-3 gap-[2px] rounded-[7px] border border-(--color-border-strong) bg-black p-[5px]"
          >
            {[1, 0, 1, 0, 1, 0, 1, 1, 1].map((on, i) => (
              <span
                key={i}
                className={`rounded-full ${on ? "bg-(--color-accent) shadow-[0_0_4px_var(--color-accent)]" : "bg-white/10"}`}
              />
            ))}
          </span>
          <span
            className="truncate font-display text-[24px] leading-none font-black tracking-[0.02em] text-(--color-accent)"
            style={{ textShadow: "0 0 14px var(--color-accent-fade)" }}
          >
            ziyad&apos;s leds
          </span>
        </h1>

        <span className="flex-1" />

        {total > 0 ? (
          <span className="hidden text-[13px] text-(--color-text-dim) sm:inline">
            <span className={online === total ? "text-(--color-text)" : "text-(--color-amber)"}>
              {online}/{total}
            </span>{" "}
            panels online
          </span>
        ) : null}

        <span aria-hidden className="hidden h-5 w-px bg-(--color-border) sm:block" />
        <LiveDot status={realtimeStatus} compact={false} />

        <button
          type="button"
          onClick={onShowShortcuts}
          aria-label="Keyboard shortcuts"
          className={`hidden h-8 w-8 items-center justify-center rounded-full border border-(--color-border) font-mono text-[13px] text-(--color-text-dim) hover:border-(--color-border-strong) hover:text-(--color-text) lg:flex ${FOCUS_RING}`}
        >
          ?
        </button>
      </div>
    </header>
  );
}
