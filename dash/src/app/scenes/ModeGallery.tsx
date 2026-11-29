"use client";

import { MagnifyingGlassIcon, XMarkIcon } from "@heroicons/react/20/solid";
import { useEffect, useMemo, useRef, useState } from "react";

import { MODE_CATEGORIES, MODES, type ModeMeta } from "./types";

import { EmptyState, FOCUS_RING, Kbd, Lamp, Spinner } from "@/app/components/ui";
import type { PanelMode } from "@/utils/actions";
import { LedPainter } from "@/utils/matrix/ledPainter";
import { ensurePosters, sampleScene, sceneJson, usePosters } from "@/utils/matrix/posters";
import { localTimeZone } from "@/utils/matrix/timeModes";
import { loadWasm, wasmSupported, type WasmRenderer } from "@/utils/matrix/wasm";
import { localTimeAt, zoneOffsetMs } from "@/utils/localTime";
import { readRecents } from "@/utils/useModeSwitch";
import { useReducedMotion } from "@/utils/useReducedMotion";

/**
 * The mode browser: every mode visible at once as a card with a real
 * rendered thumbnail, grouped into readable sections, with instant
 * search and a "recent" shelf. Hovering (or keyboard-focusing) a card
 * on desktop plays it live through display-core; touch devices get the
 * still poster (one shared renderer, never more than one running).
 *
 * Picking a card switches the panel (the parent owns the write, with
 * pending state and an Undo toast).
 */
