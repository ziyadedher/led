"use client";

import { useCallback, useState } from "react";

import { modeMeta, viewerTimezone } from "@/app/scenes/types";
import { panels, type PanelMode } from "@/utils/actions";
import { recallModeConfig, rememberModeConfig } from "@/utils/modeConfigCache";
import { pushToast } from "@/utils/toast";

const RECENTS_KEY = "led:recent-modes";

const ZONED_MODES: ReadonlySet<PanelMode> = new Set<PanelMode>(["clock", "tetris", "aquarium", "city"]);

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
    async (
      next: PanelMode,
      opts: {
        undoable?: boolean;
        /** Write this config instead of the mode's remembered one. */
        config?: Record<string, unknown>;
        /** Write even when `next` is already the current mode. */
        force?: boolean;
        /** Success toast text (defaults to "now showing <mode>"). */
        successMessage?: string;
      } = {},
    ): Promise<boolean> => {
      if (!panelId || (next === current && !opts.force)) return false;
      setPending(next);
      // Snapshot the outgoing config before it's overwritten: the DB
      // holds ONE mode_config, so this is the only copy. If it hasn't
      // loaded yet (first load, panel just switched, slow phone), fetch
      // it now rather than overwrite settings we never saw.
      let outgoing: Record<string, unknown> | null = currentConfig;
      let outgoingMode: PanelMode = current;
      let outgoingAt = configAt;
      if (outgoing == null) {
        try {
          const row = await panels.config.call(panelId);
          outgoing = (row.config as Record<string, unknown> | null) ?? {};
          outgoingMode = (row.mode as PanelMode | undefined) ?? current;
          outgoingAt = row.at;
        } catch (err) {
          console.error("couldn't snapshot outgoing config", err);
          setPending((p) => (p === next ? null : p));
          pushToast(`Couldn't reach ${panelName}. Nothing was changed; try again.`, {
            tone: "error",
            key: "mode-switch",
          });
          return false;
        }
      }
      if (Object.keys(outgoing).length > 0) {
        const rowAt = outgoingAt ? Date.parse(outgoingAt) : undefined;
        rememberModeConfig(panelId, outgoingMode, outgoing, rowAt);
      }
      const previous = outgoingMode;
      // Undo restores exactly what was overwritten (the remembered copy
      // would already be this write when the mode doesn't change).
      const previousConfig = outgoing;
      let toWrite = opts.config ?? recallModeConfig(panelId, next) ?? {};
      // Clock-type modes without a zone would run on the panel's system
      // clock (Europe/London on a stock Pi image); pin the viewer's zone.
      if (ZONED_MODES.has(next) && !(typeof toWrite.timezone === "string" && toWrite.timezone)) {
        const tz = viewerTimezone();
        if (tz) toWrite = { ...toWrite, timezone: tz };
      }
      pushRecent(next);
      const run = () => panels.setMode.call(panelId, next, toWrite);
      try {
        await run();
        const label = modeMeta(next).label;
        pushToast(
          offline
            ? `${panelName} is offline. ${label} will show when it reconnects.`
            : (opts.successMessage ?? `${panelName} is now showing ${label}.`),
          {
            tone: offline ? "info" : "success",
            key: "mode-switch",
            action:
              opts.undoable === false
                ? undefined
                : {
                    label: "Undo",
                    run: () => {
                      void panels.setMode
                        .call(panelId, previous, previousConfig)
                        .catch(() =>
                          pushToast(`Couldn't switch ${panelName} back.`, { tone: "error" }),
                        );
                    },
                  },
          },
        );
        return true;
      } catch (err) {
        console.error("mode switch failed", err);
        pushToast(`Couldn't switch ${panelName} to ${modeMeta(next).label}.`, {
          tone: "error",
          key: "mode-switch",
          action: { label: "Retry", run: () => void run().catch(() => {}) },
        });
        return false;
      } finally {
        setPending((p) => (p === next ? null : p));
      }
    },
    [panelId, panelName, current, currentConfig, configAt, offline],
  );

  return { switchTo, pending };
}
