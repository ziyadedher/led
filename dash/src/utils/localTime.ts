import type { LocalTime } from "@/app/scenes/types";

/**
 * Wall-clock sampling for the time-injected scenes (tetris, aquarium,
 * city). The preview injects `now` every animation frame, so instead
 * of running `Intl` per frame we compute the zone's UTC offset once
 * (per scene rebuild, i.e. about once a second) and derive the local
 * time from `Date.now() + offset` cheaply.
 */

const formatters = new Map<string, Intl.DateTimeFormat | null>();

function formatter(tz: string): Intl.DateTimeFormat | null {
  if (!formatters.has(tz)) {
    try {
      formatters.set(
        tz,
        new Intl.DateTimeFormat("en-US", {
          timeZone: tz,
          year: "numeric",
          month: "2-digit",
          day: "2-digit",
          hour: "2-digit",
          minute: "2-digit",
          second: "2-digit",
          hour12: false,
        }),
      );
    } catch {
      formatters.set(tz, null); // unknown zone: browser local, like the driver
    }
  }
  return formatters.get(tz) ?? null;
}

// The selected panel's own zone (panels.timezone). A mode with no zone
// of its own shows the panel's local time, like the driver does; set
// by the page whenever the selected panel (or its zone) changes.
let panelZone: string | null = null;
export function setPanelZone(tz: string | null | undefined) {
  panelZone = tz || null;
}
export function getPanelZone(): string | null {
  return panelZone;
}

/**
 * Offset (ms) to add to UTC to get wall-clock time in `tz`; null = the
 * selected panel's zone, else the browser's.
 */
export function zoneOffsetMs(tz: string | null | undefined, at: Date = new Date()): number {
  const local = -at.getTimezoneOffset() * 60_000;
  tz = tz || panelZone;
  if (!tz) return local;
  const fmt = formatter(tz);
  if (!fmt) return local;
  const parts: Record<string, string> = {};
  for (const p of fmt.formatToParts(at)) parts[p.type] = p.value;
  const wall = Date.UTC(
    Number(parts.year),
    Number(parts.month) - 1,
    Number(parts.day),
    Number(parts.hour) % 24,
    Number(parts.minute),
    Number(parts.second),
  );
  const offset = wall - Math.floor(at.getTime() / 1000) * 1000;
  return Number.isFinite(offset) ? offset : local;
}

/** Wall-clock time for a precomputed zone offset. */
export function localTimeAt(offsetMs: number, nowMs: number = Date.now()): LocalTime {
  const d = new Date(nowMs + offsetMs);
  return {
    hour: d.getUTCHours(),
    minute: d.getUTCMinutes(),
    second: d.getUTCSeconds(),
    millis: d.getUTCMilliseconds(),
  };
}

/** Sample the current wall-clock time in `tz` (null = browser local). */
export function sampleLocalTime(tz: string | null | undefined): LocalTime {
  return localTimeAt(zoneOffsetMs(tz));
}