export function ModeGallery({
  current,
  pending,
  onPick,
  searchRef,
  autoFocusSearch = false,
  columnsClass = "grid-cols-2 sm:grid-cols-3 xl:grid-cols-4",
}: {
  current: PanelMode;
  pending: PanelMode | null;
  onPick: (mode: PanelMode) => void;
  searchRef?: React.Ref<HTMLInputElement>;
  autoFocusSearch?: boolean;
  columnsClass?: string;
}) {
  const [query, setQuery] = useState("");
  const [recents, setRecents] = useState<PanelMode[]>([]);
  const posters = usePosters();

  useEffect(() => {
    // Current mode first so its card fills in before the rest.
    ensurePosters([current, ...MODES.map((m) => m.id).filter((id) => id !== current)]);
    // eslint-disable-next-line react-hooks/set-state-in-effect -- localStorage is client-only
    setRecents(readRecents().filter((id) => MODES.some((m) => m.id === id)));
    // Posters only need kicking once; `current` is a priority hint.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const q = query.trim().toLowerCase();
  const matches = useMemo(() => {
    if (!q) return MODES;
    return MODES.filter((m) => {
      const cat = MODE_CATEGORIES.find((c) => c.id === m.category)?.label ?? "";
      return `${m.id} ${m.label} ${m.blurb} ${m.keywords ?? ""} ${cat}`.toLowerCase().includes(q);
    });
  }, [q]);

  const gridRef = useRef<HTMLDivElement>(null);
  const onGridKeyDown = (e: React.KeyboardEvent) => {
    const keys = ["ArrowRight", "ArrowLeft", "ArrowDown", "ArrowUp", "Home", "End"];
    if (!keys.includes(e.key)) return;
    const cards = Array.from(
      gridRef.current?.querySelectorAll<HTMLButtonElement>("[data-mode-card]") ?? [],
    );
    const i = cards.indexOf(document.activeElement as HTMLButtonElement);
    if (i < 0) return;
    // Columns = cards sharing the first card's row in this section.
    const top = cards[i].offsetTop;
    const rowStart = cards.findIndex((c) => c.offsetTop === top);
    let cols = 0;
    while (cards[rowStart + cols] && cards[rowStart + cols].offsetTop === top) cols++;
    const delta =
      e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : e.key === "ArrowDown" ? cols : e.key === "ArrowUp" ? -cols : 0;
    const next =
      e.key === "Home" ? 0 : e.key === "End" ? cards.length - 1 : Math.max(0, Math.min(cards.length - 1, i + delta));
    e.preventDefault();
    cards[next]?.focus();
  };

  return (
    <div className="space-y-5">
      <div className="relative">
        <MagnifyingGlassIcon
          aria-hidden
          className="pointer-events-none absolute top-1/2 left-3.5 h-4 w-4 -translate-y-1/2 text-(--color-text-faint)"
        />
        <input
          ref={searchRef}
          type="search"
          value={query}
          autoFocus={autoFocusSearch}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape" && query) {
              e.stopPropagation();
              setQuery("");
            }
            if (e.key === "Enter" && matches.length === 1) onPick(matches[0].id);
            if (e.key === "ArrowDown") {
              e.preventDefault();
              gridRef.current?.querySelector<HTMLButtonElement>("[data-mode-card]")?.focus();
            }
          }}
          placeholder="Search modes (fire, clock, draw…)"
          aria-label="Search modes"
          className="h-11 w-full rounded-full border border-(--color-border) bg-(--color-bg)/70 pr-12 pl-10 text-[16px] sm:text-[15px] text-(--color-text) placeholder:text-(--color-text-faint) focus:border-(--color-accent) focus:ring-2 focus:ring-(--color-accent-fade) focus:outline-none [&::-webkit-search-cancel-button]:hidden"
        />
        {query ? (
          <button
            type="button"
            aria-label="Clear search"
            onClick={() => setQuery("")}
            className={`absolute top-1/2 right-1.5 flex h-8 w-8 -translate-y-1/2 items-center justify-center rounded-full text-(--color-text-dim) hover:bg-(--color-surface-3) ${FOCUS_RING}`}
          >
            <XMarkIcon aria-hidden className="h-4 w-4" />
          </button>
        ) : (
          <span className="pointer-events-none absolute top-1/2 right-3.5 hidden -translate-y-1/2 can-hover:block">
            <Kbd>/</Kbd>
          </span>
        )}
      </div>

      <p className="sr-only" role="status">
        {q ? `${matches.length} mode${matches.length === 1 ? "" : "s"} match` : ""}
      </p>

      <div ref={gridRef} onKeyDown={onGridKeyDown} className="space-y-6">
        {!q && recents.length > 0 ? (
          <section aria-label="Recently used">
            <h3 className="mb-2 font-mono text-[11px] font-medium tracking-[0.14em] text-(--color-text-faint) uppercase">
              Recent
            </h3>
            <div className="no-scrollbar -mx-1 flex gap-2 overflow-x-auto px-1 pb-1">
              {recents.slice(0, 5).map((id) => {
                const m = MODES.find((x) => x.id === id)!;
                const poster = posters.get(id);
                return (
                  <button
                    key={id}
                    type="button"
                    onClick={() => onPick(id)}
                    aria-pressed={id === current}
                    className={[
                      "flex min-h-11 shrink-0 items-center gap-2 rounded-full border py-1 pr-3.5 pl-1 text-[13px] font-medium transition-colors",
                      id === current
                        ? "border-(--color-accent)/70 bg-(--color-accent)/10 text-(--color-accent-deep)"
                        : "border-(--color-border) text-(--color-text-muted) hover:border-(--color-border-strong) hover:text-(--color-text)",
                      FOCUS_RING,
                    ].join(" ")}
                  >
                    <span className="block h-8 w-8 overflow-hidden rounded-full bg-black">
                      {poster && poster !== "none" ? (
                        // eslint-disable-next-line @next/next/no-img-element
                        <img src={poster} alt="" className="h-full w-full object-cover" />
                      ) : null}
                    </span>
                    {m.label}
                  </button>
                );
              })}
            </div>
          </section>
        ) : null}

        {matches.length === 0 ? (
          <EmptyState
            title={`No modes match “${query.trim()}”`}
            detail="Try a word like clock, fire, draw or space."
          />
        ) : null}

        {MODE_CATEGORIES.map((cat) => {
          const list = matches.filter((m) => m.category === cat.id);
          if (list.length === 0) return null;
          return (
            <section key={cat.id} aria-labelledby={`cat-${cat.id}`}>
              <div className="mb-2.5 flex items-baseline justify-between gap-3">
                <h3 id={`cat-${cat.id}`} className="text-[15px] font-semibold text-(--color-text)">
                  {cat.label}
                </h3>
                <span className="truncate text-[12px] text-(--color-text-faint)">{cat.blurb}</span>
              </div>
              <ul className={`grid gap-2.5 sm:gap-3 ${columnsClass}`}>
                {list.map((m, i) => (
                  <li key={m.id} style={{ animationDelay: `${Math.min(i, 8) * 30}ms` }} className="animate-[var(--animate-rise)]">
                    <ModeCard
                      meta={m}
                      active={m.id === current}
                      pending={m.id === pending}
                      poster={posters.get(m.id)}
                      onPick={() => onPick(m.id)}
                    />
                  </li>
                ))}
              </ul>
            </section>
          );
        })}
      </div>
    </div>
  );
}

