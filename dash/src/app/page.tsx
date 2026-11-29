"use client";

import {
  ArrowsPointingInIcon,
  ArrowsPointingOutIcon,
  Squares2X2Icon,
} from "@heroicons/react/20/solid";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { AppHeader } from "@/app/components/AppHeader";
import { type ColorState } from "@/app/components/ColorPicker";
import { Composer } from "@/app/components/Composer";
import {
  FORCE_ENABLE_MARQUEE_LENGTH,
  type EffectsState,
} from "@/app/components/EffectsPanel";
import { DoodleSheet } from "@/app/components/DoodleSheet";
import { EntriesList } from "@/app/components/EntriesList";
import { LivePanel } from "@/app/components/LivePanel";
import { MatrixFrame } from "@/app/components/MatrixPreview";
import { PanelControls } from "@/app/components/PanelControls";
import { PANEL_CONTENT_ID, PanelSwitcher } from "@/app/components/PanelSwitcher";
import { PreviewStage } from "@/app/components/PreviewStage";
import { Sheet } from "@/app/components/Sheet";
import { Toaster } from "@/app/components/Toaster";
import { EmptyState, EYEBROW_CLASS, FOCUS_RING, Kbd } from "@/app/components/ui";
import { PanelContext } from "@/app/context";
import { SCENES } from "@/app/scenes";
import { ModeGallery } from "@/app/scenes/ModeGallery";
import { MODES, modeMeta } from "@/app/scenes/types";
import {
  entries,
  panels,
  type PanelMode,
  useRealtimeRevalidation,
} from "@/utils/actions";
import { LED_ORANGE } from "@/utils/color";
import { isOffline } from "@/utils/offline";
import { useModeSwitch } from "@/utils/useModeSwitch";
import { useNow } from "@/utils/useNow";

/** Marquee speed applied when a long message force-enables the
 * marquee while the user has it at 0. EffectsPanel's
 * `autoForcedSpeed` default mirrors this. */
const AUTO_FORCED_DEFAULT = 10;

/**
 * The studio. One live preview instance, positioned by a CSS grid:
 *
 *  phone   header → panel pills → sticky viewfinder → inspector, with a
 *          thumb-zone dock (power / pause / brightness / modes) and the
 *          mode gallery in a full-height sheet;
 *  desktop header over three columns: fleet rail │ large preview +
 *          transport │ inspector with Settings / Modes tabs. Each
 *          column scrolls on its own, so the preview never leaves view.
 */
