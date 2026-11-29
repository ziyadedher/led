import { COLS, ROWS } from "./wasm";

import type { Mode, WireColor } from "@/app/scenes/types";

/**
 * Lightweight JS approximation of display-core, used ONLY when
 * WebAssembly is unavailable. It is not pixel-exact; the goal is that
 * the preview still shows *your content* (bitmaps, gif frames, text,
 * the time) and a representative look for procedural modes, instead of
 * a dead "preview unavailable" box. Modes it can't approximate return
 * null and the UI shows a labelled placeholder.
 */

type Rgb = { r: number; g: number; b: number };

const N = COLS * ROWS * 4;

/** Whether the fallback frame for this mode changes over time. */
export function fallbackAnimated(mode: Mode): boolean {
  if ("Gif" in mode) return mode.Gif.frames.length > 1;
  if ("Text" in mode)
    return mode.Text.entries.some(
      (e) => e.options.marquee.speed > 0 || "Rainbow" in e.options.color,
    );
  return "Clock" in mode || "Pong" in mode || "Tetris" in mode;
}

/** Render an approximate frame, or null if this mode has no fallback. */
export function fallbackFrame(mode: Mode, tMs: number): Uint8ClampedArray | null {
  const out = new Uint8ClampedArray(N);
  if ("Image" in mode) {
    blit(out, mode.Image.bitmap, mode.Image.width, mode.Image.height);
    return out;
  }
  if ("Gif" in mode) {
    const { frames, width, height, speed } = mode.Gif;
    if (frames.length === 0) return out;
    const total = frames.reduce((a, f) => a + Math.max(20, f.delay_ms), 0);
    let t = (tMs * Math.max(0.05, speed)) % Math.max(1, total);
    let idx = 0;
    for (; idx < frames.length - 1; idx++) {
      t -= Math.max(20, frames[idx].delay_ms);
      if (t < 0) break;
    }
    blit(out, frames[idx].bitmap, width, height);
    return out;
  }
  if ("Text" in mode) {
    const lines = mode.Text.entries.slice(mode.Text.scroll ?? 0, (mode.Text.scroll ?? 0) + 7);
    lines.forEach((e, i) => {
      const speed = e.options.marquee.speed;
      const w = measure(e.text, 8);
      const offset = speed > 0 ? ((tMs / 1000) * speed * 6) % (w + COLS) : 0;
      const x = speed > 0 ? COLS - offset : 1;
      drawText(out, e.text, x, i * 9 + 1, 8, (px) => colorOf(e.options.color, px, tMs));
    });
    return out;
  }
  if ("Clock" in mode) {
    const { now, color, format, show_seconds } = mode.Clock;
    const live = new Date();
    const h = now ? now.hour : live.getHours();
    const m = now ? now.minute : live.getMinutes();
    const hh = format === "H12" ? ((h + 11) % 12) + 1 : h;
    const label = `${String(hh).padStart(2, "0")}:${String(m).padStart(2, "0")}`;
    centerText(out, label, show_seconds ? 22 : 30, 15, color);
    if (show_seconds) {
      centerText(out, String(now?.second ?? live.getSeconds()).padStart(2, "0"), 42, 10, color);
    }
    return out;
  }
  if ("Pong" in mode) {
    const { now, color } = mode.Pong;
    centerText(
      out,
      `${String(now.hour).padStart(2, "0")} ${String(now.minute).padStart(2, "0")}`,
      4,
      10,
      color,
    );
    for (let y = 0; y < ROWS; y += 4) set(out, 32, y, color);
    for (let y = 26; y < 38; y++) {
      set(out, 2, y, color);
      set(out, 61, y, color);
    }
    return out;
  }
  if ("Test" in mode) {
    for (let y = 0; y < ROWS; y++)
      for (let x = 0; x < COLS; x++) {
        const p = mode.Test.pattern;
        if (p === "ColorBars") {
          const bars: Rgb[] = [
            { r: 255, g: 255, b: 255 },
            { r: 255, g: 255, b: 0 },
            { r: 0, g: 255, b: 255 },
            { r: 0, g: 255, b: 0 },
            { r: 255, g: 0, b: 255 },
            { r: 255, g: 0, b: 0 },
            { r: 0, g: 0, b: 255 },
            { r: 20, g: 20, b: 20 },
          ];
          set(out, x, y, bars[Math.floor(x / 8)]);
        } else if (p === "Gradient") {
          set(out, x, y, { r: x * 4, g: y * 4, b: 255 - x * 4 });
        } else if (((x >> 3) + (y >> 3)) % 2 === 0) {
          set(out, x, y, { r: 255, g: 255, b: 255 });
        }
      }
    return out;
  }
  if ("Life" in mode) {
    const { cells, lattice_width: w, color } = mode.Life;
    for (let i = 0; i < cells.length; i++)
      if (cells[i]) set(out, i % w, Math.floor(i / w), color);
    return out;
  }
  if ("Plasma" in mode || "Warp" in mode || "Fx" in mode) {
    const palette = (("Plasma" in mode
      ? mode.Plasma.palette
      : "Warp" in mode
        ? mode.Warp.palette
        : mode.Fx.palette) ?? "Ember") as string;
    const stops = PALETTES[palette] ?? PALETTES.Ember;
    for (let y = 0; y < ROWS; y++)
      for (let x = 0; x < COLS; x++) {
        const v =
          Math.sin(x / 7) + Math.sin(y / 5) + Math.sin((x + y) / 9) + Math.sin(Math.hypot(x - 32, y - 32) / 6);
        set(out, x, y, ramp(stops, (v + 4) / 8));
      }
    return out;
  }
  if ("Fire" in mode) {
    const stops = [
      { r: 0, g: 0, b: 0 },
      { r: 120, g: 10, b: 0 },
      { r: 255, g: 90, b: 10 },
      { r: 255, g: 210, b: 90 },
    ];
    for (let y = 0; y < ROWS; y++)
      for (let x = 0; x < COLS; x++) {
        const n = hash(x, y) * 0.25 + Math.sin(x / 3) * 0.08;
        set(out, x, y, ramp(stops, Math.max(0, (y / ROWS) * 1.2 - 0.25 + n)));
      }
    return out;
  }
  if ("Lava" in mode) {
    const { color, glow } = mode.Lava;
    for (let y = 0; y < ROWS; y++)
      for (let x = 0; x < COLS; x++) {
        const f =
          30 / Math.hypot(x - 20, y - 18) + 26 / Math.hypot(x - 42, y - 40) + 20 / Math.hypot(x - 28, y - 52);
        set(out, x, y, f > 3 ? color : glow);
      }
    return out;
  }
  if ("Rain" in mode || "Starfield" in mode || "Swarm" in mode) {
    const color =
      "Rain" in mode ? mode.Rain.color : "Starfield" in mode ? mode.Starfield.color : mode.Swarm.color;
    for (let x = 0; x < COLS; x++) {
      if ("Rain" in mode) {
        if (hash(x, 1) > 0.55) continue;
        const head = Math.floor(hash(x, 2) * ROWS);
        for (let k = 0; k < 12; k++) {
          const y = head - k;
          if (y >= 0) set(out, x, y, scale(color, 1 - k / 12));
        }
      } else {
        for (let y = 0; y < ROWS; y++) if (hash(x, y) > 0.97) set(out, x, y, color);
      }
    }
    return out;
  }
  if ("Sky" in mode) {
    const { color } = mode.Sky;
    for (let y = 0; y < ROWS; y++)
      for (let x = 0; x < COLS; x++)
        if (Math.hypot(x - 32, y - 32) < 22) set(out, x, y, scale(color, 0.6 + 0.4 * ((64 - x) / 64)));
    return out;
  }
  if ("Shapes" in mode) {
    const { color } = mode.Shapes;
    const pts = [
      [16, 22], [40, 14], [50, 34], [26, 42],
    ];
    for (let i = 0; i < 4; i++) {
      const [x0, y0] = pts[i];
      const [x1, y1] = pts[(i + 1) % 4];
      line(out, x0, y0, x1, y1, color);
      line(out, x0, y0 + 12, x1, y1 + 12, color);
      line(out, x0, y0, x0, y0 + 12, color);
    }
    return out;
  }
  if ("Tetris" in mode) {
    const { now, format, palette, color } = mode.Tetris;
    const live = new Date();
    const h = now ? now.hour : live.getHours();
    const m = now ? now.minute : live.getMinutes();
    const hh = format === "H12" ? ((h + 11) % 12) + 1 : h;
    const label = `${String(hh).padStart(2, "0")}:${String(m).padStart(2, "0")}`;
    const stops = palette === "Mono" ? [color, color] : TETRIS_STOPS[palette] ?? TETRIS_STOPS.Classic;
    const w = measure(label, 16);
    drawText(out, label, Math.floor((COLS - w) / 2), 22, 16, (x) => ramp(stops, x / COLS));
    for (let x = 0; x < COLS; x++) set(out, x, 46, { r: 40, g: 40, b: 48 });
    return out;
  }
  if ("Fireworks" in mode) {
    const stops = PALETTES[mode.Fireworks.palette === "Neon" ? "Aurora" : mode.Fireworks.palette === "Gold" ? "Ember" : "Rainbow"];
    const bursts = [
      [18, 16, 11],
      [44, 22, 13],
      [30, 36, 8],
    ];
    bursts.forEach(([cx, cy, r], bi) => {
      const c = ramp(stops, (bi + 0.5) / bursts.length);
      for (let k = 0; k < 18; k++) {
        const a = (k / 18) * Math.PI * 2;
        for (let d = r * 0.4; d <= r; d += 1.5) set(out, cx + Math.cos(a) * d, cy + Math.sin(a) * d, scale(c, d / r));
      }
    });
    if (mode.Fireworks.ground)
      for (let x = 0; x < COLS; x++) {
        const top = 56 + Math.round(3 * Math.sin(x / 9) + 2 * Math.sin(x / 4));
        for (let y = top; y < ROWS; y++) set(out, x, y, { r: 8, g: 6, b: 14 });
      }
    return out;
  }
  if ("Aquarium" in mode) {
    const deep = mode.Aquarium.theme === "Deep";
    const top = deep ? { r: 2, g: 8, b: 30 } : mode.Aquarium.theme === "Lagoon" ? { r: 30, g: 170, b: 190 } : { r: 20, g: 90, b: 180 };
    const bottom = deep ? { r: 0, g: 2, b: 10 } : { r: 5, g: 30, b: 80 };
    for (let y = 0; y < ROWS; y++)
      for (let x = 0; x < COLS; x++) set(out, x, y, ramp([top, bottom], y / ROWS));
    for (let x = 0; x < COLS; x++)
      for (let y = 58 + Math.round(Math.sin(x / 6)); y < ROWS; y++) set(out, x, y, { r: 190, g: 160, b: 100 });
    const fishColors: Rgb[] = [
      { r: 255, g: 140, b: 30 },
      { r: 255, g: 230, b: 60 },
      { r: 90, g: 200, b: 255 },
      { r: 255, g: 90, b: 140 },
    ];
    for (let i = 0; i < Math.min(12, mode.Aquarium.fish); i++) {
      const fx = 6 + Math.floor(hash(i, 3) * 50);
      const fy = 8 + Math.floor(hash(i, 7) * 42);
      const c = fishColors[i % fishColors.length];
      for (let dx = 0; dx < 5; dx++) for (let dy = -1; dy <= 1; dy++) if (dx > 0 || dy === 0) set(out, fx + dx, fy + dy, c);
      set(out, fx - 1, fy - 1, c);
      set(out, fx - 1, fy + 1, c);
    }
    return out;
  }
  if ("City" in mode) {
    const { seed, theme } = mode.City;
    const sky = theme === "Neon" ? [{ r: 30, g: 0, b: 50 }, { r: 90, g: 10, b: 90 }] : theme === "Snow" ? [{ r: 10, g: 14, b: 30 }, { r: 40, g: 50, b: 80 }] : [{ r: 2, g: 4, b: 20 }, { r: 20, g: 24, b: 60 }];
    const lit = theme === "Neon" ? { r: 255, g: 60, b: 200 } : { r: 255, g: 200, b: 110 };
    for (let y = 0; y < ROWS; y++) for (let x = 0; x < COLS; x++) set(out, x, y, ramp(sky, y / ROWS));
    for (let x = 0; x < COLS; x++) if (hash(x, seed % 997) > 0.9) set(out, x, Math.floor(hash(seed, x) * 24), { r: 200, g: 200, b: 220 });
    let x = 0;
    for (let b = 0; x < COLS; b++) {
      const w = 5 + Math.floor(hash(b, seed) * 7);
      const top = 22 + Math.floor(hash(seed, b) * 26);
      for (let bx = x; bx < Math.min(COLS, x + w - 1); bx++)
        for (let y = top; y < ROWS; y++) {
          const isLit = (bx - x) % 2 === 1 && (y - top) % 3 === 1 && hash(bx, y + seed) > 0.55;
          set(out, bx, y, isLit ? lit : { r: 8, g: 8, b: 14 });
        }
      if (theme === "Snow") for (let bx = x; bx < Math.min(COLS, x + w - 1); bx++) set(out, bx, top, { r: 230, g: 235, b: 255 });
      x += w;
    }
    return out;
  }
  if ("Maze" in mode) {
    const stops = mode.Maze.palette === "Ice" ? PALETTES.Ocean : mode.Maze.palette === "Ember" ? PALETTES.Ember : PALETTES.Rainbow;
    // Binary-tree maze on a 31×31 grid of 2px cells (1px walls).
    for (let cy = 0; cy < 31; cy++)
      for (let cx = 0; cx < 31; cx++) {
        const c = ramp(stops, (cx + cy) / 62);
        const px = 1 + cx * 2;
        const py = 1 + cy * 2;
        set(out, px, py, c);
        const north = cy > 0 && (cx === 30 || hash(cx, cy) < 0.5);
        if (north) set(out, px, py - 1, c);
        else if (cx < 30) set(out, px + 1, py, c);
      }
    return out;
  }
  if ("Sort" in mode) {
    const stops = mode.Sort.palette === "Ice" ? PALETTES.Ocean : mode.Sort.palette === "Ember" ? PALETTES.Ember : PALETTES.Rainbow;
    for (let x = 0; x < COLS; x++) {
      // Left half sorted, right half still shuffled.
      const v = x < 32 ? x : Math.floor(hash(x, 11) * 64);
      const c = ramp(stops, v / 64);
      if (mode.Sort.style === "Dots") set(out, x, 63 - v, c);
      else for (let y = 63 - v; y < ROWS; y++) set(out, x, y, c);
    }
    return out;
  }
  return null;
}

