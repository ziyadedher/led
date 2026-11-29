"use client";

import {
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { PanelContext } from "@/app/context";
import type { Mode, WireColor } from "@/app/scenes/types";
import { entries as entriesActions } from "@/utils/actions";
import { LED_ORANGE } from "@/utils/color";
import { fallbackAnimated, fallbackFrame } from "@/utils/matrix/fallback";
import { LedPainter } from "@/utils/matrix/ledPainter";
import { localTimeZone } from "@/utils/matrix/timeModes";
import {
  COLS,
  loadWasm,
  ROWS,
  wasmSupported,
  type WasmRenderer,
} from "@/utils/matrix/wasm";
import { localTimeAt, zoneOffsetMs } from "@/utils/localTime";
import { doodleFor, onLive, overlayDurationMs } from "@/utils/live";
import { useReducedMotion } from "@/utils/useReducedMotion";

// Mirrors display_core::Scene — the wrapper passed to WASM render.
type Scene = {
  mode: Mode;
  panel: {
    is_paused: boolean;
    is_off: boolean;
    brightness: number;
    flash: { is_active: boolean; on_steps: number; total_steps: number };
  };
};

const DEFAULT_COLOR: WireColor = { Rgb: LED_ORANGE };
const FLASH_OFF = { is_active: false, on_steps: 0, total_steps: 0 };

/**
 * Wire variants that never move once painted. Everything else is
 * treated as animated, so a newly added scene animates by default
 * (the safe failure mode) instead of freezing until someone remembers
 * to add it to an allow-list. Text is decided per-frame (only when
 * something scrolls or cycles colour).
 */
const STATIC_WIRE = new Set(["Image", "Test", "Sky", "Boot", "Setup"]);

/**
 * The matrix housing: a rounded instrument bezel with registration
 * marks. Shared by the live preview and the loading placeholder so
 * the frame never jumps.
 */
export function MatrixFrame({
  ref,
  children,
  className,
}: {
  ref?: React.Ref<HTMLDivElement>;
  children: React.ReactNode;
  className?: string;
}) {
  return (
    <div
      className={[
        "relative rounded-[22px] border border-(--color-border) p-2.5 sm:p-3",
        "bg-[linear-gradient(160deg,#1d1b17,#0d0c0a_55%,#151310)]",
        "shadow-[inset_0_1px_0_rgb(255_255_255/0.06),0_24px_60px_-24px_rgb(0_0_0/0.9),0_0_0_1px_rgb(0_0_0/0.6)]",
        className ?? "",
      ].join(" ")}
    >
      <div
        ref={ref}
        className="relative grid aspect-square w-full place-items-center overflow-hidden rounded-[14px] bg-[#020202] shadow-[inset_0_2px_12px_rgb(0_0_0/0.9)]"
      >
        {children}
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0 rounded-[14px] bg-[radial-gradient(ellipse_at_center,transparent_60%,rgba(0,0,0,0.5))]"
        />
        {/* Glass: a faint diagonal sheen. */}
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0 rounded-[14px] bg-[linear-gradient(135deg,rgb(255_255_255/0.05),transparent_35%)]"
        />
      </div>
    </div>
  );
}

/**
 * Live LED-matrix preview. Runs the driver's own render core
 * (display-core → WASM) so marquee, rainbow and every scene match the
 * panel; falls back to a JS approximation when WebAssembly is missing.
 *
 * Cost controls (phones are the main consumer):
 *  - LedPainter draws a frame in ~5 drawImage calls, not ~12k fills;
 *  - the loop is capped at 60fps (30fps on low-core touch devices), so
 *    120Hz screens don't repaint identical frames;
 *  - it stops entirely when the preview is off-screen, the tab is
 *    hidden, the scene is static, motion is reduced, or the panel is
 *    paused/off;
 *  - without WASM there is no spinning loop: static frames paint once,
 *    and only gif/text/clock tick at ~10fps.
 */
export function MatrixPreview({
  mode,
  offline,
  isPaused = false,
  isOff = false,
  brightness = 1,
  label = "LED matrix preview",
  live = false,
}: {
  mode: Mode;
  offline?: boolean;
  isPaused?: boolean;
  isOff?: boolean;
  brightness?: number;
  /** Accessible name prefix. */
  label?: string;
  /**
   * Play the panel's live layers (reactions and doodles, see
   * utils/live) over the scene, like the panel does. Only the main
   * preview sets this; gallery thumbnails don't.
   */
  live?: boolean;
}) {
  const panelId = useContext(PanelContext);
  const entriesData = entriesActions.get.useSWR(panelId);
  const scrollData = entriesActions.scroll.get.useSWR(panelId);
  const wrapperRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const painterRef = useRef<LedPainter | null>(null);
  const rendererRef = useRef<WasmRenderer | null>(null);

  // "loading" until the WASM import settles; "fallback" when WASM is
  // unsupported or failed. Detected up front (sync) so unsupported
  // browsers never fetch the module.
  const [engine, setEngine] = useState<"loading" | "wasm" | "fallback">(() =>
    typeof window !== "undefined" && !wasmSupported() ? "fallback" : "loading",
  );
  const [box, setBox] = useState(0);
  const [visible, setVisible] = useState(true);
  const [sceneRejected, setSceneRejected] = useState(false);
  const [noFallback, setNoFallback] = useState(false);

  // Painter (and its GPU context-loss handling). A layout effect
  // declared first, so it exists before the sizing effects below run.
  useLayoutEffect(() => {
    const c = canvasRef.current;
    if (!c) return;
    painterRef.current = new LedPainter(c);
    const onLost = (e: Event) => e.preventDefault();
    const onRestored = () => painterRef.current?.restore();
    c.addEventListener("contextlost", onLost);
    c.addEventListener("contextrestored", onRestored);
    return () => {
      c.removeEventListener("contextlost", onLost);
      c.removeEventListener("contextrestored", onRestored);
      painterRef.current = null;
    };
  }, []);

  // Size: the largest square that fits the wrapper.
  useLayoutEffect(() => {
    const wrap = wrapperRef.current;
    if (!wrap) return;
    const update = () => setBox(Math.min(wrap.clientWidth, wrap.clientHeight || wrap.clientWidth));
    update();
    const ro = new ResizeObserver(update);
    ro.observe(wrap);
    return () => ro.disconnect();
  }, []);

  // Visibility: off-screen (scrolled past) or hidden tab = no loop.
  useEffect(() => {
    const wrap = wrapperRef.current;
    if (!wrap) return;
    let onScreen = true;
    const sync = () => setVisible(onScreen && document.visibilityState === "visible");
    const io = new IntersectionObserver(([e]) => {
      onScreen = e?.isIntersecting ?? true;
      sync();
    });
    io.observe(wrap);
    document.addEventListener("visibilitychange", sync);
    return () => {
      io.disconnect();
      document.removeEventListener("visibilitychange", sync);
    };
  }, []);

  // WASM renderer.
  useEffect(() => {
    let cancelled = false;
    void loadWasm().then((mod) => {
      if (cancelled) return;
      if (!mod) {
        setEngine("fallback");
        return;
      }
      try {
        rendererRef.current = new mod.Renderer(COLS, ROWS);
        setEngine("wasm");
      } catch (err) {
        console.error("MatrixPreview: renderer construction failed", err);
        setEngine("fallback");
      }
    });
    return () => {
      cancelled = true;
      rendererRef.current?.free();
      rendererRef.current = null;
    };
  }, []);

  const items = useMemo(
    () => entriesData.data?.entries ?? [],
    [entriesData.data?.entries],
  );
  const scroll = scrollData.data?.scroll ?? 0;

  // Fold the queued entries in behind the page's draft (text mode).
  const frame = useMemo<Scene>(() => {
    const expanded: Mode =
      "Text" in mode
        ? {
            Text: {
              entries: [
                ...mode.Text.entries,
                ...items.map((e) => ({
                  text: e.data?.text ?? "",
                  options: {
                    color: (e.data?.options?.color ?? DEFAULT_COLOR) as WireColor,
                    marquee: { speed: e.data?.options?.marquee?.speed ?? 0 },
                  },
                })),
              ],
              scroll: mode.Text.scroll ?? scroll,
            },
          }
        : mode;
    return {
      mode: expanded,
      panel: { is_paused: isPaused, is_off: isOff, brightness, flash: FLASH_OFF },
    };
  }, [items, mode, scroll, isPaused, isOff, brightness]);

  const wireKey = Object.keys(frame.mode)[0] ?? "";
  const isAnimatedMode =
    "Text" in frame.mode
      ? frame.mode.Text.entries.some(
          (e) =>
            e.text.trim().length > 0 &&
            (e.options.marquee.speed > 0 || "Rainbow" in e.options.color),
        )
      : !STATIC_WIRE.has(wireKey);

  const reducedMotion = useReducedMotion();

  // Live layers. A reaction keeps the loop running for its length
  // (even on a paused or static scene, as on the panel); a visible
  // doodle keeps it running until it has faded.
  const [overlayActive, setOverlayActive] = useState(false);
  const [doodleVisible, setDoodleVisible] = useState(false);
  const livePanel = live ? panelId : "";
  useEffect(() => {
    if (!livePanel) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const off = onLive(livePanel, {
      overlay: (e) => {
        if (reducedMotion || isOff) return;
        let ms = overlayDurationMs(e);
        const r = rendererRef.current;
        if (r?.triggerOverlay) {
          try {
            ms = r.triggerOverlay(JSON.stringify(e));
          } catch (err) {
            console.warn("MatrixPreview: overlay rejected", err);
            return;
          }
        }
        setOverlayActive(true);
        clearTimeout(timer);
        timer = setTimeout(() => setOverlayActive(false), ms + 100);
      },
      doodle: () => setDoodleVisible(doodleFor(livePanel).lit),
    });
    return () => {
      off();
      clearTimeout(timer);
    };
  }, [livePanel, reducedMotion, isOff]);
  const liveActive = !!livePanel && (overlayActive || doodleVisible);

  const shouldAnimate =
    visible &&
    !isOff &&
    !reducedMotion &&
    ((!isPaused && isAnimatedMode) || liveActive);

  // Push scene changes to the renderer, deduped without stringifying
  // multi-MB bitmap scenes on every rebuild.
  const lastKeyRef = useRef<string | null>(null);
  const lastBitmapRef = useRef<unknown>(null);
  const [sceneVersion, setSceneVersion] = useState(0);
  useEffect(() => {
    const renderer = rendererRef.current;
    if (engine === "fallback") {
      // eslint-disable-next-line react-hooks/set-state-in-effect -- mirrors an external engine outcome
      setSceneVersion((v) => v + 1);
      return;
    }
    if (!renderer) return;
    const key = structuralKey(frame);
    const m = frame.mode;
    const bitmap =
      "Image" in m ? m.Image.bitmap : "Gif" in m ? m.Gif.frames : "Life" in m ? m.Life.cells : null;
    if (key === lastKeyRef.current && (bitmap === null || bitmap === lastBitmapRef.current)) return;
    try {
      renderer.setSceneJson(JSON.stringify(frame));
    } catch (err) {
      console.error("MatrixPreview: renderer rejected scene", err);
      setSceneRejected(true);
      return;
    }
    lastKeyRef.current = key;
    lastBitmapRef.current = bitmap;
    setSceneRejected(false);
    setSceneVersion((v) => v + 1);
  }, [frame, engine]);

  // Size the canvas whenever the box / DPR changes.
  const [dpr, setDpr] = useState(() =>
    typeof window === "undefined" ? 1 : window.devicePixelRatio || 1,
  );
  useEffect(() => {
    const mql = window.matchMedia(`(resolution: ${dpr}dppx)`);
    const onChange = () => setDpr(window.devicePixelRatio || 1);
    mql.addEventListener("change", onChange);
    return () => mql.removeEventListener("change", onChange);
  }, [dpr]);
  const [geometryVersion, setGeometryVersion] = useState(0);
  useLayoutEffect(() => {
    if (!painterRef.current || box <= 0) return;
    painterRef.current.resize(box - 8, dpr);
    setGeometryVersion((v) => v + 1);
  }, [box, dpr]);

  // Render loop.
  const frameRef = useRef(frame);
  // Zone offset for scenes that take a per-frame millisecond `now`
  // (tetris/aquarium/city); null for every other mode. Recomputed when
  // the frame is rebuilt (~1 Hz for these), so DST shifts land.
  const tzOffsetRef = useRef<number | null>(null);
  useEffect(() => {
    frameRef.current = frame;
    const tz = localTimeZone(frame.mode);
    tzOffsetRef.current = tz === undefined ? null : zoneOffsetMs(tz);
  }, [frame]);

  useEffect(() => {
    const painter = painterRef.current;
    if (!painter) return;

    // Push the doodle layer only when it changed (it's 12 KB).
    let pushedDoodle = "";
    const syncDoodle = (r: WasmRenderer) => {
      if (!livePanel || !r.setDoodle) return;
      const d = doodleFor(livePanel);
      const alpha = d.alpha(Date.now());
      const key = `${d.revision}:${alpha}`;
      if (key === pushedDoodle) return;
      pushedDoodle = key;
      r.setDoodle(alpha > 0 ? d.px : new Uint8Array(0), alpha);
      if (alpha === 0) setDoodleVisible(false);
    };
    const paintWasm = (now: number) => {
      const r = rendererRef.current;
      let px: Uint8Array | null = null;
      try {
        if (r) syncDoodle(r);
        const offset = tzOffsetRef.current;
        if (r && offset !== null && r.setLocalTime) {
          const t = localTimeAt(offset);
          r.setLocalTime(t.hour, t.minute, t.second, t.millis);
        }
        px = r ? r.tick(now) : null;
      } catch {
        px = null;
      }
      painter.draw(px);
    };
    const paintFallback = (now: number) => {
      const px = fallbackFrame(frameRef.current.mode, now);
      setNoFallback(px === null);
      if (px && livePanel) {
        const d = doodleFor(livePanel);
        const alpha = d.alpha(Date.now());
        if (alpha > 0) compositeDoodle(px, d.px, alpha);
        else setDoodleVisible(false);
      }
      painter.draw(px ? applyPanel(px, frameRef.current.panel) : null);
    };

    if (engine === "loading") {
      painter.draw(null);
      return;
    }
    if (engine === "fallback") {
      paintFallback(performance.now());
      if (!(shouldAnimate && (fallbackAnimated(frameRef.current.mode) || doodleVisible))) return;
      const id = setInterval(() => paintFallback(performance.now()), 100);
      return () => clearInterval(id);
    }

    paintWasm(performance.now());
    if (!shouldAnimate) return;
    // Low-power cap: touch devices with few cores get 30fps.
    const lowPower =
      typeof navigator !== "undefined" &&
      (navigator.hardwareConcurrency ?? 8) <= 4 &&
      window.matchMedia("(pointer: coarse)").matches;
    const minDelta = lowPower ? 1000 / 30 - 2 : 1000 / 60 - 2;
    let raf = 0;
    let last = 0;
    const loop = (now: number) => {
      raf = requestAnimationFrame(loop);
      if (now - last < minDelta) return;
      last = now;
      paintWasm(now);
    };
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  }, [engine, shouldAnimate, sceneVersion, geometryVersion, livePanel, doodleVisible]);

  const modeName = wireKey.toLowerCase() || "unknown";
  const state = offline ? "panel offline" : isOff ? "off" : isPaused ? "paused" : "live";
  const ariaLabel = sceneRejected
    ? `${label}: this mode's saved settings couldn't be rendered.`
    : engine === "fallback"
      ? `${label}: ${modeName} mode, ${state}. Approximate preview; WebAssembly is unavailable.`
      : `${label}: ${modeName} mode, ${state}.`;

  return (
    <MatrixFrame ref={wrapperRef}>
      <canvas ref={canvasRef} role="img" aria-label={ariaLabel} className="relative block" />
      {sceneRejected ? (
        <Overlay title="Can't preview this" detail="The saved settings didn't validate." />
      ) : engine === "fallback" && noFallback ? (
        <Overlay
          title="Live preview needs WebAssembly"
          detail="This browser can't run it. Your changes still go to the panel."
        />
      ) : null}
      {engine === "fallback" && !noFallback ? (
        <span className="absolute bottom-3 left-1/2 z-10 -translate-x-1/2 rounded-full border border-white/10 bg-black/80 px-2.5 py-1 text-[12px] whitespace-nowrap text-(--color-text-muted)">
          Approximate preview · no WebAssembly
        </span>
      ) : null}
    </MatrixFrame>
  );
}

function Overlay({ title, detail }: { title: string; detail: string }) {
  return (
    <div className="pointer-events-none absolute inset-0 z-10 flex flex-col items-center justify-center gap-1 bg-black/60 px-6 text-center">
      <p className="text-[14px] font-semibold text-(--color-text)">{title}</p>
      <p className="max-w-[30ch] text-[13px] text-(--color-text-dim)">{detail}</p>
    </div>
  );
}

/**
 * Lay the doodle over a fallback frame the way display-core does: the
 * scene dims to 30% under a fully visible doodle, ink on top.
 */
function compositeDoodle(px: Uint8ClampedArray, rgb: Uint8Array, alpha: number) {
  const a = alpha / 255;
  const dim = 1 - 0.7 * a;
  for (let i = 0, j = 0; j < rgb.length; i += 4, j += 3) {
    if (rgb[j] | rgb[j + 1] | rgb[j + 2]) {
      px[i] = rgb[j] * a;
      px[i + 1] = rgb[j + 1] * a;
      px[i + 2] = rgb[j + 2] * a;
    } else {
      px[i] *= dim;
      px[i + 1] *= dim;
      px[i + 2] *= dim;
    }
  }
}

/** Apply off / brightness to a fallback frame (the WASM path does it natively). */
function applyPanel(px: Uint8ClampedArray, panel: Scene["panel"]): Uint8ClampedArray {
  if (panel.is_off) return new Uint8ClampedArray(px.length);
  const k = Math.max(0, Math.min(1, panel.brightness));
  if (k >= 0.999) return px;
  for (let i = 0; i < px.length; i += 4) {
    px[i] *= k;
    px[i + 1] *= k;
    px[i + 2] *= k;
  }
  return px;
}

// Cheap structural fingerprint that excludes large bitmap payloads.
// Bitmap modes summarize dimensions here; their content changes are
// caught by a payload-array reference check in the push effect.
function structuralKey(frame: Scene): string {
  const { panel, mode } = frame;
  const p = `${panel.is_paused ? 1 : 0}${panel.is_off ? 1 : 0}b${panel.brightness}`;
  if ("Text" in mode) {
    const t = mode.Text;
    const entries = t.entries
      .map((e) => {
        const color =
          "Rgb" in e.options.color
            ? `r${e.options.color.Rgb.r},${e.options.color.Rgb.g},${e.options.color.Rgb.b}`
            : `w${e.options.color.Rainbow.is_per_letter}:${e.options.color.Rainbow.speed}`;
        return `${e.text}|${color}|${e.options.marquee.speed}`;
      })
      .join("§");
    return `${p}|T|${t.scroll}|${entries}`;
  }
  if ("Life" in mode) {
    const l = mode.Life;
    return `${p}|L|${l.lattice_width}x${l.lattice_height}|${l.color.r},${l.color.g},${l.color.b}|n${l.cells.length}`;
  }
  if ("Image" in mode) {
    const i = mode.Image;
    return `${p}|I|${i.width}x${i.height}|n${i.bitmap.length}`;
  }
  if ("Gif" in mode) {
    const g = mode.Gif;
    return `${p}|G|${g.width}x${g.height}|${g.speed}|f${g.frames.length}`;
  }
  // Every other variant is a handful of scalars: the JSON IS the key.
  return `${p}|${JSON.stringify(mode)}`;
}
