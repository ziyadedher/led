"use client";

import { PowerIcon } from "@heroicons/react/20/solid";
import { useMemo, useRef } from "react";

import { Alert, EmptyState, FOCUS_RING, Kbd, Lamp, type LampTone } from "@/app/components/ui";
import { modeMeta } from "@/app/scenes/types";
import { panels, type PanelIndexRow, type PanelMode } from "@/utils/actions";
import { isOffline, relativeTime } from "@/utils/offline";
import { useNow } from "@/utils/useNow";

/**
 * The id of the region these tabs drive (the main studio area in
 * page.tsx). Each tab's `aria-controls` points here.
 */
export const PANEL_CONTENT_ID = "panel-content";

type VersionState = "current" | "stale" | "dirty" | "legacy" | "unreported";
type SemverTriple = [number, number, number];

/** Parse a leading `MAJOR.MINOR.PATCH`, ignoring a `-dirty` suffix. */
function parseSemver(v: string): SemverTriple | null {
  const cleaned = v.replace(/-dirty$/, "");
  const m = /^(\d+)\.(\d+)\.(\d+)$/.exec(cleaned);
  if (!m) return null;
  return [Number(m[1]), Number(m[2]), Number(m[3])];
}

function cmpSemver(a: SemverTriple, b: SemverTriple): number {
  return a[0] - b[0] || a[1] - b[1] || a[2] - b[2];
}

/** Each panel's driver version relative to the newest in the fleet. */
function classifyVersions(versions: (string | null)[]): VersionState[] {
  let max: SemverTriple | null = null;
  for (const v of versions) {
    if (v == null || v.endsWith("-dirty")) continue;
    const parsed = parseSemver(v);
    if (parsed && (!max || cmpSemver(parsed, max) > 0)) max = parsed;
  }
  return versions.map((v) => {
    if (v == null) return "unreported";
    if (v.endsWith("-dirty")) return "dirty";
    const parsed = parseSemver(v);
    if (!parsed) return "legacy";
    if (!max) return "current";
    return cmpSemver(parsed, max) < 0 ? "stale" : "current";
  });
}

type PanelState = "offline" | "off" | "paused" | "live";

export function panelState(p: Pick<PanelIndexRow, "is_off" | "is_paused" | "last_seen">, now: number): PanelState {
  if (isOffline(p.last_seen, now)) return "offline";
  return p.is_off ? "off" : p.is_paused ? "paused" : "live";
}

export const STATE_LABEL: Record<PanelState, string> = {
  offline: "Offline",
  off: "Off",
  paused: "Paused",
  live: "Live",
};

export const STATE_LAMP: Record<PanelState, { tone: LampTone; pulse?: boolean }> = {
  offline: { tone: "unlit" },
  off: { tone: "faint" },
  paused: { tone: "amber" },
  live: { tone: "phosphor" },
};

const VERSION_NOTE: Record<VersionState, string | null> = {
  current: null,
  stale: "Driver out of date",
  dirty: "Dev build",
  legacy: "Legacy build",
  unreported: "Version unknown",
};

/**
 * Panel picker. `rail` is the desktop fleet column (cards with state,
 * current mode, heartbeat and version); `pills` is the compact phone
 * strip. Both are an ARIA tablist with roving focus; selection follows
 * focus (switching panels is local and harmless).
 */