const TETRIS_STOPS: Record<string, Rgb[]> = {
  Classic: [
    { r: 0, g: 240, b: 240 },
    { r: 240, g: 240, b: 0 },
    { r: 160, g: 0, b: 240 },
    { r: 0, g: 240, b: 0 },
    { r: 240, g: 0, b: 0 },
  ],
  Neon: [
    { r: 255, g: 40, b: 200 },
    { r: 40, g: 255, b: 230 },
    { r: 180, g: 255, b: 40 },
  ],
  Pastel: [
    { r: 255, g: 180, b: 200 },
    { r: 180, g: 220, b: 255 },
    { r: 200, g: 255, b: 200 },
  ],
};

/* ── helpers ────────────────────────────────────────────────────── */

const PALETTES: Record<string, Rgb[]> = {
  Ember: [
    { r: 0, g: 0, b: 0 },
    { r: 150, g: 22, b: 2 },
    { r: 255, g: 138, b: 44 },
    { r: 255, g: 220, b: 180 },
  ],
  Phosphor: [
    { r: 0, g: 0, b: 0 },
    { r: 10, g: 130, b: 55 },
    { r: 93, g: 255, b: 169 },
    { r: 226, g: 255, b: 240 },
  ],
  Aurora: [
    { r: 2, g: 3, b: 14 },
    { r: 8, g: 28, b: 96 },
    { r: 18, g: 180, b: 170 },
    { r: 140, g: 92, b: 230 },
  ],
  Ocean: [
    { r: 0, g: 4, b: 16 },
    { r: 0, g: 60, b: 120 },
    { r: 40, g: 170, b: 220 },
    { r: 210, g: 250, b: 255 },
  ],
  Rainbow: [
    { r: 255, g: 0, b: 0 },
    { r: 255, g: 255, b: 0 },
    { r: 0, g: 255, b: 0 },
    { r: 0, g: 255, b: 255 },
    { r: 0, g: 0, b: 255 },
    { r: 255, g: 0, b: 255 },
  ],
};

