"use client";

import { PaperAirplaneIcon } from "@heroicons/react/20/solid";
import { useRef, useState } from "react";

import { PixelGlyph } from "./LiveIcons";
import { EYEBROW_CLASS, FOCUS_RING, Kbd } from "./ui";

import type { PanelIndexRow } from "@/utils/actions";
import {
  MAX_OVERLAY_TEXT,
  OVERLAYS,
  sendOverlay,
  type OverlayKind,
} from "@/utils/live";
import { isOffline } from "@/utils/offline";
import { pushToast } from "@/utils/toast";
import { useNow } from "@/utils/useNow";

/** Ignore repeat taps closer than this (a held key / double tap). */
const COOLDOWN_MS = 450;
let lastSentAt = 0;
/** Shared across bars, so the inline bar and the sheet can't double-fire. */
function coolingDown(): boolean {
  const now = performance.now();
  if (now - lastSentAt < COOLDOWN_MS) return true;
  lastSentAt = now;
  return false;
}

/**
 * Reactions: one tap plays a short animation over whatever the panel
 * is showing (or on every panel), plus a one-line message banner and
 * the doodle entry point. Nothing here writes to the panel's saved
 * state; it all goes over Realtime Broadcast (utils/live).
 *
 * `inline` sits under the desktop preview (keys 1–7 send while it has
 * focus); `sheet` is the phone's thumb-sized grid.
 */
