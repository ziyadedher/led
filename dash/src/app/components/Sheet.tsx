"use client";

import { Dialog, DialogPanel, DialogTitle } from "@headlessui/react";
import { XMarkIcon } from "@heroicons/react/20/solid";

import { FOCUS_RING } from "./ui";

/**
 * Bottom sheet on phones, centred dialog on desktop. Headless UI gives
 * focus trapping, Escape and scroll lock; the slide/fade is CSS and is
 * flattened by the global reduced-motion rule.
 */
export function Sheet({
  open,
  onClose,
  title,
  description,
  children,
  size = "md",
}: {
  open: boolean;
  onClose: () => void;
  title: string;
  description?: string;
  children: React.ReactNode;
  /** "full" = near full-height on phones (galleries). */
  size?: "md" | "full";
}) {
  return (
    <Dialog open={open} onClose={onClose} transition className="relative z-50">
      <div
        aria-hidden
        className="fixed inset-0 bg-black/65 backdrop-blur-[2px] transition-opacity duration-200 data-closed:opacity-0"
      />
      <div className="fixed inset-0 flex items-end justify-center lg:items-center lg:p-8">
        <DialogPanel
          transition
          className={[
            "flex w-full flex-col overflow-hidden border border-(--color-border-strong) bg-(--color-surface) shadow-[0_-20px_60px_-20px_rgb(0_0_0/0.9)]",
            "rounded-t-[24px] lg:max-w-2xl lg:rounded-[24px]",
            size === "full" ? "h-[92dvh] lg:h-[min(80dvh,820px)]" : "max-h-[85dvh]",
            "transition duration-250 ease-out data-closed:translate-y-8 data-closed:opacity-0 lg:data-closed:translate-y-2 lg:data-closed:scale-[0.98]",
          ].join(" ")}
        >
          <div aria-hidden className="mx-auto mt-2 h-1 w-10 shrink-0 rounded-full bg-(--color-border-strong) lg:hidden" />
          <div className="flex shrink-0 items-start justify-between gap-3 px-5 pt-3 pb-3 lg:pt-5">
            <div className="min-w-0">
              <DialogTitle className="text-[17px] font-semibold text-(--color-text)">
                {title}
              </DialogTitle>
              {description ? (
                <p className="mt-0.5 text-[13px] text-(--color-text-dim)">{description}</p>
              ) : null}
            </div>
            <button
              type="button"
              onClick={onClose}
              aria-label="Close"
              className={`-mr-2 flex h-10 w-10 shrink-0 items-center justify-center rounded-full text-(--color-text-dim) hover:bg-(--color-surface-3) hover:text-(--color-text) coarse:h-11 coarse:w-11 ${FOCUS_RING}`}
            >
              <XMarkIcon aria-hidden className="h-5 w-5" />
            </button>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-5 pb-[max(env(safe-area-inset-bottom),20px)]">
            {children}
          </div>
        </DialogPanel>
      </div>
    </Dialog>
  );
}
