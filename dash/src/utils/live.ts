"use client";

/**
 * Live layers: reactions ("overlays") and finger doodles that play on a
 * panel over whatever scene it shows.
 *
 * Everything here rides Supabase Realtime **Broadcast** on the topic
 * the driver already listens to (`driver:<panel id>`). Broadcast never
 * touches Postgres: no `panels` write, no `last_updated` bump, so no
 * driver probe/re-download and no dash refetch. A reaction is one
 * ~100-byte message; a doodle stroke batch (every 50 ms while drawing)
 * a little more. Missed messages (panel offline) are simply lost,
 * which is fine for something this ephemeral.
 *
 * The wire shapes mirror `display_core::overlay::{OverlayEvent,
 * DoodleStroke}`; keep them in sync.
 */

import type { RealtimeChannel } from "@supabase/supabase-js";
import { useEffect, useState } from "react";

import { realtimeClient, SUPABASE_REST } from "@/utils/actions";

/* ─── reactions ───────────────────────────────────────────────────── */

export type OverlayKind =
  | "hearts"
  | "confetti"
  | "fireworks"
  | "sparkle"
  | "smile"
  | "ping"
  | "ripple"
  | "toast";

export type Rgb = { r: number; g: number; b: number };

export type OverlayEvent = {
  kind: OverlayKind;
  color?: Rgb;
  text?: string;
  seed: number;
  x?: number;
  y?: number;
};

/** Longest toast text; mirrors display_core::overlay::MAX_TEXT. */
export const MAX_OVERLAY_TEXT = 40;

export const OVERLAYS: readonly {
  kind: OverlayKind;
  label: string;
  /** Desktop hotkey while the reaction bar has focus. */
  key: string;
}[] = [
  { kind: "hearts", label: "Hearts", key: "1" },
  { kind: "confetti", label: "Confetti", key: "2" },
  { kind: "fireworks", label: "Fireworks", key: "3" },
  { kind: "sparkle", label: "Sparkle", key: "4" },
  { kind: "smile", label: "Smile", key: "5" },
  { kind: "ripple", label: "Ripple", key: "6" },
  { kind: "ping", label: "Ping", key: "7" },
];

const KINDS = new Set<string>([...OVERLAYS.map((o) => o.kind), "toast"]);

export const overlayLabel = (kind: OverlayKind) =>
  kind === "toast" ? "A message" : (OVERLAYS.find((o) => o.kind === kind)?.label ?? kind);

/** Approximate on-panel length, for UI timers (mirrors duration_steps). */
export function overlayDurationMs(e: Pick<OverlayEvent, "kind" | "text">): number {
  const base: Record<OverlayKind, number> = {
    hearts: 220,
    confetti: 220,
    fireworks: 250,
    sparkle: 190,
    smile: 190,
    ping: 330,
    ripple: 160,
    toast: 0,
  };
  const w = (e.text?.length ?? 0) * 6;
  const text = !e.text ? 0 : w <= 62 ? 180 : ((64 + w) * 3) / 2 + 24;
  return (Math.min(900, Math.max(30, base[e.kind], text)) * 1000) / 60;
}

function sanitizeText(t: string | undefined): string | undefined {
  if (!t) return undefined;
  const clean = t
    .replace(/[^\x20-\x7e]/g, "?")
    .slice(0, MAX_OVERLAY_TEXT)
    .trim();
  return clean || undefined;
}

function isOverlayEvent(v: unknown): v is OverlayEvent {
  return (
    typeof v === "object" &&
    v !== null &&
    typeof (v as { kind?: unknown }).kind === "string" &&
    KINDS.has((v as { kind: string }).kind)
  );
}

/* ─── doodle model (mirror of display_core::overlay::DoodleCanvas) ─ */

export const DOODLE_HOLD_MS = 30_000;
export const DOODLE_FADE_MS = 4_000;
export const DOODLE_SIZE = 64;

