"use client";

import {
  PauseIcon,
  PlayIcon,
  PowerIcon,
  SparklesIcon,
  Squares2X2Icon,
} from "@heroicons/react/24/solid";
import { useEffect, useRef, useState } from "react";

import { BrightnessControl, SunIcon } from "./BrightnessControl";
import { FOCUS_RING, Spinner } from "./ui";

import { panels, type PanelIndexRow } from "@/utils/actions";
import { runWrite } from "@/utils/toast";

/**
 * The physical panel's transport: power, pause and brightness. These
 * write to the real panel, so each shows a pending state while in
 * flight, confirms with an Undo toast, and reports failures. Offline
 * panels keep the controls enabled (the change applies on reconnect)
 * and say so.
 *
 * `inline` sits under the preview on desktop; `dock` is the phone's
 * thumb-zone bar (fixed bottom, safe-area padded) and also hosts the
 * Modes button and a brightness pop-up.
 */
export function PanelControls({
  panel,
  offline,
  variant,
  onOpenModes,
  onOpenLive,
}: {
  panel: PanelIndexRow;
  offline: boolean;
  variant: "inline" | "dock";
  onOpenModes?: () => void;
  /** Dock only: open the reactions / doodle sheet. */
  onOpenLive?: () => void;
}) {
  const [busy, setBusy] = useState<"power" | "pause" | null>(null);
  const [brightOpen, setBrightOpen] = useState(false);
  const name = panel.name;

  // Power and pause are one-tap toggles whose result is visible on the
  // button itself, so they only speak up when the write fails (runWrite).
  const setOff = async (off: boolean) => {
    setBusy("power");
    await runWrite(() => panels.setOff.call(panel.id, off), `Couldn't turn ${name} ${off ? "off" : "on"}.`);
    setBusy(null);
  };

  const setPaused = async (paused: boolean) => {
    setBusy("pause");
    await runWrite(
      () => panels.setPaused.call(panel.id, paused),
      `Couldn't ${paused ? "pause" : "resume"} ${name}.`,
    );
    setBusy(null);
  };

  const powerLabel = panel.is_off ? "Turn on" : "Turn off";
  const pauseLabel = panel.is_paused ? "Resume" : "Pause";

  if (variant === "inline") {
    return (
      <div className="flex flex-wrap items-center gap-2">
        <TransportButton
          onClick={() => void setOff(!panel.is_off)}
          busy={busy === "power"}
          active={!panel.is_off}
          tone={panel.is_off ? "danger" : "on"}
          label={panel.is_off ? "Off" : "On"}
          ariaLabel={`${powerLabel} ${name}`}
          icon={<PowerIcon className="h-4 w-4" />}
        />
        <TransportButton
          onClick={() => void setPaused(!panel.is_paused)}
          busy={busy === "pause"}
          active={panel.is_paused}
          tone={panel.is_paused ? "amber" : "neutral"}
          label={pauseLabel}
          ariaLabel={`${pauseLabel} ${name}`}
          icon={panel.is_paused ? <PlayIcon className="h-4 w-4" /> : <PauseIcon className="h-4 w-4" />}
        />
        <div className="flex min-h-11 min-w-[220px] flex-1 items-center rounded-(--radius-md) border-[1.5px] border-(--color-border) bg-(--color-surface) pr-4 pl-3.5 shadow-(--shadow-key)">
          <BrightnessControl
            panelId={panel.id}
            brightness={panel.brightness ?? 1}
            panelName={name}
          />
        </div>
      </div>
    );
  }

  return (
    <>
      {brightOpen ? (
        <BrightnessPopover onClose={() => setBrightOpen(false)}>
          <BrightnessControl panelId={panel.id} brightness={panel.brightness ?? 1} panelName={name} />
        </BrightnessPopover>
      ) : null}
      <nav
        aria-label={`${name} controls`}
        className="fixed inset-x-0 bottom-0 z-40 px-3 pb-[calc(10px+env(safe-area-inset-bottom))] lg:hidden"
      >
        <div className="pg-float mx-auto grid max-w-xl grid-cols-5 gap-1 rounded-(--radius-lg) p-2">
          <DockButton
            onClick={() => void setOff(!panel.is_off)}
            busy={busy === "power"}
            label={panel.is_off ? "Off" : "On"}
            ariaLabel={`${powerLabel} ${name}`}
            tone={panel.is_off ? "danger" : "accent"}
            icon={<PowerIcon className="h-5 w-5" />}
          />
          <DockButton
            onClick={() => void setPaused(!panel.is_paused)}
            busy={busy === "pause"}
            label={pauseLabel}
            ariaLabel={`${pauseLabel} ${name}`}
            tone={panel.is_paused ? "amber" : "neutral"}
            icon={panel.is_paused ? <PlayIcon className="h-5 w-5" /> : <PauseIcon className="h-5 w-5" />}
          />
          <DockButton
            onClick={() => setBrightOpen((o) => !o)}
            label={`${Math.round((panel.brightness ?? 1) * 100)}%`}
            ariaLabel={`Brightness, ${Math.round((panel.brightness ?? 1) * 100)}%`}
            expanded={brightOpen}
            tone={brightOpen ? "accent" : "neutral"}
            icon={<SunIcon className="h-5 w-5" />}
          />
          <DockButton
            onClick={() => onOpenLive?.()}
            label="React"
            ariaLabel={`Reactions and doodles for ${name}`}
            tone="neutral"
            icon={<SparklesIcon className="h-5 w-5" />}
          />
          <DockButton
            onClick={() => onOpenModes?.()}
            label="Modes"
            ariaLabel="Browse modes"
            tone="neutral"
            icon={<Squares2X2Icon className="h-5 w-5" />}
          />
        </div>
      </nav>
    </>
  );
}

