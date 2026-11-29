import { COLS, ROWS } from "./wasm";

/**
 * Draws a 64×64 RGBA frame as a physical LED matrix, cheaply.
 *
 * The previous painter issued up to ~12k path fills + 8k colour-string
 * allocations per frame on the main thread. This one does one 4096-px
 * typed-array copy and five drawImage calls, no matter how lit the
 * scene is:
 *
 *   1. substrate  — cached: black board + faint unlit LED dots
 *   2. pixels     — the frame put into a 64×64 canvas, upscaled with
 *                   nearest-neighbour (unlit pixels are transparent so
 *                   the unlit dots show through)
 *   3. mask       — cached: opaque board with LED-shaped holes, which
 *                   carves the upscaled pixels into separate chips
 *   4/5. bloom    — the same 64×64 (and a 16×16 downsample) upscaled
 *                   with smoothing and added on top ("lighter"), so
 *                   bright LEDs spill light into the gaps like the
 *                   real panel does
 *
 * The LED pitch is an integer number of DEVICE pixels, so the grid is
 * crisp at any size and DPR; the canvas grows with its container (no
 * more 322px cap).
 */
export class LedPainter {
  private readonly canvas: HTMLCanvasElement;
  private ctx: CanvasRenderingContext2D | null;
  private readonly src: HTMLCanvasElement;
  private readonly srcCtx: CanvasRenderingContext2D | null;
  private readonly img: ImageData | null;
  private readonly bloom: HTMLCanvasElement;
  private readonly bloomCtx: CanvasRenderingContext2D | null;
  private substrate: HTMLCanvasElement | null = null;
  private mask: HTMLCanvasElement | null = null;
  private size = 0;
  private pitch = 0;

  constructor(canvas: HTMLCanvasElement) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d");
    this.src = document.createElement("canvas");
    this.src.width = COLS;
    this.src.height = ROWS;
    this.srcCtx = this.src.getContext("2d");
    this.img = this.srcCtx ? this.srcCtx.createImageData(COLS, ROWS) : null;
    this.bloom = document.createElement("canvas");
    this.bloom.width = 16;
    this.bloom.height = 16;
    this.bloomCtx = this.bloom.getContext("2d");
  }

  /** Re-acquire the context after a GPU context loss/restore. */
  restore() {
    this.ctx = this.canvas.getContext("2d");
  }

  /**
   * Size the canvas to fit `cssMax` CSS px at `dpr`. Returns the CSS
   * size actually used (a whole number of device px per LED).
   */
  resize(cssMax: number, dpr: number): number {
    const pitch = Math.max(2, Math.floor((cssMax * dpr) / COLS));
    const size = pitch * COLS;
    if (pitch !== this.pitch) {
      this.pitch = pitch;
      this.size = size;
      this.canvas.width = size;
      this.canvas.height = size;
      this.buildLayers();
    }
    const css = size / dpr;
    this.canvas.style.width = `${css}px`;
    this.canvas.style.height = `${css}px`;
    return css;
  }

  private buildLayers() {
    const { size, pitch } = this;
    const led = Math.max(1, Math.round(pitch * 0.72));
    const inset = (pitch - led) / 2;
    const radius = Math.min(led / 2, Math.max(0.5, led * 0.22));

    const holes = (c: CanvasRenderingContext2D) => {
      c.beginPath();
      for (let y = 0; y < ROWS; y++) {
        for (let x = 0; x < COLS; x++) {
          const px = x * pitch + inset;
          const py = y * pitch + inset;
          if (radius > 0.6 && typeof c.roundRect === "function") {
            c.roundRect(px, py, led, led, radius);
          } else {
            c.rect(px, py, led, led);
          }
        }
      }
    };

    const substrate = document.createElement("canvas");
    substrate.width = size;
    substrate.height = size;
    const s = substrate.getContext("2d");
    if (s) {
      s.fillStyle = "#140c18";
      s.fillRect(0, 0, size, size);
      s.fillStyle = "rgba(255,255,255,0.05)";
      holes(s);
      s.fill();
    }

    const mask = document.createElement("canvas");
    mask.width = size;
    mask.height = size;
    const m = mask.getContext("2d");
    if (m) {
      m.fillStyle = "#140c18";
      m.fillRect(0, 0, size, size);
      m.globalCompositeOperation = "destination-out";
      m.fillStyle = "#000";
      holes(m);
      m.fill();
    }

    this.substrate = substrate;
    this.mask = mask;
  }

  /** Paint one frame. `pixels` = 64×64 RGBA, or null for the unlit board. */
  draw(pixels: ArrayLike<number> | null, { glow = true } = {}) {
    const ctx = this.ctx;
    if (!ctx || !this.substrate || !this.mask) return;
    const { size } = this;
    ctx.globalCompositeOperation = "source-over";
    ctx.globalAlpha = 1;
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(this.substrate, 0, 0);
    if (!pixels || !this.img || !this.srcCtx) return;

    const d = this.img.data;
    let lit = false;
    for (let i = 0; i < COLS * ROWS * 4; i += 4) {
      const r = pixels[i];
      const g = pixels[i + 1];
      const b = pixels[i + 2];
      d[i] = r;
      d[i + 1] = g;
      d[i + 2] = b;
      const on = r | g | b;
      d[i + 3] = on ? 255 : 0;
      if (on) lit = true;
    }
    if (!lit) return;
    this.srcCtx.putImageData(this.img, 0, 0);

    ctx.drawImage(this.src, 0, 0, size, size);
    ctx.drawImage(this.mask, 0, 0);

    if (!glow) return;
    ctx.globalCompositeOperation = "lighter";
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = "high";
    ctx.globalAlpha = 0.28;
    ctx.drawImage(this.src, 0, 0, size, size);
    if (this.bloomCtx) {
      this.bloomCtx.clearRect(0, 0, 16, 16);
      this.bloomCtx.imageSmoothingEnabled = true;
      this.bloomCtx.drawImage(this.src, 0, 0, 16, 16);
      const spill = this.pitch * 3;
      ctx.globalAlpha = 0.32;
      ctx.drawImage(this.bloom, -spill, -spill, size + spill * 2, size + spill * 2);
    }
    ctx.globalAlpha = 1;
    ctx.globalCompositeOperation = "source-over";
  }
}

/**
 * Bake a 64×64 RGBA frame into a small LED-look thumbnail (3 px pitch,
 * with glow) and encode it as a data URL. Baking the dots in avoids
 * the moiré a CSS dot-mask produces at fractional thumbnail sizes.
 * WebP where supported (~10 KB), PNG otherwise.
 */
export function posterImage(pixels: ArrayLike<number>): string | null {
  const c = document.createElement("canvas");
  const painter = new LedPainter(c);
  painter.resize(COLS * 3, 1);
  painter.draw(pixels);
  try {
    return c.toDataURL("image/webp", 0.86);
  } catch {
    return null;
  }
}
