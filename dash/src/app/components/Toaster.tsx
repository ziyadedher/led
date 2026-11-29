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
 * (role=alert) for failures. Under the header on phones, so it never
 * covers the dock, its pop-overs or the field being typed in; on desktop
 * it lives at the foot of the fleet column, which has free space, instead
 * of over the reactions bar.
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
    <div className="pointer-events-none fixed inset-x-0 top-[calc(64px+env(safe-area-inset-top))] z-[60] flex flex-col items-center gap-2 px-4 lg:top-auto lg:right-auto lg:bottom-6 lg:left-4 lg:w-[256px] lg:items-stretch lg:px-0">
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
        ? "text-(--color-phosphor)"
        : "text-(--color-accent)";
  return (
    <div className="pointer-events-auto flex w-full max-w-md animate-[var(--animate-rise)] items-center gap-3 rounded-(--radius-card) border border-(--color-border-strong) bg-(--color-surface-2)/95 py-2 pr-2 pl-3.5 shadow-[0_16px_40px_-12px_rgb(0_0_0/0.9)] backdrop-blur-md">
      <Icon aria-hidden className={`h-5 w-5 shrink-0 ${tone}`} />
      <p className="min-w-0 flex-1 text-[14px] text-(--color-text)">{toast.message}</p>
      {toast.action ? (
        <button
          type="button"
          onClick={() => {
            toast.action!.run();
            dismissToast(toast.id);
          }}
          className={`min-h-9 shrink-0 rounded-[8px] px-3 text-[14px] font-semibold text-(--color-accent) hover:bg-(--color-accent)/10 coarse:min-h-11 ${FOCUS_RING}`}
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