export type DoodleStroke = {
  seq: number;
  c: [number, number, number];
  w: number;
  p: number[];
  cont?: boolean;
  clear?: boolean;
};

export function doodleAlpha(msSinceLastStroke: number): number {
  if (msSinceLastStroke <= DOODLE_HOLD_MS) return 255;
  const into = msSinceLastStroke - DOODLE_HOLD_MS;
  return into >= DOODLE_FADE_MS ? 0 : Math.floor(255 - (into * 255) / DOODLE_FADE_MS);
}

export class DoodleModel {
  readonly px = new Uint8Array(DOODLE_SIZE * DOODLE_SIZE * 3);
  lit = false;
  revision = 0;
  lastStroke: number | null = null;
  private lastPoint: [number, number] | null = null;
  private lastSeq: number | null = null;

  apply(s: DoodleStroke, now: number) {
    this.revision++;
    this.lastStroke = now;
    if (s.clear) this.clear(false);
    const joined = !!s.cont && this.lastSeq !== null && this.lastSeq + 1 === s.seq;
    this.lastSeq = s.seq;
    const pts: [number, number][] = [];
    for (let i = 0; i + 1 < s.p.length && pts.length < 256; i += 2) {
      pts.push([clamp63(s.p[i]), clamp63(s.p[i + 1])]);
    }
    if (pts.length === 0) {
      if (!s.cont) this.lastPoint = null;
      return;
    }
    const c = s.c ?? [255, 138, 44];
    const w = Math.max(1, Math.min(3, Math.round(s.w || 1)));
    let prev = joined && this.lastPoint ? this.lastPoint : pts[0];
    for (const p of pts) {
      line(prev, p, (x, y) => this.stamp(x, y, w, c));
      prev = p;
    }
    this.lastPoint = prev;
    if (c[0] || c[1] || c[2]) this.lit = true;
  }

  clear(bump = true) {
    this.px.fill(0);
    this.lit = false;
    this.lastPoint = null;
    if (bump) this.revision++;
  }

  /** Current opacity; wipes the layer once fully faded. */
  alpha(now: number): number {
    if (!this.lit || this.lastStroke === null) return 0;
    const a = doodleAlpha(now - this.lastStroke);
    if (a === 0) {
      this.clear();
      this.lastStroke = null;
    }
    return a;
  }

  private stamp(x: number, y: number, w: number, c: [number, number, number]) {
    const off = Math.floor((w - 1) / 2);
    for (let yy = y - off; yy < y - off + w; yy++) {
      for (let xx = x - off; xx < x - off + w; xx++) {
        if (xx < 0 || yy < 0 || xx > 63 || yy > 63) continue;
        const i = (yy * DOODLE_SIZE + xx) * 3;
        this.px[i] = c[0];
        this.px[i + 1] = c[1];
        this.px[i + 2] = c[2];
      }
    }
  }
}

const clamp63 = (v: number) => Math.max(0, Math.min(63, Math.round(Number(v) || 0)));

function line(
  [x0, y0]: [number, number],
  [x1, y1]: [number, number],
  plot: (x: number, y: number) => void,
) {
  const dx = Math.abs(x1 - x0);
  const dy = -Math.abs(y1 - y0);
  const sx = x0 < x1 ? 1 : -1;
  const sy = y0 < y1 ? 1 : -1;
  let err = dx + dy;
  for (;;) {
    plot(x0, y0);
    if (x0 === x1 && y0 === y1) break;
    const e2 = 2 * err;
    if (e2 >= dy) {
      err += dy;
      x0 += sx;
    }
    if (e2 <= dx) {
      err += dx;
      y0 += sy;
    }
  }
}

/* ─── local bus (preview + UI listen here) ───────────────────────── */

export type LiveListener = {
  overlay?: (e: OverlayEvent, from: "me" | "remote") => void;
  doodle?: () => void;
};

const listeners = new Map<string, Set<LiveListener>>();
const doodles = new Map<string, DoodleModel>();