function ModeCard({
  meta,
  active,
  pending,
  poster,
  onPick,
}: {
  meta: ModeMeta;
  active: boolean;
  pending: boolean;
  poster: string | "none" | undefined;
  onPick: () => void;
}) {
  const [live, setLive] = useState(false);
  const canHover = () =>
    typeof window !== "undefined" && window.matchMedia("(hover: hover) and (pointer: fine)").matches;

  return (
    <button
      type="button"
      data-mode-card
      onClick={() => {
        if (!active) onPick();
      }}
      onPointerEnter={() => canHover() && setLive(true)}
      onPointerLeave={() => setLive(false)}
      onFocus={() => canHover() && setLive(true)}
      onBlur={() => setLive(false)}
      aria-pressed={active}
      aria-busy={pending || undefined}
      aria-label={`${meta.label}: ${meta.blurb}${active ? " (showing now)" : ""}`}
      style={{ ["--tilt" as string]: tiltFor(meta.id) } as React.CSSProperties}
      className={[
        // No card: the thumbnail is the object, the name sits under it.
        "group relative flex h-full w-full flex-col rounded-(--radius-control) text-left",
        "active:scale-[0.98]",
        FOCUS_RING,
      ].join(" ")}
    >
      {/* Pocket Glow ModeTile: the thumbnail as a sticker with a thick
          cloud border; hover tilts it, the one on the panel is pink. */}
      <span
        className={`relative block aspect-square w-full overflow-hidden rounded-(--radius-md) border-4 bg-(--color-screen) transition-transform duration-200 ease-[cubic-bezier(0.34,1.56,0.64,1)] motion-reduce:transition-none can-hover:group-hover:-translate-y-0.5 can-hover:group-hover:rotate-(--tilt) ${
          active
            ? "border-(--color-accent) shadow-[0_0_0_1.5px_var(--color-accent-deep),0_3px_0_0_var(--color-accent-deep)]"
            : "border-(--color-surface) shadow-[0_0_0_1.5px_var(--color-border),0_3px_0_0_var(--color-border)]"
        }`}
      >
        <span className="absolute inset-0 grid place-items-center">
          <span className="relative block aspect-square h-full">
            {poster && poster !== "none" ? (
              // eslint-disable-next-line @next/next/no-img-element
              <img
                src={poster}
                alt=""
                className={`absolute inset-0 h-full w-full transition-opacity duration-300 ${live ? "opacity-0" : "opacity-100"}`}
              />
            ) : poster === "none" ? (
              <span className="absolute inset-0 grid place-items-center text-center font-display text-[22px] font-black text-(--color-border-strong)">
                {meta.label.slice(0, 2).toUpperCase()}
              </span>
            ) : (
              <span className="absolute inset-0 animate-pulse rounded-md bg-white/[0.03]" />
            )}
            {live ? <LiveThumb mode={meta.id} /> : null}
          </span>
        </span>
        {active ? (
          <span className="pg-sticker absolute top-2 left-2">
            <Lamp tone="phosphor" glow={false} /> On panel
          </span>
        ) : null}
        {pending ? (
          <span className="absolute inset-0 grid place-items-center bg-black/55 text-[12px] font-bold text-white">
            <span className="flex items-center gap-2">
              <Spinner /> Switching…
            </span>
          </span>
        ) : null}
      </span>
      <span className="flex flex-1 flex-col gap-0.5 px-0.5 pt-2.5 pb-1">
        <span
          className={`text-[14px] leading-tight font-extrabold ${active ? "text-(--color-accent-deep)" : "text-(--color-text)"}`}
        >
          {meta.label}
        </span>
        <span className="line-clamp-2 text-[12.5px] leading-snug text-(--color-text-dim)">
          {meta.blurb}
        </span>
      </span>
    </button>
  );
}

/**
 * Plays a mode live inside its card while hovered/focused. One at a
 * time by construction (only the hovered card mounts it); capped at
 * 30fps; torn down on leave.
 */
function LiveThumb({ mode }: { mode: PanelMode }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const reduced = useReducedMotion();
  useEffect(() => {
    if (reduced || !wasmSupported()) return;
    const canvas = ref.current;
    if (!canvas) return;
    let renderer: WasmRenderer | null = null;
    let tzOffset: number | null = null;
    let raf = 0;
    let cancelled = false;
    const painter = new LedPainter(canvas);
    const dpr = window.devicePixelRatio || 1;
    painter.resize(canvas.parentElement?.clientWidth ?? 128, dpr);
    void loadWasm().then((mod) => {
      if (cancelled || !mod) return;
      try {
        renderer = new mod.Renderer(64, 64);
        const scene = sampleScene(mode);
        const tz = localTimeZone(scene);
        tzOffset = tz === undefined ? null : zoneOffsetMs(tz);
        renderer.setSceneJson(sceneJson(scene));
        // Warm sims up so the card doesn't start from a blank field.
        let t = 0;
        renderer.tick(t);
        for (let i = 0; i < 12; i++) renderer.tick((t += 250));
      } catch {
        return;
      }
      let last = 0;
      const loop = (now: number) => {
        raf = requestAnimationFrame(loop);
        if (now - last < 32) return;
        last = now;
        try {
          if (tzOffset !== null && renderer!.setLocalTime) {
            const t = localTimeAt(tzOffset);
            renderer!.setLocalTime(t.hour, t.minute, t.second, t.millis);
          }
          painter.draw(renderer!.tick(performance.now()), { glow: false });
        } catch {
          cancelAnimationFrame(raf);
        }
      };
      raf = requestAnimationFrame(loop);
    });
    return () => {
      cancelled = true;
      cancelAnimationFrame(raf);
      renderer?.free();
    };
  }, [mode, reduced]);
  return <canvas ref={ref} aria-hidden className="absolute inset-0 m-auto block" />;
}

/** Each sticker leans its own way on hover (stable per mode, ±1–3.5°). */
const TILTS = ["-3deg", "2deg", "-1.5deg", "3.5deg", "-2.5deg", "1deg", "-3.5deg", "2.5deg", "-1deg", "3deg"];
function tiltFor(id: string): string {
  let h = 0;
  for (let i = 0; i < id.length; i++) h = (h * 31 + id.charCodeAt(i)) | 0;
  return TILTS[Math.abs(h) % TILTS.length];
}