function ramp(stops: Rgb[], t: number): Rgb {
  const c = Math.max(0, Math.min(0.9999, t)) * (stops.length - 1);
  const i = Math.floor(c);
  const f = c - i;
  const a = stops[i];
  const b = stops[i + 1];
  return { r: a.r + (b.r - a.r) * f, g: a.g + (b.g - a.g) * f, b: a.b + (b.b - a.b) * f };
}

function scale(c: Rgb, k: number): Rgb {
  return { r: c.r * k, g: c.g * k, b: c.b * k };
}

function hash(x: number, y: number): number {
  const s = Math.sin(x * 127.1 + y * 311.7) * 43758.5453;
  return s - Math.floor(s);
}

function set(out: Uint8ClampedArray, x: number, y: number, c: Rgb) {
  x = Math.round(x);
  y = Math.round(y);
  if (x < 0 || y < 0 || x >= COLS || y >= ROWS) return;
  const i = (y * COLS + x) * 4;
  out[i] = c.r;
  out[i + 1] = c.g;
  out[i + 2] = c.b;
  out[i + 3] = 255;
}

function line(out: Uint8ClampedArray, x0: number, y0: number, x1: number, y1: number, c: Rgb) {
  const steps = Math.max(Math.abs(x1 - x0), Math.abs(y1 - y0), 1);
  for (let s = 0; s <= steps; s++) set(out, x0 + ((x1 - x0) * s) / steps, y0 + ((y1 - y0) * s) / steps, c);
}

