"use client";

import { useEffect, useRef, useState } from "react";

import { Sheet } from "./Sheet";
import { FOCUS_RING } from "./ui";

import { panels, type PanelIndexRow } from "@/utils/actions";
import {
  clearDoodle,
  DOODLE_SIZE,
  doodleFor,
  nextStrokeSeq,
  onLive,
  sendStroke,
} from "@/utils/live";
import { pushToast, runWrite } from "@/utils/toast";

const INKS: { label: string; rgb: [number, number, number] }[] = [
  { label: "Amber", rgb: [255, 138, 44] },
  { label: "Rose", rgb: [255, 77, 109] },
  { label: "Sun", rgb: [255, 224, 102] },
  { label: "Lime", rgb: [166, 226, 46] },
  { label: "Cyan", rgb: [77, 224, 224] },
  { label: "Azure", rgb: [77, 163, 255] },
  { label: "Violet", rgb: [160, 77, 255] },
  { label: "White", rgb: [255, 255, 255] },
];
const ERASER: [number, number, number] = [0, 0, 0];

/** Points are batched and sent this often while the finger moves. */
const FLUSH_MS = 50;

/**
 * Live finger-drawing onto a panel. Every stroke streams over Realtime
 * Broadcast as you draw and appears on the panel over the current
 * scene (dimmed underneath); it fades 30 s after you stop. Nothing is
 * saved unless you tap "Save as painting", which writes it once as the
 * panel's paint mode.
 *
 * Pure canvas + pointer events: no WebAssembly needed, so this is the
 * most capable control on browsers without it.
 */