export function doodleFor(panelId: string): DoodleModel {
  let d = doodles.get(panelId);
  if (!d) {
    d = new DoodleModel();
    doodles.set(panelId, d);
  }
  return d;
}

export function onLive(panelId: string, l: LiveListener): () => void {
  let set = listeners.get(panelId);
  if (!set) {
    set = new Set();
    listeners.set(panelId, set);
  }
  set.add(l);
  return () => {
    set.delete(l);
  };
}

const emitOverlay = (panelId: string, e: OverlayEvent, from: "me" | "remote") =>
  listeners.get(panelId)?.forEach((l) => l.overlay?.(e, from));
const emitDoodle = (panelId: string) => listeners.get(panelId)?.forEach((l) => l.doodle?.());

/* ─── the channel ─────────────────────────────────────────────────── */

const topic = (panelId: string) => `driver:${panelId}`;
const joined = new Map<string, RealtimeChannel>();

/**
 * One shared, ref-counted channel per panel. realtime-js's `channel()`
 * hands back any registered channel with the same topic — including
 * one still mid-leave after an async `removeChannel` — and
 * `.subscribe()` on that is a no-op whose callback never fires. A quick
 * A → B → A panel switch (or StrictMode's double mount) then left the
 * live channel dead and every doodle batch on REST. So: reuse the live
 * channel across remounts, release it only after a short grace period
 * once the last user leaves, and never open a topic until its previous
 * leave has finished. (The topic can't be made unique like
 * useRealtimeRevalidation's: the driver listens on `driver:<id>`.)
 */
type SharedChannel = {
  ch: RealtimeChannel | null;
  refs: number;
  up: boolean;
  subs: Set<(up: boolean) => void>;
  releaseTimer: ReturnType<typeof setTimeout> | null;
};
const shared = new Map<string, SharedChannel>();
const leaving = new Map<string, Promise<unknown>>();
const RELEASE_GRACE_MS = 2_000;

function markUp(panelId: string, entry: SharedChannel, up: boolean) {
  entry.up = up;
  if (up && entry.ch) joined.set(panelId, entry.ch);
  else joined.delete(panelId);
  entry.subs.forEach((f) => f(up));
}

function leave(panelId: string, ch: RealtimeChannel) {
  const p = realtimeClient.removeChannel(ch).catch(() => {});
  leaving.set(panelId, p);
  void p.finally(() => {
    if (leaving.get(panelId) === p) leaving.delete(panelId);
  });
}

function openShared(panelId: string, entry: SharedChannel) {
  const pending = leaving.get(panelId);
  if (pending) {
    void pending.then(() => {
      if (shared.get(panelId) === entry && !entry.ch) openShared(panelId, entry);
    });
    return;
  }
  // Defensive: a same-topic channel registered elsewhere would be
  // handed back instead of a fresh one. Let it finish leaving first.
  const stale = realtimeClient
    .getChannels()
    .find((c) => c.topic === `realtime:${topic(panelId)}`);
  if (stale) {
    leave(panelId, stale);
    openShared(panelId, entry);
    return;
  }
  const ch = realtimeClient
    .channel(topic(panelId), { config: { broadcast: { self: false, ack: false } } })
    .on("broadcast", { event: "overlay" }, ({ payload }) => {
      if (!isOverlayEvent(payload)) return;
      emitOverlay(panelId, { ...payload, text: sanitizeText(payload.text) }, "remote");
    })
    .on("broadcast", { event: "doodle" }, ({ payload }) => {
      const s = payload as DoodleStroke;
      if (!s || !Array.isArray(s.p)) return;
      doodleFor(panelId).apply(s, Date.now());
      emitDoodle(panelId);
    });
  entry.ch = ch;
  ch.subscribe((status) => {
    if (shared.get(panelId) !== entry || entry.ch !== ch) return;
    if (status === "SUBSCRIBED") markUp(panelId, entry, true);
    else if (status === "CLOSED" || status === "CHANNEL_ERROR" || status === "TIMED_OUT")
      markUp(panelId, entry, false);
  });
}