export function PanelSwitcher({
  panelId,
  onChange,
  variant = "rail",
}: {
  panelId: string;
  onChange: (id: string) => void;
  variant?: "rail" | "pills";
}) {
  const { data, error } = panels.get.useSWR();
  const list = useMemo(() => data ?? [], [data]);
  const versionStates = useMemo(
    () => classifyVersions(list.map((p) => p.driver_version)),
    [list],
  );
  const tabRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const now = useNow(5_000);

  const onKeyDown = (e: React.KeyboardEvent, index: number) => {
    let next: number | null = null;
    switch (e.key) {
      case "ArrowDown":
      case "ArrowRight":
        next = (index + 1) % list.length;
        break;
      case "ArrowUp":
      case "ArrowLeft":
        next = (index - 1 + list.length) % list.length;
        break;
      case "Home":
        next = 0;
        break;
      case "End":
        next = list.length - 1;
        break;
      default:
        return;
    }
    e.preventDefault();
    const target = list[next];
    if (target) {
      onChange(target.id);
      tabRefs.current[next]?.focus();
    }
  };

  if (error) return <Alert>Can&apos;t reach the panel list. Retrying…</Alert>;
  if (data && list.length === 0) {
    return <EmptyState variant="dashed" title="No panels yet" detail="Connect a driver to begin." />;
  }

  if (variant === "pills") {
    return (
      <div
        role="tablist"
        aria-label="Panel"
        className="no-scrollbar fade-x -mx-4 flex gap-3 overflow-x-auto px-4 pt-1 pb-2"
      >
        {list.map((p, i) => {
          const active = p.id === panelId;
          const state = panelState(p, now);
          const lamp = STATE_LAMP[state];
          return (
            <button
              key={p.id}
              ref={(el) => {
                tabRefs.current[i] = el;
              }}
              role="tab"
              type="button"
              id={`panel-tab-${p.id}`}
              aria-selected={active}
              aria-controls={PANEL_CONTENT_ID}
              aria-label={`${p.name}, ${STATE_LABEL[state].toLowerCase()}`}
              tabIndex={active ? 0 : -1}
              onKeyDown={(e) => onKeyDown(e, i)}
              onClick={() => onChange(p.id)}
              className={[
                // Each panel as the little device it is, name underneath.
                "flex w-[68px] shrink-0 flex-col items-center gap-1.5 rounded-(--radius-md) pt-1.5 pb-1 transition-colors",
                active ? "bg-(--color-surface) shadow-(--shadow-key) ring-[1.5px] ring-(--color-border)" : "",
                FOCUS_RING,
              ].join(" ")}
            >
              <Device lamp={lamp.tone} glow={state !== "off"} />
              <span
                className={`max-w-full truncate px-1 text-[13px] font-extrabold ${active ? "text-(--color-text)" : "text-(--color-text-muted)"}`}
              >
                {p.name}
              </span>
            </button>
          );
        })}
      </div>
    );
  }

  return (
    <div role="tablist" aria-label="Panel" aria-orientation="vertical" className="flex flex-col">
      {list.map((p, i) => {
        const active = p.id === panelId;
        const state = panelState(p, now);
        const lamp = STATE_LAMP[state];
        const versionNote = VERSION_NOTE[versionStates[i]];
        const mode = modeMeta(p.mode as PanelMode).label;
        // One plain line of what the panel is doing; a stale driver only
        // matters (and only shows) while the panel is actually running.
        const detail =
          state === "offline"
            ? `Offline, last seen ${relativeTime(p.last_seen, now)}`
            : state === "off"
              ? "Turned off"
              : state === "paused"
                ? `${mode}, paused`
                : mode;
        const showVersion = versionNote && state !== "offline" && versionStates[i] === "stale";
        return (
          <button
            key={p.id}
            ref={(el) => {
              tabRefs.current[i] = el;
            }}
            role="tab"
            type="button"
            id={`panel-tab-${p.id}`}
            aria-selected={active}
            aria-controls={PANEL_CONTENT_ID}
            aria-label={`${p.name}: ${STATE_LABEL[state].toLowerCase()}, showing ${mode}, last seen ${relativeTime(p.last_seen, now)}${versionNote ? `, ${versionNote.toLowerCase()}` : ""}`}
            tabIndex={active ? 0 : -1}
            onKeyDown={(e) => onKeyDown(e, i)}
            onClick={() => onChange(p.id)}
            title={p.description || undefined}
            className={[
              "group relative flex w-full items-center gap-3 rounded-(--radius-md) border-[1.5px] py-2.5 pr-3 pl-2.5 text-left transition-colors",
              active
                ? "border-(--color-border) bg-(--color-surface) shadow-(--shadow-key)"
                : "border-transparent hover:bg-(--color-surface-2)",
              FOCUS_RING,
            ].join(" ")}
          >
            <Device lamp={lamp.tone} glow={state !== "off"} />
            <span className="min-w-0 flex-1">
              <span className="flex items-center gap-2">
                <span
                  className="min-w-0 flex-1 truncate text-[15px] font-extrabold text-(--color-text)"
                >
                  {p.name}
                </span>
                {i < 9 ? (
                  <span className="hidden opacity-0 transition-opacity group-hover:opacity-100 can-hover:inline">
                    <Kbd>{i + 1}</Kbd>
                  </span>
                ) : null}
              </span>
              <span className="block truncate text-[13px] text-(--color-text-faint)">{detail}</span>
              {showVersion ? (
                <span className="block text-[12.5px] text-(--color-amber-text)">Needs a driver update</span>
              ) : null}
            </span>
          </button>
        );
      })}
    </div>
  );
}

/** A panel as a tiny device: plum bezel, dark dotted screen, state bead. */
function Device({ lamp, glow }: { lamp: LampTone; glow: boolean }) {
  return (
    <span className="relative grid h-10 w-10 shrink-0 place-items-center rounded-[12px] bg-(--color-bezel) shadow-[0_2px_0_0_var(--color-bezel-edge)]">
      <span className="h-7 w-7 rounded-[7px] bg-(--color-screen) bg-[radial-gradient(circle,rgb(255_255_255/0.08)_0.8px,transparent_1.2px)] bg-[length:4px_4px]" />
      {/* The bead sits on the device's corner; an outline in the page colour
          cuts it out cleanly (a wrapper span picked up line-height and
          stretched into a pill). */}
      <Lamp tone={lamp} glow={glow} className="absolute -right-0.5 -bottom-0.5 outline-2 outline-(--color-bg)" />
    </span>
  );
}