export function LivePanel({
  panel,
  panels,
  variant,
  onOpenDoodle,
  barRef,
}: {
  panel: PanelIndexRow;
  panels: PanelIndexRow[];
  variant: "inline" | "sheet";
  onOpenDoodle: () => void;
  /** Focus target for the desktop `R` shortcut. */
  barRef?: React.Ref<HTMLDivElement>;
}) {
  const [everywhere, setEverywhere] = useState(false);
  const [text, setText] = useState("");
  const [flash, setFlash] = useState<OverlayKind | null>(null);
  const flashTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  const now = useNow(5_000);
  // Reactions are fire-and-forget: a panel that's offline right now
  // will never see them, so say so instead of looking like it worked.
  const targetOffline = !everywhere && isOffline(panel.last_seen, now);
  const targets = everywhere ? panels : [panel];
  const targetName = everywhere ? `all ${panels.length} panels` : panel.name;

  const send = async (kind: OverlayKind, message?: string) => {
    if (coolingDown()) return false;
    setFlash(kind);
    clearTimeout(flashTimer.current);
    flashTimer.current = setTimeout(() => setFlash(null), 700);
    if (typeof navigator !== "undefined") navigator.vibrate?.(12);
    try {
      await sendOverlay(
        targets.map((p) => p.id),
        { kind, text: message },
      );
      return true;
    } catch (err) {
      console.error(err);
      pushToast(`Couldn't reach ${targetName}. Check your connection and try again.`, {
        tone: "error",
        key: "live-send",
      });
      return false;
    }
  };

  const sendText = async () => {
    const msg = text.trim();
    if (!msg) return;
    if (await send("toast", msg)) setText("");
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if ((e.target as HTMLElement).closest("input")) return;
    const hit = OVERLAYS.find((o) => o.key === e.key);
    if (hit) {
      // Keep the page's 1–9 panel shortcuts from also firing.
      e.stopPropagation();
      e.preventDefault();
      void send(hit.kind);
    } else if (e.key === "d") {
      e.stopPropagation();
      onOpenDoodle();
    }
  };

  const sheet = variant === "sheet";
  const tile = [
    "group relative flex min-w-0 flex-col items-center justify-center gap-1.5 rounded-[14px] border transition-[transform,border-color,background-color] duration-150 active:scale-[0.94]",
    sheet ? "min-h-[84px] p-2" : "min-h-[52px] p-1.5",
    FOCUS_RING,
  ].join(" ");

  return (
    <div
      ref={barRef}
      tabIndex={-1}
      onKeyDown={onKeyDown}
      aria-label={`Reactions for ${targetName}`}
      role="group"
      className={`outline-none ${sheet ? "space-y-4 pb-2" : "space-y-3"}`}
    >
      <div className="flex items-center justify-between gap-3">
        <p className={EYEBROW_CLASS}>
          React on <span className="text-(--color-text-muted) normal-case">{targetName}</span>
        </p>
        {panels.length > 1 ? (
          <button
            type="button"
            aria-pressed={everywhere}
            onClick={() => setEverywhere((v) => !v)}
            className={[
              "inline-flex min-h-9 items-center gap-2 rounded-full border px-3 text-[12.5px] font-semibold transition-colors coarse:min-h-11",
              everywhere
                ? "border-(--color-accent)/60 bg-(--color-accent)/12 text-(--color-accent)"
                : "border-(--color-border) text-(--color-text-dim) hover:text-(--color-text)",
              FOCUS_RING,
            ].join(" ")}
          >
            <span
              aria-hidden
              className={`h-2 w-2 rounded-full ${everywhere ? "bg-(--color-accent)" : "bg-(--color-border-strong)"}`}
            />
            Every panel
          </button>
        ) : null}
      </div>

      <div className={`grid gap-2 ${sheet ? "grid-cols-4" : "grid-cols-4 sm:grid-cols-8"}`}>
        {OVERLAYS.map((o) => {
          const lit = flash === o.kind;
          return (
            <button
              key={o.kind}
              type="button"
              onClick={() => void send(o.kind)}
              aria-label={`Send ${o.label.toLowerCase()} to ${targetName}`}
              aria-keyshortcuts={sheet ? undefined : o.key}
              title={sheet ? undefined : `${o.label} (${o.key})`}
              className={[
                tile,
                lit
                  ? "border-(--color-accent)/70 bg-(--color-accent)/12"
                  : "border-(--color-border) bg-(--color-surface)/70 hover:border-(--color-border-strong) hover:bg-(--color-surface-2)",
              ].join(" ")}
            >
              <span
                className={`grid place-items-center rounded-[8px] bg-black/70 p-1.5 shadow-[inset_0_1px_6px_rgb(0_0_0/0.8)] transition-transform duration-200 ${lit ? "scale-110" : "can-hover:group-hover:scale-105"}`}
              >
                <PixelGlyph kind={o.kind} className={sheet ? "h-8 w-8" : "h-6 w-6"} />
              </span>
              {/* The desktop bar is eight tiles across a narrow column: words
                  don't fit, so it is icons plus a tooltip (the button keeps
                  its full aria-label). */}
              <span
                className={
                  sheet
                    ? "text-[11.5px] font-semibold text-(--color-text-muted)"
                    : "sr-only"
                }
              >
                {lit ? "Sent" : o.label}
              </span>
              {!sheet ? (
                <span className="absolute top-1 right-1.5 hidden font-mono text-[10px] text-(--color-text-faint) xl:block">
                  {o.key}
                </span>
              ) : null}
            </button>
          );
        })}
        <button
          type="button"
          onClick={onOpenDoodle}
          aria-label={`Doodle live on ${panel.name}`}
          aria-keyshortcuts={sheet ? undefined : "d"}
          title={sheet ? undefined : "Doodle (D)"}
          className={`${tile} border-dashed border-(--color-accent)/45 bg-(--color-accent)/6 hover:border-(--color-accent)/80`}
        >
          <span className="grid place-items-center rounded-[8px] bg-black/70 p-1.5 shadow-[inset_0_1px_6px_rgb(0_0_0/0.8)]">
            <PixelGlyph kind="doodle" className={sheet ? "h-8 w-8" : "h-6 w-6"} />
          </span>
          <span className={sheet ? "text-[11.5px] font-semibold text-(--color-accent)" : "sr-only"}>Doodle</span>
        </button>
      </div>

      <form
        onSubmit={(e) => {
          e.preventDefault();
          void sendText();
        }}
        className="flex items-center gap-2"
      >
        <label className="sr-only" htmlFor={`live-text-${variant}`}>
          Message banner
        </label>
        <input
          id={`live-text-${variant}`}
          value={text}
          onChange={(e) => setText(e.target.value)}
          maxLength={MAX_OVERLAY_TEXT}
          placeholder={`Flash a message on ${everywhere ? "every panel" : panel.name}…`}
          enterKeyHint="send"
          autoComplete="off"
          className={`min-h-11 min-w-0 flex-1 rounded-full border border-(--color-border) bg-(--color-bg)/70 px-4 text-[16px] text-(--color-text) placeholder:text-(--color-text-faint) sm:text-[14px] ${FOCUS_RING}`}
        />
        <button
          type="submit"
          disabled={!text.trim()}
          aria-label={`Flash the message on ${targetName}`}
          className={`inline-flex min-h-11 shrink-0 items-center gap-1.5 rounded-full bg-(--color-accent) px-4 text-[14px] font-semibold text-(--color-accent-ink) transition-opacity disabled:opacity-40 ${FOCUS_RING}`}
        >
          <PaperAirplaneIcon aria-hidden className="h-4 w-4" />
          {flash === "toast" ? "Sent" : "Flash"}
        </button>
      </form>

      {targetOffline ? (
        <p className="text-[12.5px] text-(--color-amber)">
          {panel.name} is offline, and reactions only play on panels that are on right now.
        </p>
      ) : sheet ? (
        <p className="text-[12.5px] text-(--color-text-faint)">
          Reactions play for a few seconds over whatever is showing, then get out of the way.
          Nothing is saved.
        </p>
      ) : (
        <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[12px] text-(--color-text-faint)">
          <Kbd>R</Kbd> to focus, then <Kbd>1</Kbd>–<Kbd>7</Kbd> to send · <Kbd>D</Kbd> doodle ·
          plays over the scene, nothing is saved
        </p>
      )}
    </div>
  );
}

