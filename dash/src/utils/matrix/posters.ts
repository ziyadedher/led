"use client";

import { useSyncExternalStore } from "react";

import { fallbackFrame } from "./fallback";
import { posterImage } from "./ledPainter";
import { TIME_MODES } from "./timeModes";
import { COLS, loadWasm, ROWS, wasmSupported } from "./wasm";

import { SCENES } from "@/app/scenes";
import type { Mode } from "@/app/scenes/types";
import type { PanelMode } from "@/utils/actions";
import { LED_ORANGE } from "@/utils/color";

/**
 * Mode-gallery thumbnails ("posters"). Each mode's default scene is
 * rendered ONCE through the real display-core WASM renderer (or the JS
 * fallback when WASM is unavailable), advanced a few seconds so sims
 * have grown, and kept as a 64×64 PNG data URL. Generation is
 * sequential and yields between modes so it never janks input, and
 * results persist in localStorage (except time-of-day modes).
 */

const FLASH_OFF = { is_active: false, on_steps: 0, total_steps: 0 };
const VERSION = "v2";

/** How far (in 60/s steps) to advance before grabbing the poster. */
const STEPS: Partial<Record<PanelMode, number>> = {
  physarum: 900,
  rd: 1500,
  fluid: 600,
  sand: 1200,
  swarm: 400,
  // Maze: deep into the carve; sort: mid-run with the bars half sorted.
  maze: 1500,
  sort: 420,
  fireworks: 260,
  life: 0,
  text: 0,
  image: 0,
  paint: 0,
  gif: 0,
  test: 0,
};
const DEFAULT_STEPS = 150;

/* ── sample content for modes whose default config is empty ──────── */

type Rgb = { r: number; g: number; b: number };

function canvasBitmap(paint: (put: (x: number, y: number, c: Rgb) => void) => void) {
  const bitmap = new Array<number>(COLS * ROWS * 4).fill(0);
  paint((x, y, c) => {
    if (x < 0 || y < 0 || x >= COLS || y >= ROWS) return;
    const i = (y * COLS + x) * 4;
    bitmap[i] = Math.round(c.r);
    bitmap[i + 1] = Math.round(c.g);
    bitmap[i + 2] = Math.round(c.b);
    bitmap[i + 3] = 255;
  });
  return bitmap;
}

/** A small pixel-art sunset — the "your picture" stand-in. */
function sunsetBitmap() {
  return canvasBitmap((put) => {
    for (let y = 0; y < 64; y++) {
      const t = y / 40;
      const sky = {
        r: 40 + 215 * Math.min(1, t),
        g: 20 + 110 * Math.max(0, t - 0.4),
        b: 90 - 60 * Math.min(1, t),
      };
      for (let x = 0; x < 64; x++) {
        const hill = 44 + Math.round(5 * Math.sin(x / 7) + 3 * Math.sin(x / 3.1));
        if (y > hill) put(x, y, { r: 18, g: 10, b: 30 });
        else if (Math.hypot(x - 40, y - 34) < 9) put(x, y, { r: 255, g: 214, b: 120 });
        else put(x, y, sky);
      }
    }
  });
}

/** A chunky pixel heart — the "paint" stand-in. */
function heartBitmap() {
  const art = [
    "..XXX...XXX..",
    ".XXXXX.XXXXX.",
    "XXXXXXXXXXXXX",
    "XXXXXXXXXXXXX",
    "XXXXXXXXXXXXX",
    ".XXXXXXXXXXX.",
    "..XXXXXXXXX..",
    "...XXXXXXX...",
    "....XXXXX....",
    ".....XXX.....",
    "......X......",
  ];
  return canvasBitmap((put) => {
    const s = 4;
    const ox = Math.floor((64 - art[0].length * s) / 2);
    const oy = Math.floor((64 - art.length * s) / 2);
    art.forEach((row, y) =>
      row.split("").forEach((ch, x) => {
        if (ch !== "X") return;
        for (let dy = 0; dy < s - 1; dy++)
          for (let dx = 0; dx < s - 1; dx++)
            put(ox + x * s + dx, oy + y * s + dy, x < 4 && y < 3 ? { r: 255, g: 180, b: 190 } : { r: 255, g: 77, b: 109 });
      }),
    );
  });
}

/** A smiley — the "gif" stand-in. */
function smileyBitmap() {
  return canvasBitmap((put) => {
    for (let y = 0; y < 64; y++)
      for (let x = 0; x < 64; x++) {
        const d = Math.hypot(x - 31.5, y - 31.5);
        if (d < 22) put(x, y, { r: 255, g: 210, b: 60 });
      }
    for (const ex of [24, 39]) for (let y = 22; y < 29; y++) for (let x = ex; x < ex + 3; x++) put(x, y, { r: 40, g: 20, b: 0 });
    for (let x = 20; x < 44; x++) {
      const y = Math.round(36 + 6 * Math.sin(((x - 20) / 24) * Math.PI));
      put(x, y, { r: 40, g: 20, b: 0 });
      put(x, y + 1, { r: 40, g: 20, b: 0 });
    }
  });
}

