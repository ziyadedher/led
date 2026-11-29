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
import { pushToast, runWrite } from "@/utils/toast";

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

  const setOff = async (off: boolean, undoable = true) => {
    setBusy("power");
    const ok = await runWrite(
      () => panels.setOff.call(panel.id, off),
      `Couldn't turn ${name} ${off ? "off" : "on"}.`,
    );
    setBusy(null);
    if (ok && undoable) {
      pushToast(
        off
          ? `${name} is off. Its mode and messages are kept.`
          : `${name} is back on.`,
        {
          key: "power",
          tone: offline ? "info" : "success",
          action: { label: "Undo", run: () => void setOff(!off, false) },
        },
      );
    }
  };

  const setPaused = async (paused: boolean, undoable = true) => {
    setBusy("pause");
    const ok = await runWrite(
      () => panels.setPaused.call(panel.id, paused),
      `Couldn't ${paused ? "pause" : "resume"} ${name}.`,
    );
    setBusy(null);
    if (ok && undoable) {
      pushToast(paused ? `${name} is paused on this frame.` : `${name} is playing again.`, {
        key: "pause",
        action: { label: "Undo", run: () => void setPaused(!paused, false) },
      });
    }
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
        <div className="flex min-w-[220px] flex-1 items-center rounded-full border border-(--color-border) bg-(--color-surface)/70 pr-4 pl-3.5">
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
        className="pb-safe fixed inset-x-0 bottom-0 z-40 border-t border-(--color-border) bg-(--color-bg)/92 px-2 pt-1.5 backdrop-blur-xl lg:hidden"
      >
        <div className="mx-auto grid max-w-xl grid-cols-5 gap-1">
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
  const toneCls = {
    on: "border-(--color-accent)/60 bg-(--color-accent)/12 text-(--color-accent)",
    danger: "border-(--color-danger)/50 bg-(--color-danger)/10 text-(--color-danger)",
    amber: "border-(--color-amber)/50 bg-(--color-amber)/10 text-(--color-amber)",
    neutral:
      "border-(--color-border) bg-(--color-surface)/70 text-(--color-text-muted) hover:text-(--color-text) hover:border-(--color-border-strong)",
  }[tone];
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={ariaLabel}
      aria-pressed={active}
      aria-busy={busy || undefined}
      className={`inline-flex min-h-11 items-center gap-2 rounded-full border px-4 text-[14px] font-semibold transition-colors ${toneCls} ${FOCUS_RING}`}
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
    accent: "text-(--color-accent)",
    danger: "text-(--color-danger)",
    amber: "text-(--color-amber)",
    neutral: "text-(--color-text-muted)",
  }[tone];
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={ariaLabel}
      aria-busy={busy || undefined}
      aria-expanded={expanded}
      className={`flex min-h-14 flex-col items-center justify-center gap-1 rounded-[14px] transition-colors active:bg-(--color-surface-3) ${toneCls} ${FOCUS_RING}`}
    >
      {busy ? <Spinner className="h-5 w-5" /> : icon}
      <span className="text-[11.5px] font-semibold tabular-nums">{label}</span>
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
      className="fixed inset-x-3 bottom-[calc(80px+env(safe-area-inset-bottom))] z-40 animate-[var(--animate-rise)] rounded-(--radius-card) border border-(--color-border-strong) bg-(--color-surface-2)/96 px-4 py-3 shadow-[0_20px_50px_-20px_rgb(0_0_0/0.95)] backdrop-blur-xl lg:hidden"
    >
      <p className="mb-1 text-[13px] font-medium text-(--color-text-muted)">Brightness</p>
      {children}
    </div>
  );
}
