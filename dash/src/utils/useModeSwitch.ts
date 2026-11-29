"use client";

import { useCallback, useState } from "react";

import { modeMeta } from "@/app/scenes/types";
import { panels, type PanelMode } from "@/utils/actions";
import { recallModeConfig, rememberModeConfig } from "@/utils/modeConfigCache";
import { pushToast } from "@/utils/toast";

const RECENTS_KEY = "led:recent-modes";

export function readRecents(): PanelMode[] {
  try {
    const raw = window.localStorage.getItem(RECENTS_KEY);
    const parsed = raw ? (JSON.parse(raw) as unknown) : [];
    return Array.isArray(parsed) ? (parsed.filter((x) => typeof x === "string") as PanelMode[]) : [];
  } catch {
    return [];
  }
}

function pushRecent(mode: PanelMode) {
  try {
    const next = [mode, ...readRecents().filter((m) => m !== mode)].slice(0, 6);
    window.localStorage.setItem(RECENTS_KEY, JSON.stringify(next));
  } catch {
    /* storage unavailable: recents are a convenience only */
  }
}

/**
 * Switch a panel's mode, preserving each mode's config across
 * round-trips.
 *
 * The DB stores ONE `mode_config` column shared by all modes, so
 * switching overwrites the outgoing mode's settings. We snapshot the
 * outgoing config into the session cache (`modeConfigCache`, which
 * arbitrates by timestamp so a newer external write wins over a stale
 * session entry) and restore the incoming mode's last-known config.
 *
 * Feedback: `pending` marks the tile while the write is in flight; a
 * toast confirms with Undo (switching back restores the previous
 * config from the same cache), and failures surface with Retry.
 */
export function useModeSwitch({
  panelId,
  panelName,
  current,
  currentConfig,
  configAt,
  offline,
}: {
  panelId: string;
  panelName: string;
  current: PanelMode;
  currentConfig: Record<string, unknown> | null;
  configAt: string | undefined;
  offline: boolean;
}) {
  const [pending, setPending] = useState<PanelMode | null>(null);

  const switchTo = useCallback(
    async (next: PanelMode, opts: { undoable?: boolean } = {}) => {
      if (!panelId || next === current) return;
      if (currentConfig && Object.keys(currentConfig).length > 0) {
        const rowAt = configAt ? Date.parse(configAt) : undefined;
        rememberModeConfig(panelId, current, currentConfig, rowAt);
      }
      const previous = current;
      const restored = recallModeConfig(panelId, next) ?? {};
      setPending(next);
      pushRecent(next);
      const run = () => panels.setMode.call(panelId, next, restored);
      try {
        await run();
        const label = modeMeta(next).label;
        pushToast(
          offline
            ? `${panelName} is offline. ${label} will show when it reconnects.`
            : `${panelName} is now showing ${label}.`,
          {
            tone: offline ? "info" : "success",
            key: "mode-switch",
            action:
              opts.undoable === false
                ? undefined
                : {
                    label: "Undo",
                    run: () => {
                      const back = recallModeConfig(panelId, previous) ?? {};
                      void panels.setMode
                        .call(panelId, previous, back)
                        .catch(() =>
                          pushToast(`Couldn't switch ${panelName} back.`, { tone: "error" }),
                        );
                    },
                  },
          },
        );
      } catch (err) {
        console.error("mode switch failed", err);
        pushToast(`Couldn't switch ${panelName} to ${modeMeta(next).label}.`, {
          tone: "error",
          key: "mode-switch",
          action: { label: "Retry", run: () => void run().catch(() => {}) },
        });
      } finally {
        setPending((p) => (p === next ? null : p));
      }
    },
    [panelId, panelName, current, currentConfig, configAt, offline],
  );

  return { switchTo, pending };
}