function TransportButton({
  onClick,
  busy,
  active,
  tone,
  label,
  ariaLabel,
  icon,
}: {
  onClick: () => void;
  busy: boolean;
  active: boolean;
  tone: "on" | "danger" | "amber" | "neutral";
  label: string;
  ariaLabel: string;
  icon: React.ReactNode;
}) {
  // Keys: "on" glows mint, off reads cherry, paused sunny; the label
  // always says the state too.
  const toneCls = {
    on: "[&>svg]:text-(--color-phosphor-text)",
    danger: "text-(--color-danger)",
    amber: "[&>svg]:text-(--color-amber-text)",
    neutral: "",
  }[tone];
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={ariaLabel}
      aria-pressed={active}
      aria-busy={busy || undefined}
      className={`pg-key ${toneCls} ${FOCUS_RING}`}
    >
      {busy ? <Spinner /> : icon}
      {label}
    </button>
  );
}

function DockButton({
  onClick,
  busy = false,
  label,
  ariaLabel,
  tone,
  icon,
  expanded,
}: {
  onClick: () => void;
  busy?: boolean;
  label: string;
  ariaLabel: string;
  tone: "accent" | "danger" | "amber" | "neutral";
  icon: React.ReactNode;
  expanded?: boolean;
}) {
  const toneCls = {
    accent: "text-(--color-text) [&>svg]:text-(--color-accent-deep) bg-(--color-surface-2)",
    danger: "text-(--color-danger)",
    amber: "text-(--color-text) [&>svg]:text-(--color-amber-text)",
    neutral: "text-(--color-text-muted)",
  }[tone];
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={ariaLabel}
      aria-busy={busy || undefined}
      aria-expanded={expanded}
      className={`flex min-h-13 flex-col items-center justify-center gap-0.5 rounded-(--radius-md) transition-[background-color,transform] active:translate-y-px active:bg-(--color-surface-3) ${toneCls} ${FOCUS_RING}`}
    >
      {busy ? <Spinner className="h-5 w-5" /> : icon}
      <span className="text-[12px] font-bold tabular-nums">{label}</span>
    </button>
  );
}

function BrightnessPopover({
  onClose,
  children,
}: {
  onClose: () => void;
  children: React.ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    const onDown = (e: PointerEvent) => {
      const t = e.target as HTMLElement;
      if (!ref.current?.contains(t) && !t.closest("[aria-expanded]")) onClose();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("pointerdown", onDown);
    ref.current?.querySelector<HTMLInputElement>("input")?.focus();
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("pointerdown", onDown);
    };
  }, [onClose]);
  return (
    <div
      ref={ref}
      role="group"
      aria-label="Brightness"
      className="pg-float fixed inset-x-3 bottom-[calc(96px+env(safe-area-inset-bottom))] z-40 animate-[var(--animate-rise)] rounded-(--radius-lg) px-4 py-3 lg:hidden"
    >
      <p className="mb-1 text-[14px] font-bold text-(--color-text)">Brightness</p>
      {children}
    </div>
  );
}