function randomCells() {
  const cells = new Array<number>(COLS * ROWS);
  let s = 1234567;
  for (let i = 0; i < cells.length; i++) {
    s = (s * 1103515245 + 12345) & 0x7fffffff;
    cells[i] = s % 100 < 26 ? 1 : 0;
  }
  return cells;
}

/** The scene shown on a mode's card (its defaults, or sample content). */
export function sampleScene(mode: PanelMode): Mode {
  switch (mode) {
    case "text":
      return {
        Text: {
          entries: [
            { text: "hello", options: { color: { Rgb: LED_ORANGE }, marquee: { speed: 0 } } },
            {
              text: "world",
              options: { color: { Rainbow: { is_per_letter: true, speed: 16 } }, marquee: { speed: 0 } },
            },
          ],
          scroll: 0,
        },
      };
    case "image":
      return { Image: { width: 64, height: 64, bitmap: sunsetBitmap() } };
    case "paint":
      return { Image: { width: 64, height: 64, bitmap: heartBitmap() } };
    case "gif":
      return {
        Gif: { width: 64, height: 64, speed: 1, frames: [{ bitmap: smileyBitmap(), delay_ms: 100 }] },
      };
    case "life":
      return {
        Life: { color: { r: 0x5d, g: 0xff, b: 0xa9 }, lattice_width: 64, lattice_height: 64, cells: randomCells() },
      };
    default: {
      const s = SCENES[mode];
      return s.buildFrame(s.parse(undefined), {
        message: "",
        color: { mode: "rgb", rgb: LED_ORANGE },
        marqueeSpeed: 0,
        lifeScene: { color: LED_ORANGE, lattice_width: 64, lattice_height: 64, cells: [] },
      });
    }
  }
}

export function sceneJson(mode: Mode): string {
  return JSON.stringify({
    mode,
    panel: { is_paused: false, is_off: false, brightness: 1, flash: FLASH_OFF },
  });
}

/* ── store ────────────────────────────────────────────────────────── */

type PosterState = string | "none";
const posters = new Map<PanelMode, PosterState>();
const listeners = new Set<() => void>();
let snapshot = new Map(posters);
const emit = () => {
  snapshot = new Map(posters);
  listeners.forEach((l) => l());
};

// Engine in the key: approximate (no-WASM) posters must never be served
// to a browser that can render the real thing, and vice versa.
const storageKey = (m: PanelMode) =>
  `led:poster:${VERSION}:${wasmSupported() ? "wasm" : "js"}:${m}`;

function readStored(m: PanelMode): string | null {
  if (TIME_MODES.has(m)) return null;
  try {
    return window.localStorage.getItem(storageKey(m));
  } catch {
    return null;
  }
}

function store(m: PanelMode, url: string | null) {
  posters.set(m, url ?? "none");
  if (url && !TIME_MODES.has(m)) {
    try {
      window.localStorage.setItem(storageKey(m), url);
    } catch {
      /* quota / private mode: in-memory only */
    }
  }
  emit();
}

let queue: PanelMode[] = [];
let running = false;

const yieldToBrowser = () =>
  new Promise<void>((resolve) => {
    const ric = (window as unknown as { requestIdleCallback?: (cb: () => void, o?: object) => void })
      .requestIdleCallback;
    if (ric) ric(() => resolve(), { timeout: 400 });
    else setTimeout(resolve, 30);
  });

async function pump() {
  if (running) return;
  running = true;
  try {
    const mod = await loadWasm();
    while (queue.length) {
      const m = queue.shift()!;
      if (posters.has(m)) continue;
      const cached = readStored(m);
      if (cached) {
        store(m, cached);
        continue;
      }
      await yieldToBrowser();
      const scene = sampleScene(m);
      let pixels: ArrayLike<number> | null = null;
      if (mod) {
        try {
          const r = new mod.Renderer(COLS, ROWS);
          r.setSceneJson(sceneJson(scene));
          let t = 0;
          pixels = r.tick(t);
          const ticks = Math.ceil((STEPS[m] ?? DEFAULT_STEPS) / 15);
          for (let i = 0; i < ticks; i++) {
            t += 250;
            pixels = r.tick(t);
            // Long sims: yield mid-way so a slow phone stays responsive.
            if (i % 20 === 19) await yieldToBrowser();
          }
          r.free();
        } catch (err) {
          console.error(`poster render failed for ${m}`, err);
          pixels = null;
        }
      } else {
        pixels = fallbackFrame(scene, 0);
      }
      store(m, pixels ? posterImage(pixels) : null);
    }
  } finally {
    running = false;
  }
}

/** Queue poster generation for these modes (no-op for ones already done). */
export function ensurePosters(modes: PanelMode[]) {
  if (typeof window === "undefined") return;
  for (const m of modes) if (!posters.has(m) && !queue.includes(m)) queue.push(m);
  void pump();
}

const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => listeners.delete(l);
};
const EMPTY = new Map<PanelMode, PosterState>();

/** All posters generated so far (re-renders as new ones land). */
export function usePosters(): Map<PanelMode, PosterState> {
  return useSyncExternalStore(
    subscribe,
    () => snapshot,
    () => EMPTY,
  );
}

export { wasmSupported };