export default function Page() {
  const realtimeStatus = useRealtimeRevalidation();
  const { data: panelsData, isLoading: panelsLoading } = panels.get.useSWR();

  const [chosenPanelId, setChosenPanelId] = useState<string | null>(null);
  if (
    chosenPanelId != null &&
    panelsData &&
    !panelsData.some((p) => p.id === chosenPanelId)
  ) {
    setChosenPanelId(null);
  }
  // Until the user picks one, land on the first panel that's actually
  // online (an offline panel's blank preview is a poor first screen).
  // The choice is pinned on first resolve so a heartbeat can't make
  // the selection jump around under the user.
  // 5s is plenty for the offline flag; the 1 Hz clock lives in
  // PreviewStage so ticking doesn't re-render every composer.
  const now = useNow(5_000);
  const defaultPanelId = useMemo(() => {
    if (!panelsData || panelsData.length === 0) return "";
    return (panelsData.find((p) => !isOffline(p.last_seen, now)) ?? panelsData[0]).id;
  }, [panelsData, now]);
  if (chosenPanelId == null && defaultPanelId) setChosenPanelId(defaultPanelId);
  const panelId = chosenPanelId ?? defaultPanelId;

  const { activePanel, activeMode } = useMemo(() => {
    const panel = panelsData?.find((p) => p.id === panelId);
    const mode: PanelMode = MODES.some((m) => m.id === panel?.mode)
      ? (panel!.mode as PanelMode)
      : "text";
    return { activePanel: panel, activeMode: mode };
  }, [panelsData, panelId]);
  const scene = SCENES[activeMode];
  const meta = modeMeta(activeMode);

  const offline = activePanel ? isOffline(activePanel.last_seen, now) : false;

  // The active panel's mode_config, fetched separately from the light
  // index and only when it actually moved (egress).
  const config = panels.config.useSWR(panelId, activePanel);
  // Gate on having a config for the current mode, NOT on freshness: a
  // foreign write (brightness from another tab, MCP) must not unmount
  // the editor and throw away its local state while a refetch runs.
  const configReady = activeMode === "text" || config.ready;
  const rawConfig = config.ready ? config.data?.config : undefined;
  const activeConfig = useMemo(() => scene.parse(rawConfig), [scene, rawConfig]);

  /* ── text composer state ─────────────────────────────────────── */
  const [message, setMessage] = useState("");
  const [color, setColor] = useState<ColorState>({ mode: "rgb", rgb: LED_ORANGE });
  const [effects, setEffects] = useState<EffectsState>({ marqueeSpeed: 0 });
  const [submitError, setSubmitError] = useState(false);

  const [effectsPanelId, setEffectsPanelId] = useState(panelId);
  if (effectsPanelId !== panelId) {
    setEffectsPanelId(panelId);
    setEffects({
      marqueeSpeed:
        message.length >= FORCE_ENABLE_MARQUEE_LENGTH ? AUTO_FORCED_DEFAULT : 0,
    });
    setSubmitError(false);
  }

  const isMarqueeForced = message.length >= FORCE_ENABLE_MARQUEE_LENGTH;
  const effectiveMarqueeSpeed =
    isMarqueeForced && effects.marqueeSpeed === 0
      ? AUTO_FORCED_DEFAULT
      : effects.marqueeSpeed;
  const isSubmittable = activeMode === "text" && message.length > 0 && panelId.length > 0;

  const handleSubmit = useCallback(async () => {
    if (!panelId) return;
    const wireColor =
      color.mode === "rgb"
        ? { Rgb: color.rgb }
        : { Rainbow: { is_per_letter: color.perLetter, speed: color.speed } };
    setSubmitError(false);
    try {
      await entries.add.call(panelId, {
        text: message,
        options: { color: wireColor, marquee: { speed: effectiveMarqueeSpeed } },
      });
    } catch (e) {
      setSubmitError(true);
      throw e;
    }
    setMessage("");
  }, [color, message, panelId, effectiveMarqueeSpeed]);

  /* ── modes ───────────────────────────────────────────────────── */
  const { switchTo, pending } = useModeSwitch({
    panelId,
    panelName: activePanel?.name ?? "panel",
    current: activeMode,
    // Only a config known to belong to the current mode is snapshot;
    // otherwise switchTo fetches the row before overwriting it.
    currentConfig: config.ready
      ? ((rawConfig as Record<string, unknown> | null | undefined) ?? {})
      : null,
    configAt: config.data?.at,
    offline,
  });

  const [galleryOpen, setGalleryOpen] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [inspectorTab, setInspectorTab] = useState<"settings" | "modes">("settings");
  const [miniPreview, setMiniPreview] = useState(false);
  // Phones: while a text field in the inspector has focus the on-screen
  // keyboard takes half the screen, so the sticky preview drops to its
  // thumbnail and the field stays visible.
  const [typing, setTyping] = useState(false);
  const compactPreview = miniPreview || typing;
  const [liveOpen, setLiveOpen] = useState(false);
  const [doodleOpen, setDoodleOpen] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  const liveBarRef = useRef<HTMLDivElement>(null);
  const openDoodle = () => {
    setLiveOpen(false);
    setDoodleOpen(true);
  };

  const pickMode = (m: PanelMode) => {
    void switchTo(m);
    setGalleryOpen(false);
  };

  // Desktop keyboard shortcuts. Never fire while typing, and none of
  // them write to a panel (panel writes stay explicit clicks).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      const t = e.target as HTMLElement | null;
      if (t && (t.closest("input, textarea, select, [contenteditable=true]") || t.closest("[role=dialog]")))
        return;
      const list = panelsData ?? [];
      const idx = list.findIndex((p) => p.id === panelId);
      if (e.key === "/") {
        e.preventDefault();
        if (window.matchMedia("(min-width: 1024px)").matches) {
          setInspectorTab("modes");
          requestAnimationFrame(() => searchRef.current?.focus());
        } else {
          setGalleryOpen(true);
        }
      } else if (e.key === "?") {
        setShortcutsOpen(true);
      } else if (e.key === "[" || e.key === "]") {
        if (list.length === 0) return;
        const next = (idx + (e.key === "]" ? 1 : -1) + list.length) % list.length;
        setChosenPanelId(list[next].id);
      } else if (/^[1-9]$/.test(e.key)) {
        const p = list[Number(e.key) - 1];
        if (p) setChosenPanelId(p.id);
      } else if (e.key === "r") {
        // Reactions: focus the bar under the desktop preview, or open
        // the sheet on phones. Sending is still an explicit key/tap.
        if (window.matchMedia("(min-width: 1024px)").matches && liveBarRef.current) {
          liveBarRef.current.focus();
          liveBarRef.current.scrollIntoView({ block: "nearest" });
        } else {
          setLiveOpen(true);
        }
      } else if (e.key === "d") {
        setDoodleOpen(true);
      } else if (e.key === "s") {
        setInspectorTab("settings");
      } else if (e.key === "m") {
        setInspectorTab("modes");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [panelsData, panelId]);

  const hasPanels = (panelsData?.length ?? 0) > 0;

  // Phone-only: shrink the sticky viewfinder to a thumbnail when the
  // settings below need the room (paint, long forms, the keyboard).
  const shrinkToggle = (
    <button
      type="button"
      onClick={() => setMiniPreview((v) => !v)}
      aria-label={miniPreview ? "Enlarge preview" : "Shrink preview"}
      aria-pressed={miniPreview}
      className={`flex h-11 w-11 items-center justify-center rounded-full border border-white/10 bg-black/70 text-(--color-text-dim) backdrop-blur-md hover:text-(--color-text) lg:hidden ${FOCUS_RING}`}
    >
      {miniPreview ? (
        <ArrowsPointingOutIcon aria-hidden className="h-4 w-4" />
      ) : (
        <ArrowsPointingInIcon aria-hidden className="h-4 w-4" />
      )}
    </button>
  );

  /* ── pieces ──────────────────────────────────────────────────── */

  const settings = !activePanel ? null : activeMode === "text" ? (
    <div className="space-y-6">
      <Composer
        key={`${panelId}:text`}
        message={message}
        onMessageChange={(s) => {
          if (submitError) setSubmitError(false);
          setMessage(s);
        }}
        color={color}
        onColorChange={setColor}
        effects={effects}
        onEffectsChange={setEffects}
        onSubmit={handleSubmit}
        disabled={!isSubmittable}
        transmitFailed={submitError}
        panelName={activePanel.name}
      />
      <section aria-labelledby="queue-heading" className="space-y-3">
        <div className="flex items-baseline justify-between gap-3">
          <h3 id="queue-heading" className="text-[15px] font-semibold text-(--color-text)">
            Message queue
          </h3>
          <span className="text-[12px] text-(--color-text-faint)">
            The first 7 show on the panel · drag to reorder
          </span>
        </div>
        <EntriesList />
      </section>
    </div>
  ) : configReady ? (
    <scene.Composer key={`${panelId}:${activeMode}`} panelId={panelId} config={activeConfig} />
  ) : (
    <div className="plate space-y-3 p-4" aria-busy="true">
      <div className="h-4 w-24 animate-pulse rounded bg-white/5" />
      <div className="h-9 animate-pulse rounded-(--radius-control) bg-white/5" />
      <div className="h-9 animate-pulse rounded-(--radius-control) bg-white/5" />
      {config.error && !config.data ? (
        <p role="alert" className="text-[13px] text-(--color-danger)">
          Couldn&apos;t load {meta.label} settings. Retrying…
        </p>
      ) : (
        <p className="text-[13px] text-(--color-text-faint)">Loading {meta.label} settings…</p>
      )}
    </div>
  );

  const gallery = (opts: { autoFocus?: boolean; columns: string }) => (
    <ModeGallery
      current={activeMode}
      pending={pending}
      onPick={pickMode}
      searchRef={searchRef}
      autoFocusSearch={opts.autoFocus}
      columnsClass={opts.columns}
    />
  );

  return (
    <PanelContext.Provider value={panelId}>
      <div className="min-h-dvh lg:grid lg:h-dvh lg:grid-cols-[288px_minmax(0,1fr)_minmax(400px,460px)] lg:grid-rows-[auto_minmax(0,1fr)] lg:overflow-hidden">
        <div className="sticky top-0 z-30 lg:static lg:col-span-3">
          <AppHeader realtimeStatus={realtimeStatus} onShowShortcuts={() => setShortcutsOpen(true)} />
        </div>

        {/* Phone: panel pills. */}
        {hasPanels ? (
          <div className="px-4 pt-3 lg:hidden">
            <PanelSwitcher panelId={panelId} onChange={setChosenPanelId} variant="pills" />
          </div>
        ) : null}

        {/* Desktop: fleet rail. */}
        <aside
          aria-label="Fleet"
          className="hidden overflow-y-auto border-r border-(--color-border)/70 px-4 py-5 lg:block"
        >
          <h2 className={`${EYEBROW_CLASS} mb-3 px-1`}>Fleet</h2>
          <PanelSwitcher panelId={panelId} onChange={setChosenPanelId} variant="rail" />
          <div className="mt-6 space-y-1.5 px-1 text-[12px] text-(--color-text-faint)">
            <p className="flex items-center gap-2">
              <Kbd>1</Kbd>–<Kbd>9</Kbd> or <Kbd>[</Kbd> <Kbd>]</Kbd> switch panel
            </p>
            <p className="flex items-center gap-2">
              <Kbd>/</Kbd> find a mode · <Kbd>?</Kbd> all shortcuts
            </p>
          </div>
        </aside>

        <main
          id={PANEL_CONTENT_ID}
          role={hasPanels ? "tabpanel" : undefined}
          aria-labelledby={hasPanels && panelId ? `panel-tab-${panelId}` : undefined}
          className="contents"
        >
          {/* Stage: the preview. Sticky viewfinder on phones. */}
          <section
            aria-label="Preview"
            className="sticky top-[calc(56px+env(safe-area-inset-top))] z-20 bg-(--color-bg)/80 px-4 pt-3 pb-3 backdrop-blur-xl lg:static lg:flex lg:flex-col lg:items-center lg:justify-center-safe lg:overflow-y-auto lg:bg-transparent lg:px-8 lg:py-6 lg:backdrop-blur-none"
          >
            {activePanel ? (
              <div
                className={[
                  "flex items-center gap-4 lg:w-full lg:max-w-[min(100%,max(360px,calc(100dvh-440px)))] lg:flex-col lg:items-stretch lg:gap-5",
                  compactPreview ? "" : "flex-col",
                ].join(" ")}
              >
                <div
                  className={[
                    "relative mx-auto shrink-0 transition-[width] duration-300 lg:w-full",
                    compactPreview ? "w-[132px] lg:w-full" : "w-[min(100%,max(220px,40dvh))]",
                  ].join(" ")}
                >
                  <PreviewStage
                    scene={scene}
                    config={activeConfig}
                    mode={activeMode}
                    message={message}
                    color={color}
                    marqueeSpeed={effectiveMarqueeSpeed}
                    panel={activePanel}
                    offline={offline}
                    ready={configReady}
                    compact={compactPreview}
                    corner={compactPreview ? null : shrinkToggle}
                  />
                </div>
                {compactPreview ? (
                  <div className="flex min-w-0 flex-1 items-center gap-2 lg:hidden">
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-[15px] font-semibold">{meta.label}</p>
                      <p className="truncate text-[13px] text-(--color-text-dim)">
                        on {activePanel.name}
                        {offline ? " · offline" : activePanel.is_off ? " · off" : activePanel.is_paused ? " · paused" : ""}
                      </p>
                    </div>
                    {shrinkToggle}
                  </div>
                ) : null}
                <div className="hidden lg:block">
                  <PanelControls panel={activePanel} offline={offline} variant="inline" />
                </div>
                <div className="hidden rounded-(--radius-card) border border-(--color-border)/80 bg-(--color-surface)/50 p-4 lg:block">
                  <LivePanel
                    panel={activePanel}
                    panels={panelsData ?? []}
                    variant="inline"
                    onOpenDoodle={openDoodle}
                    barRef={liveBarRef}
                  />
                </div>
              </div>
            ) : (
              <div className="mx-auto w-[min(100%,max(220px,40dvh))] lg:w-full lg:max-w-[min(100%,calc(100dvh-210px))]">
                <MatrixFrame>
                  <div className="absolute inset-0 grid place-items-center p-6">
                    {panelsLoading ? (
                      <EmptyState variant="dashed" title="Finding your panels…" className="border-none" />
                    ) : (
                      <EmptyState
                        variant="dashed"
                        title="No panels yet"
                        detail="Connect a driver and it will appear here."
                        className="border-none"
                      />
                    )}
                  </div>
                </MatrixFrame>
              </div>
            )}
          </section>

          {/* Inspector. */}
          <section
            aria-label="Inspector"
            onFocus={(e) => {
              const el = e.target as HTMLElement;
              const textual =
                el instanceof HTMLTextAreaElement ||
                (el instanceof HTMLInputElement && /^(text|search|number|url|email)$/.test(el.type));
              if (textual && !window.matchMedia("(min-width: 1024px)").matches) setTyping(true);
            }}
            onBlur={() => setTyping(false)}
            className="px-4 pt-4 pb-[calc(96px+env(safe-area-inset-bottom))] lg:overflow-y-auto lg:border-l lg:border-(--color-border)/70 lg:px-6 lg:pt-6 lg:pb-10"
          >
            {activePanel ? (
              <>
                <div className="mb-4 flex items-start justify-between gap-3">
                  <div className="min-w-0">
                    <p className={EYEBROW_CLASS}>Showing on {activePanel.name}</p>
                    <h2
                      className="mt-1 font-display text-[30px] leading-[1.05] font-black tracking-[0.01em] text-(--color-text)"
                      style={{ textShadow: "0 0 18px rgb(255 255 255 / 0.08)" }}
                    >
                      {meta.label}
                    </h2>
                    <p className="mt-1 text-[13.5px] text-(--color-text-dim)">{meta.blurb}</p>
                  </div>
                  <button
                    type="button"
                    onClick={() => setGalleryOpen(true)}
                    className={`mt-1 inline-flex min-h-11 shrink-0 items-center gap-2 rounded-full border border-(--color-border-strong) bg-(--color-surface-2) px-4 text-[14px] font-semibold text-(--color-text) hover:border-(--color-accent)/60 lg:hidden ${FOCUS_RING}`}
                  >
                    <Squares2X2Icon aria-hidden className="h-4 w-4 text-(--color-accent)" />
                    Change
                  </button>
                </div>

                {offline ? (
                  <p className="mb-4 rounded-(--radius-control) border border-(--color-amber)/30 bg-(--color-amber)/8 px-3 py-2.5 text-[13px] text-(--color-amber)">
                    {activePanel.name} is offline. Changes are saved and apply when it reconnects.
                  </p>
                ) : activeMode !== "text" ? (
                  <p className="mb-4 flex items-center gap-2 text-[12.5px] text-(--color-text-faint)">
                    <span aria-hidden className="h-1.5 w-1.5 rounded-full bg-(--color-phosphor)" />
                    Edits go live on {activePanel.name} as you make them.
                  </p>
                ) : null}

                {/* Desktop tabs: Settings | Modes. */}
                <div
                  role="tablist"
                  aria-label="Inspector"
                  className="mb-4 hidden gap-1 rounded-full border border-(--color-border) bg-(--color-bg)/60 p-1 lg:flex"
                >
                  {(["settings", "modes"] as const).map((tab) => (
                    <button
                      key={tab}
                      role="tab"
                      type="button"
                      id={`inspector-tab-${tab}`}
                      aria-selected={inspectorTab === tab}
                      aria-controls={`inspector-panel-${tab}`}
                      tabIndex={inspectorTab === tab ? 0 : -1}
                      onClick={() => setInspectorTab(tab)}
                      onKeyDown={(e) => {
                        if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
                          const next = tab === "settings" ? "modes" : "settings";
                          setInspectorTab(next);
                          document.getElementById(`inspector-tab-${next}`)?.focus();
                        }
                      }}
                      className={[
                        "flex min-h-9 flex-1 items-center justify-center gap-2 rounded-full text-[13.5px] font-semibold transition-colors",
                        inspectorTab === tab
                          ? "bg-(--color-surface-3) text-(--color-text) shadow-[inset_0_1px_0_rgb(255_255_255/0.06)]"
                          : "text-(--color-text-dim) hover:text-(--color-text)",
                        FOCUS_RING,
                      ].join(" ")}
                    >
                      {tab === "settings" ? "Settings" : "All modes"}
                      <Kbd>{tab === "settings" ? "S" : "M"}</Kbd>
                    </button>
                  ))}
                </div>

                <div
                  id="inspector-panel-settings"
                  role="tabpanel"
                  aria-labelledby="inspector-tab-settings"
                  className={inspectorTab === "settings" ? "" : "lg:hidden"}
                >
                  {settings}
                </div>
                <div
                  id="inspector-panel-modes"
                  role="tabpanel"
                  aria-labelledby="inspector-tab-modes"
                  className={inspectorTab === "modes" ? "hidden lg:block" : "hidden"}
                >
                  {inspectorTab === "modes" ? gallery({ columns: "grid-cols-2 xl:grid-cols-3" }) : null}
                </div>
              </>
            ) : null}
          </section>
        </main>
      </div>

      {activePanel ? (
        <PanelControls
          panel={activePanel}
          offline={offline}
          variant="dock"
          onOpenModes={() => setGalleryOpen(true)}
          onOpenLive={() => setLiveOpen(true)}
        />
      ) : null}

      {activePanel ? (
        <>
          <Sheet
            open={liveOpen}
            onClose={() => setLiveOpen(false)}
            title="React"
            description={`Plays on ${activePanel.name} for a few seconds, over whatever is showing.`}
          >
            <LivePanel
              panel={activePanel}
              panels={panelsData ?? []}
              variant="sheet"
              onOpenDoodle={openDoodle}
            />
          </Sheet>
          <DoodleSheet
            open={doodleOpen}
            onClose={() => setDoodleOpen(false)}
            panel={activePanel}
            onSave={(cfg) =>
              switchTo("paint", {
                config: cfg,
                force: true,
                successMessage: `Saved to ${activePanel.name} as a painting.`,
              })
            }
          />
        </>
      ) : null}

      <Sheet
        open={galleryOpen}
        onClose={() => setGalleryOpen(false)}
        title="Choose a mode"
        description={activePanel ? `Tap one to show it on ${activePanel.name}.` : undefined}
        size="full"
      >
        {galleryOpen ? gallery({ columns: "grid-cols-2 sm:grid-cols-3" }) : null}
      </Sheet>

      <Sheet open={shortcutsOpen} onClose={() => setShortcutsOpen(false)} title="Keyboard shortcuts">
        <dl className="grid grid-cols-[auto_1fr] items-center gap-x-6 gap-y-3 pb-2 text-[14px]">
          {[
            ["/", "Search modes"],
            ["M / S", "Modes / Settings tab"],
            ["1 – 9", "Jump to panel"],
            ["R", "Reactions (then 1 – 7 to send one)"],
            ["D", "Doodle live on the panel"],
            ["[ ]", "Previous / next panel"],
            ["↵", "Send the message (in the message field)"],
            ["Esc", "Close a sheet or clear search"],
            ["?", "This list"],
          ].map(([k, v]) => (
            <div key={k} className="contents">
              <dt className="justify-self-start">
                <Kbd>{k}</Kbd>
              </dt>
              <dd className="text-(--color-text-muted)">{v}</dd>
            </div>
          ))}
        </dl>
      </Sheet>

      <Toaster />
    </PanelContext.Provider>
  );
}