/** Centre a w×h RGBA bitmap on the panel, like the driver does. */
function blit(out: Uint8ClampedArray, bitmap: number[], w: number, h: number) {
  if (!w || !h || bitmap.length < w * h * 4) return;
  const ox = Math.floor((COLS - w) / 2);
  const oy = Math.floor((ROWS - h) / 2);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const si = (y * w + x) * 4;
      if (bitmap[si + 3] === 0) continue;
      set(out, ox + x, oy + y, { r: bitmap[si], g: bitmap[si + 1], b: bitmap[si + 2] });
    }
}

function colorOf(c: WireColor, x: number, tMs: number): Rgb {
  if ("Rgb" in c) return c.Rgb;
  const hue = ((tMs / 1000) * c.Rainbow.speed * 6 + (c.Rainbow.is_per_letter ? x * 6 : 0)) % 360;
  return hsl(hue);
}

function hsl(h: number): Rgb {
  const f = (n: number) => {
    const k = (n + h / 30) % 12;
    return 255 * (0.5 - 0.5 * Math.max(-1, Math.min(k - 3, 9 - k, 1)));
  };
  return { r: f(0), g: f(8), b: f(4) };
}

let glyphCanvas: HTMLCanvasElement | null = null;
function glyphCtx(): CanvasRenderingContext2D | null {
  if (typeof document === "undefined") return null;
  if (!glyphCanvas) {
    // Size once: re-assigning width/height clears the canvas, which
    // wiped freshly drawn glyphs when measure() ran mid-draw.
    glyphCanvas = document.createElement("canvas");
    glyphCanvas.width = 512;
    glyphCanvas.height = 24;
  }
  return glyphCanvas.getContext("2d", { willReadFrequently: true });
}

