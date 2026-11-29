"use client";

import {
  CheckCircleIcon,
  ExclamationTriangleIcon,
  InformationCircleIcon,
  XMarkIcon,
} from "@heroicons/react/20/solid";
import { useSyncExternalStore } from "react";
import { createPortal } from "react-dom";

import { FOCUS_RING } from "./ui";

import { dismissToast, useToasts } from "@/utils/toast";

/**
 * Toast stack. Two live regions: polite for confirmations, assertive
 * (role=alert) for failures. Just under the header on every screen:
 * clear of the phone dock, its pop-overs and the field being typed in,
 * and wide enough on desktop to read in one line.
 *
 * Portaled to a direct child of <body>, above dialogs: a Headless UI
 * Dialog marks the page tree inert and stacks over it, which hid
 * (and disabled) error/Retry toasts raised from inside the React and
 * Doodle sheets. Body-level siblings are left interactive, and Headless
 * UI treats clicks there as inside the dialog, so tapping Retry doesn't
 * dismiss the open sheet.
 */
const noopSubscribe = () => () => {};

export function Toaster() {
  const toasts = useToasts();
  const mounted = useSyncExternalStore(
    noopSubscribe,
    () => true,
    () => false,
  );
  const polite = toasts.filter((t) => t.tone !== "error");
  const errors = toasts.filter((t) => t.tone === "error");
  if (!mounted) return null;

  return createPortal(
    <div className="pointer-events-none fixed inset-x-0 top-[calc(64px+env(safe-area-inset-top))] z-[60] flex flex-col items-center gap-2 px-4">
      <div role="alert" className="contents">
        {errors.map((t) => (
          <ToastCard key={t.id} toast={t} />
        ))}
      </div>
      <div role="status" aria-live="polite" className="contents">
        {polite.map((t) => (
          <ToastCard key={t.id} toast={t} />
        ))}
      </div>
    </div>,
    document.body,
  );
}

function ToastCard({ toast }: { toast: ReturnType<typeof useToasts>[number] }) {
  const Icon =
    toast.tone === "error"
      ? ExclamationTriangleIcon
      : toast.tone === "success"
        ? CheckCircleIcon
        : InformationCircleIcon;
  const tone =
    toast.tone === "error"
      ? "text-(--color-danger)"
      : toast.tone === "success"
        ? "text-(--color-phosphor-text)"
        : "text-(--color-sky)";
  return (
    <div className="pg-float pointer-events-auto relative flex w-full max-w-lg animate-[var(--animate-rise)] items-center gap-3 rounded-(--radius-lg) py-2 pr-2 pl-3.5 before:absolute before:-top-[7px] before:left-7 before:h-3 before:w-3 before:rotate-45 before:rounded-tl-[3px] before:border-t-[1.5px] before:border-l-[1.5px] before:border-(--color-border) before:bg-(--color-surface)">
      <Icon aria-hidden className={`h-5 w-5 shrink-0 ${tone}`} />
      <p className="min-w-0 flex-1 text-[14px] text-(--color-text)">{toast.message}</p>
      {toast.action ? (
        <button
          type="button"
          onClick={() => {
            toast.action!.run();
            dismissToast(toast.id);
          }}
          className={`min-h-8 shrink-0 rounded-full bg-(--color-surface-2) px-3 text-[13px] font-extrabold text-(--color-accent-deep) coarse:min-h-10 ${FOCUS_RING}`}
        >
          {toast.action.label}
        </button>
      ) : null}
      <button
        type="button"
        onClick={() => dismissToast(toast.id)}
        aria-label="Dismiss"
        className={`flex h-9 w-9 shrink-0 items-center justify-center rounded-[8px] text-(--color-text-faint) hover:text-(--color-text) coarse:h-11 coarse:w-11 ${FOCUS_RING}`}
      >
        <XMarkIcon aria-hidden className="h-4 w-4" />
      </button>
    </div>
  );
}
