"use client";

import { useSyncExternalStore } from "react";

/**
 * Tiny global toast store. Every panel write used to be
 * fire-and-forget (`void panels.setX.call(...)`): a failure rolled the
 * optimistic cache back with no explanation and surfaced as an
 * "Uncaught (in promise)". Writes now go through `runWrite`, which
 * reports failures here; <Toaster> renders them in an aria-live region.
 */
export type ToastTone = "info" | "success" | "error";

export type Toast = {
  id: number;
  message: string;
  tone: ToastTone;
  /** Optional single action, e.g. Undo / Retry. */
  action?: { label: string; run: () => void };
  /** Auto-dismiss after this many ms (0 = sticky). */
  duration: number;
};

let toasts: Toast[] = [];
let nextId = 1;
const listeners = new Set<() => void>();
const timers = new Map<number, ReturnType<typeof setTimeout>>();

const emit = () => {
  listeners.forEach((l) => l());
};

export function dismissToast(id: number) {
  const t = timers.get(id);
  if (t) clearTimeout(t);
  timers.delete(id);
  toasts = toasts.filter((x) => x.id !== id);
  emit();
}

export function pushToast(
  message: string,
  opts: {
    tone?: ToastTone;
    action?: Toast["action"];
    duration?: number;
    /** Replace any live toast with the same key (e.g. repeated brightness errors). */
    key?: string;
  } = {},
): number {
  const tone = opts.tone ?? "info";
  const duration = opts.duration ?? (tone === "error" ? 7000 : 4500);
  const id = nextId++;
  if (opts.key) {
    for (const t of toasts) if (keyOf.get(t.id) === opts.key) dismissToast(t.id);
    keyOf.set(id, opts.key);
  }
  // One confirmation at a time (a newer one supersedes the last); errors
  // stack, capped at three, so a failure is never pushed off-screen.
  if (tone !== "error") for (const t of toasts) if (t.tone !== "error") dismissToast(t.id);
  toasts = [...toasts.slice(-2), { id, message, tone, action: opts.action, duration }];
  if (duration > 0) {
    timers.set(
      id,
      setTimeout(() => dismissToast(id), duration),
    );
  }
  emit();
  return id;
}
const keyOf = new Map<number, string>();

const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => listeners.delete(l);
};

const EMPTY: Toast[] = [];

export function useToasts(): Toast[] {
  return useSyncExternalStore(
    subscribe,
    () => toasts,
    () => EMPTY,
  );
}

/**
 * Await a write and report a failure as an error toast (with an
 * optional retry). Never rejects: callers can fire it from event
 * handlers without `void`-ing an unhandled rejection. Resolves `true`
 * on success.
 */
export async function runWrite(
  write: () => Promise<unknown>,
  failure: string,
  opts: { retry?: boolean } = {},
): Promise<boolean> {
  try {
    await write();
    return true;
  } catch (err) {
    console.error(failure, err);
    pushToast(failure, {
      tone: "error",
      key: failure,
      action:
        opts.retry === false
          ? undefined
          : { label: "Retry", run: () => void runWrite(write, failure, opts) },
    });
    return false;
  }
}