function acquireChannel(panelId: string, onUp: (up: boolean) => void): () => void {
  let entry = shared.get(panelId);
  if (!entry) {
    entry = { ch: null, refs: 0, up: false, subs: new Set(), releaseTimer: null };
    shared.set(panelId, entry);
    openShared(panelId, entry);
  }
  const e = entry;
  if (e.releaseTimer) {
    clearTimeout(e.releaseTimer);
    e.releaseTimer = null;
  }
  e.refs += 1;
  e.subs.add(onUp);
  onUp(e.up);
  return () => {
    e.subs.delete(onUp);
    e.refs -= 1;
    if (e.refs > 0) return;
    e.releaseTimer = setTimeout(() => {
      if (e.refs > 0 || shared.get(panelId) !== e) return;
      shared.delete(panelId);
      joined.delete(panelId);
      const ch = e.ch;
      e.ch = null;
      if (ch) leave(panelId, ch);
    }, RELEASE_GRACE_MS);
  };
}

/**
 * Join the panel's Broadcast topic while mounted: receive reactions /
 * doodles other people send (so every open dash sees them), and get a
 * websocket to stream our own doodle strokes on. Returns whether the
 * channel is up.
 */
export function useLiveChannel(panelId: string): boolean {
  const [state, setState] = useState({ id: "", up: false });
  useEffect(() => {
    if (!panelId) return;
    return acquireChannel(panelId, (up) => setState({ id: panelId, up }));
  }, [panelId]);
  return state.id === panelId && state.up;
}

/** POST to Realtime's REST broadcast endpoint: one request fans out to every panel. */
async function restBroadcast(panelIds: string[], event: string, payload: unknown) {
  const res = await fetch(`${SUPABASE_REST.url}/realtime/v1/api/broadcast`, {
    method: "POST",
    headers: {
      apikey: SUPABASE_REST.anonKey,
      Authorization: `Bearer ${SUPABASE_REST.anonKey}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({
      messages: panelIds.map((id) => ({ topic: topic(id), event, payload, private: false })),
    }),
  });
  if (!res.ok && res.status !== 202) {
    throw new Error(`broadcast failed: ${res.status} ${res.statusText}`);
  }
}

const randomSeed = () => (Math.random() * 0xffffffff) >>> 0 || 1;

/**
 * Play a reaction on one or more panels. The local previews of those
 * panels start it immediately; the panels a few hundred ms later.
 */
export async function sendOverlay(
  panelIds: string[],
  e: Omit<OverlayEvent, "seed"> & { seed?: number },
): Promise<OverlayEvent> {
  const event: OverlayEvent = {
    ...e,
    text: sanitizeText(e.text),
    seed: e.seed ?? randomSeed(),
  };
  if (!event.text) delete event.text;
  for (const id of panelIds) emitOverlay(id, event, "me");
  await restBroadcast(panelIds, "overlay", event);
  return event;
}

let strokeSeq = Math.floor(Math.random() * 1e6);
export const nextStrokeSeq = () => ++strokeSeq;

/**
 * Stream one doodle batch to a panel: applied to the local model (the
 * preview and sheet draw from it) and sent over the joined websocket,
 * falling back to REST when the channel isn't up.
 */
export function sendStroke(panelId: string, stroke: DoodleStroke) {
  doodleFor(panelId).apply(stroke, Date.now());
  emitDoodle(panelId);
  const ch = joined.get(panelId);
  if (ch) {
    void ch.send({ type: "broadcast", event: "doodle", payload: stroke });
  } else {
    void restBroadcast([panelId], "doodle", stroke).catch((err) =>
      console.warn("doodle stroke not delivered", err),
    );
  }
}

/** Wipe a panel's doodle layer (locally and on the panel). */
export function clearDoodle(panelId: string) {
  sendStroke(panelId, { seq: nextStrokeSeq(), c: [0, 0, 0], w: 1, p: [], clear: true });
  doodleFor(panelId).lit = false;
}