function font(px: number) {
  return `700 ${px}px ui-monospace, Menlo, monospace`;
}

function measure(text: string, px: number): number {
  const ctx = glyphCtx();
  if (!ctx) return text.length * px * 0.6;
  ctx.font = font(px);
  return Math.ceil(ctx.measureText(text).width);
}

/** Rasterise text with the browser's font, thresholded to 1-bit LEDs. */
function drawText(
  out: Uint8ClampedArray,
  text: string,
  x0: number,
  y0: number,
  px: number,
  color: (x: number) => Rgb,
) {
  const ctx = glyphCtx();
  if (!ctx) return;
  ctx.clearRect(0, 0, 512, 24);
  ctx.font = font(px);
  ctx.textBaseline = "top";
  ctx.fillStyle = "#fff";
  ctx.fillText(text, 0, 0);
  const w = Math.min(512, measure(text, px) + 1);
  const h = Math.min(24, px + 3);
  const data = ctx.getImageData(0, 0, w, h).data;
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      if (data[(y * w + x) * 4 + 3] < 110) continue;
      const tx = Math.round(x0 + x);
      if (tx < 0 || tx >= COLS) continue;
      set(out, tx, y0 + y, color(tx));
    }
}

function centerText(out: Uint8ClampedArray, text: string, y: number, px: number, c: Rgb) {
  const w = measure(text, px);
  drawText(out, text, Math.floor((COLS - w) / 2), y, px, () => c);
}
