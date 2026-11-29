"use client";

import type { RealtimeStatus } from "@/utils/actions";

const PRESETS: Record<RealtimeStatus, { color: string; label: string; sr: string }> = {
  live: { color: "var(--color-phosphor)", label: "Synced", sr: "Live updates connected" },
  connecting: { color: "var(--color-amber)", label: "Connecting", sr: "Live updates connecting" },
  down: { color: "var(--color-danger)", label: "Reconnecting", sr: "Live updates disconnected, retrying" },
};

/**
 * Realtime channel status. State is carried by text, not colour alone.
 * `compact` hides the label visually (it stays in the accessible name).
 */
export function LiveDot({ status, compact = false }: { status: RealtimeStatus; compact?: boolean }) {
  const preset = PRESETS[status];
  return (
    <span
      role="status"
      aria-label={preset.sr}
      title={preset.sr}
      className="inline-flex items-center gap-2 text-[12.5px] font-medium"
      style={{ color: preset.color }}
    >
      <span aria-hidden className="relative inline-flex h-2 w-2">
        {status === "live" ? (
          <span
            className="absolute inline-flex h-full w-full animate-ping rounded-full opacity-40"
            style={{ background: preset.color }}
          />
        ) : null}
        <span
          className="relative inline-flex h-2 w-2 rounded-full"
          style={{ background: preset.color, boxShadow: `0 0 8px ${preset.color}` }}
        />
      </span>
      <span aria-hidden className={compact ? "sr-only" : ""}>
        {preset.label}
      </span>
    </span>
  );
}
