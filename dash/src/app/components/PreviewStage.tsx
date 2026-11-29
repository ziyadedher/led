"use client";

import { ExclamationTriangleIcon } from "@heroicons/react/20/solid";
import { useEffect, useMemo, useState } from "react";

import { MatrixPreview } from "./MatrixPreview";
import { STATE_LABEL, STATE_LAMP } from "./PanelSwitcher";
import { Lamp } from "./ui";

import type { ColorState } from "@/app/components/ColorPicker";
import { type SCENES } from "@/app/scenes";
import { defaultLifeConfig, type LifeSceneConfig } from "@/app/scenes/types";
import { useLifeScene } from "@/app/scenes/life";
import type { PanelIndexRow, PanelMode } from "@/utils/actions";
import { onLive, overlayLabel, useLiveChannel } from "@/utils/live";
import { relativeTime } from "@/utils/offline";
import { TIME_MODES } from "@/utils/matrix/timeModes";
import { wasmSupported } from "@/utils/matrix/wasm";
import { useNow } from "@/utils/useNow";
import { useReducedMotion } from "@/utils/useReducedMotion";


/**
 * Builds the scene the preview renders and frames it with status
 * badges. It owns the fast-changing inputs (the 1 Hz clock for
 * time-of-day modes, the Life lattice) so that ticking re-renders only
 * this subtree, not the whole page and every composer.
 */
export function PreviewStage({
  scene,
  config,
  mode,
  message,
  color,
  marqueeSpeed,
  panel,
  offline,
  ready,
  compact = false,
  corner,
}: {
  /** Mini viewfinder: hide the badges (the page shows text beside it). */
  compact?: boolean;
  /** Control rendered in the top-right corner (e.g. shrink toggle). */
  corner?: React.ReactNode;
  scene: (typeof SCENES)[PanelMode];
  config: unknown;
  mode: PanelMode;
  message: string;
  color: ColorState;
  marqueeSpeed: number;
  panel: PanelIndexRow;
  offline: boolean;
  /** False while the panel's config is still loading. */
  ready: boolean;
}) {
  const now = useNow(1_000);
  // Frozen while paused/off, mirroring the driver's freeze-on-pause
  // for time-of-day scenes (the memo below then stops re-sampling).
  const clockTick =
    TIME_MODES.has(mode) && !panel.is_paused && !panel.is_off ? now : 0;

  const reducedMotion = useReducedMotion();
  const lifeConfig = mode === "life" ? (config as LifeSceneConfig) : FALLBACK_LIFE;
  const lifeScene = useLifeScene(
    lifeConfig,
    mode === "life" && ready && !reducedMotion && !panel.is_paused && !panel.is_off,
  );

  const frame = useMemo(
    () =>
      scene.buildFrame(config, { message, color, marqueeSpeed, lifeScene }),
    // clockTick re-samples wall-clock time for time-of-day modes only;
    // other modes would otherwise re-serialise their scene every second.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [scene, config, message, color, marqueeSpeed, lifeScene, clockTick],
  );

  // Live layers: join the panel's broadcast topic (reactions from
  // other people show here too) and caption what's playing — the
  // caption is plain DOM, so it also works without WebAssembly.
  useLiveChannel(panel.id);
  const [caption, setCaption] = useState<string | null>(null);
  // Without WASM the preview shows an "approximate" badge at the
  // bottom; lift the caption above it.
  const [liftCaption, setLiftCaption] = useState(false);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const off = onLive(panel.id, {
      overlay: (e, from) => {
        const what = e.kind === "toast" ? `“${e.text ?? ""}”` : overlayLabel(e.kind);
        setCaption(from === "me" ? `${what} → ${panel.name}` : `${what} from someone`);
        setLiftCaption(!wasmSupported());
        clearTimeout(timer);
        timer = setTimeout(() => setCaption(null), 2600);
      },
    });
    return () => {
      off();
      clearTimeout(timer);
      setCaption(null);
    };
  }, [panel.id, panel.name]);

  const state = offline ? "offline" : panel.is_off ? "off" : panel.is_paused ? "paused" : "live";
  const lamp = STATE_LAMP[state];
  const draft = mode === "text" && message.length > 0;

  return (
    <div className="relative">
      <MatrixPreview
        mode={frame}
        offline={offline}
        isPaused={panel.is_paused}
        isOff={panel.is_off}
        brightness={panel.brightness ?? 1}
        label={`Preview of ${panel.name}`}
        live
      />
      {offline && !compact ? (
        // One place for "this panel is offline", overlaid on the screen
        // so switching panels never moves the layout.
        <div className="pointer-events-none absolute inset-x-0 bottom-0 z-20 flex justify-center p-4 sm:p-7">
          <p
            role="status"
            className="pg-float flex max-w-full items-start gap-2 rounded-(--radius-md) px-3 py-2 text-left sm:gap-2.5 sm:px-3.5 sm:py-2.5"
          >
            <ExclamationTriangleIcon aria-hidden className="mt-0.5 h-4 w-4 shrink-0 text-(--color-amber-text)" />
            <span className="min-w-0 flex-1">
              <span className="block truncate text-[13px] font-bold text-(--color-text) sm:text-[13.5px]">
                {panel.name} is offline
                <span className="font-normal text-(--color-text-muted)"> · <span className="max-sm:hidden">seen </span>{relativeTime(panel.last_seen, now)}</span>
              </span>
              <span className="block text-[12.5px] text-(--color-text-muted) max-sm:hidden">
                Settings apply when it&apos;s back. Reactions won&apos;t reach it.
              </span>
            </span>
          </p>
        </div>
      ) : null}
      {caption && !compact && !offline ? (
        <p
          role="status"
          className={`pointer-events-none absolute inset-x-0 bottom-0 z-20 flex justify-center p-4 sm:p-5 ${liftCaption ? "mb-9" : ""}`}
        >
          <span className="pg-sticker max-w-full animate-[var(--animate-rise)] truncate normal-case tracking-normal text-[12.5px]">
            {caption}
          </span>
        </p>
      ) : null}
      {compact ? null : (
        <div className="pointer-events-none absolute inset-x-0 top-0 z-20 flex items-start gap-2 p-6 sm:p-7">
          <span className="pg-sticker">
            <Lamp tone={lamp.tone} glow={false} />
            {STATE_LABEL[state]}
          </span>
          {draft ? (
            <span className="pg-sticker pg-sticker--draft whitespace-nowrap">
              Draft
            </span>
          ) : null}
          <span className="flex-1" />
          {corner ? <span className="pointer-events-auto -m-2">{corner}</span> : null}
        </div>
      )}
      {compact && corner ? (
        <span className="absolute -top-1 -right-1 z-20">{corner}</span>
      ) : null}
    </div>
  );
}

const FALLBACK_LIFE = defaultLifeConfig();