export function DoodleSheet({
  open,
  onClose,
  panel,
}: {
  open: boolean;
  onClose: () => void;
  panel: PanelIndexRow;
}) {
  const [ink, setInk] = useState(INKS[0].rgb);
  const [size, setSize] = useState(2);
  const [saving, setSaving] = useState(false);
  const [hasInk, setHasInk] = useState(() => doodleFor(panel.id).lit);
  const canvasRef = useRef<HTMLCanvasElement>(null);

  // Redraw from the shared model (our strokes, other people's, fade).
  useEffect(() => {
    if (!open) return;
    let raf = 0;
    const draw = () => {
      raf = 0;
      const c = canvasRef.current;
      const ctx = c?.getContext("2d");
      if (!c || !ctx) return;
      const model = doodleFor(panel.id);
      const alpha = model.alpha(Date.now());
      const img = ctx.createImageData(DOODLE_SIZE, DOODLE_SIZE);
      for (let i = 0, j = 0; j < model.px.length; i += 4, j += 3) {
        img.data[i] = model.px[j];
        img.data[i + 1] = model.px[j + 1];
        img.data[i + 2] = model.px[j + 2];
        img.data[i + 3] = model.px[j] | model.px[j + 1] | model.px[j + 2] ? alpha : 0;
      }
      ctx.clearRect(0, 0, DOODLE_SIZE, DOODLE_SIZE);
      ctx.putImageData(img, 0, 0);
      setHasInk(model.lit && alpha > 0);
    };
    const schedule = () => {
      if (!raf) raf = requestAnimationFrame(draw);
    };
    schedule();
    const off = onLive(panel.id, { doodle: schedule });
    // Keep the fade honest while the sheet is open.
    const fade = setInterval(schedule, 500);
    return () => {
      off();
      clearInterval(fade);
      cancelAnimationFrame(raf);
    };
  }, [open, panel.id]);

  // Pointer → panel cells, batched.
  const stroke = useRef<{ pts: number[]; cont: boolean; timer: ReturnType<typeof setInterval> | null }>({
    pts: [],
    cont: false,
    timer: null,
  });
  const flush = () => {
    const s = stroke.current;
    if (s.pts.length === 0) return;
    sendStroke(panel.id, {
      seq: nextStrokeSeq(),
      c: ink,
      w: size,
      p: s.pts,
      cont: s.cont,
    });
    // Keep the last point so the next batch joins seamlessly.
    s.pts = s.pts.slice(-2);
    s.cont = true;
  };
  const cell = (e: { clientX: number; clientY: number }) => {
    const r = canvasRef.current!.getBoundingClientRect();
    const x = Math.floor(((e.clientX - r.left) / r.width) * DOODLE_SIZE);
    const y = Math.floor(((e.clientY - r.top) / r.height) * DOODLE_SIZE);
    return [Math.max(0, Math.min(63, x)), Math.max(0, Math.min(63, y))] as const;
  };
  const push = (x: number, y: number) => {
    const p = stroke.current.pts;
    if (p.length >= 2 && p[p.length - 2] === x && p[p.length - 1] === y) return;
    p.push(x, y);
  };
  const end = () => {
    const s = stroke.current;
    if (s.timer) clearInterval(s.timer);
    s.timer = null;
    // A batch that only carries the joining point adds nothing.
    if (s.pts.length > 2 || !s.cont) flush();
    s.pts = [];
    s.cont = false;
  };
  useEffect(() => () => end(), []); // eslint-disable-line react-hooks/exhaustive-deps

  const save = async () => {
    const model = doodleFor(panel.id);
    const bitmap: number[] = new Array(DOODLE_SIZE * DOODLE_SIZE * 4);
    for (let i = 0, j = 0; j < model.px.length; i += 4, j += 3) {
      bitmap[i] = model.px[j];
      bitmap[i + 1] = model.px[j + 1];
      bitmap[i + 2] = model.px[j + 2];
      bitmap[i + 3] = 255;
    }
    setSaving(true);
    const ok = await runWrite(
      () =>
        panels.setMode.call(panel.id, "paint", {
          width: DOODLE_SIZE,
          height: DOODLE_SIZE,
          bitmap,
          color: { r: ink[0], g: ink[1], b: ink[2] },
        }),
      `Couldn't save the drawing to ${panel.name}.`,
    );
    setSaving(false);
    if (ok) {
      // The painting now shows it; drop the live layer on top.
      clearDoodle(panel.id);
      pushToast(`Saved to ${panel.name} as a painting.`, { tone: "success" });
      onClose();
    }
  };

  const erasing = ink === ERASER;

  return (
    <Sheet
      open={open}
      onClose={onClose}
      title={`Doodle on ${panel.name}`}
      description="Draws live on the panel as you go. It fades 30 seconds after you stop."
      size="full"
    >
      <div className="mx-auto flex max-w-[560px] flex-col gap-4 pb-2">
        <div className="relative mx-auto aspect-square w-full max-w-[min(100%,calc(92dvh-300px))] rounded-[18px] border border-(--color-border) bg-[linear-gradient(160deg,#1d1b17,#0d0c0a_55%,#151310)] p-2 lg:max-w-[min(100%,calc(80dvh-260px))]">
          <div
            className="relative h-full w-full overflow-hidden rounded-[12px] bg-[#030303]"
            style={{
              backgroundImage:
                "radial-gradient(circle, rgb(255 255 255 / 0.07) 0.6px, transparent 0.9px)",
              backgroundSize: `${100 / DOODLE_SIZE}% ${100 / DOODLE_SIZE}%`,
            }}
          >
            <canvas
              ref={canvasRef}
              width={DOODLE_SIZE}
              height={DOODLE_SIZE}
              aria-label={`Drawing surface. Draw with a finger, pen or mouse; strokes appear live on ${panel.name}.`}
              role="img"
              className="absolute inset-0 h-full w-full cursor-crosshair touch-none select-none [image-rendering:pixelated]"
              onPointerDown={(e) => {
                if (e.button !== 0 && e.pointerType === "mouse") return;
                e.currentTarget.setPointerCapture(e.pointerId);
                if (typeof navigator !== "undefined") navigator.vibrate?.(6);
                const s = stroke.current;
                s.pts = [];
                s.cont = false;
                push(...cell(e));
                flush();
                s.timer = setInterval(flush, FLUSH_MS);
              }}
              onPointerMove={(e) => {
                if (!stroke.current.timer) return;
                const events = e.nativeEvent.getCoalescedEvents?.() ?? [e.nativeEvent];
                for (const ev of events) push(...cell(ev));
              }}
              onPointerUp={end}
              onPointerCancel={end}
              onLostPointerCapture={end}
            />
            {!hasInk ? (
              <p className="pointer-events-none absolute inset-0 grid place-items-center px-8 text-center text-[14px] text-(--color-text-faint)">
                Draw here. It shows up on {panel.name} right away.
              </p>
            ) : null}
          </div>
        </div>

        <div role="radiogroup" aria-label="Ink" className="grid grid-cols-8 gap-2">
          {INKS.map((c) => {
            const on = ink === c.rgb;
            return (
              <button
                key={c.label}
                type="button"
                role="radio"
                aria-checked={on}
                aria-label={c.label}
                onClick={() => setInk(c.rgb)}
                className={`mx-auto aspect-square w-full max-w-11 rounded-full border-2 transition-transform ${on ? "scale-110 border-white" : "border-transparent"} ${FOCUS_RING}`}
                style={{ background: `rgb(${c.rgb.join(" ")})`, boxShadow: on ? `0 0 14px rgb(${c.rgb.join(" ")} / 0.6)` : undefined }}
              />
            );
          })}
        </div>

        <div className="flex items-center gap-2">
          <div role="radiogroup" aria-label="Brush" className="flex gap-1 rounded-full border border-(--color-border) bg-(--color-bg)/60 p-1">
            {[1, 2, 3].map((n) => (
              <button
                key={n}
                type="button"
                role="radio"
                aria-checked={!erasing && size === n}
                aria-label={`Brush ${n} pixel${n > 1 ? "s" : ""}`}
                onClick={() => {
                  setSize(n);
                  if (erasing) setInk(INKS[0].rgb);
                }}
                className={`grid h-9 w-10 place-items-center rounded-full coarse:h-10 ${!erasing && size === n ? "bg-(--color-surface-3)" : ""} ${FOCUS_RING}`}
              >
                <span aria-hidden className="rounded-[2px] bg-(--color-text)" style={{ width: n * 4, height: n * 4 }} />
              </button>
            ))}
            <button
              type="button"
              role="radio"
              aria-checked={erasing}
              onClick={() => setInk(ERASER)}
              className={`h-9 rounded-full px-3 text-[13px] font-semibold coarse:h-10 ${erasing ? "bg-(--color-surface-3) text-(--color-text)" : "text-(--color-text-dim)"} ${FOCUS_RING}`}
            >
              Eraser
            </button>
          </div>
          <span className="flex-1" />
          <button
            type="button"
            onClick={() => clearDoodle(panel.id)}
            disabled={!hasInk}
            className={`min-h-11 rounded-full border border-(--color-border) px-4 text-[14px] font-semibold text-(--color-text-muted) hover:text-(--color-text) disabled:opacity-40 ${FOCUS_RING}`}
          >
            Clear
          </button>
        </div>

        <button
          type="button"
          onClick={() => void save()}
          disabled={!hasInk || saving}
          className={`min-h-11 w-full rounded-full bg-(--color-accent) px-4 text-[14px] font-semibold text-(--color-accent-ink) disabled:opacity-40 sm:ml-auto sm:w-auto ${FOCUS_RING}`}
        >
          {saving ? "Saving…" : "Save as painting"}
        </button>
        <p className="text-center text-[12px] text-(--color-text-faint)">
          Saving switches {panel.name} to Paint mode with this drawing. Otherwise nothing is kept.
        </p>
      </div>
    </Sheet>
  );
}
