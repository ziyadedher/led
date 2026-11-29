import type { Mode } from "@/app/scenes/types";
import type { PanelMode } from "@/utils/actions";

/**
 * Modes whose buildFrame samples the wall clock. The preview rebuilds
 * their frame once a second, and their gallery posters aren't cached
 * (they'd show a stale time).
 */
export const TIME_MODES: ReadonlySet<PanelMode> = new Set<PanelMode>([
  "clock",
  "pong",
  "sky",
  "tetris",
  "aquarium",
  "city",
]);

/**
 * For wire frames that take a millisecond local `now` (re-injected
 * every animation frame through the renderer's `setLocalTime`),
 * the IANA zone to sample in (`null` = browser local). `undefined`
 * means the frame takes no per-frame time injection.
 */
export function localTimeZone(mode: Mode): string | null | undefined {
  if ("Tetris" in mode) return mode.Tetris.timezone ?? null;
  if ("Aquarium" in mode) return mode.Aquarium.timezone ?? null;
  if ("City" in mode) return mode.City.timezone ?? null;
  return undefined;
}
