"use client";

import { CheckIcon } from "@heroicons/react/16/solid";
import { useEffect, useRef, useState } from "react";

import { AccentButton } from "./AccentButton";
import { ColorPicker, type ColorState } from "./ColorPicker";
import { ComposerShell } from "./ComposerShell";
import { EffectsPanel, type EffectsState } from "./EffectsPanel";
import { Alert } from "./ui";

const MAX_LEN = 64;

/**
 * Text-mode composer: message field, color, scroll speed and the one
 * primary action (Send). The preview shows the unsent draft with a
 * "Draft" badge, so it can't be mistaken for what's on the panel.
 */
export function Composer({
  message,
  onMessageChange,
  color,
  onColorChange,
  effects,
  onEffectsChange,
  onSubmit,
  disabled,
  transmitFailed = false,
  panelName,
}: {
  message: string;
  onMessageChange: (s: string) => void;
  color: ColorState;
  onColorChange: (c: ColorState) => void;
  effects: EffectsState;
  onEffectsChange: (e: EffectsState) => void;
  onSubmit: () => Promise<void> | void;
  disabled: boolean;
  /** True when the last send threw; cleared when the message is edited. */
  transmitFailed?: boolean;
  panelName?: string;
}) {
  const [submitting, setSubmitting] = useState(false);
  const [acked, setAcked] = useState(false);
  const ackTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(
    () => () => {
      if (ackTimer.current) clearTimeout(ackTimer.current);
    },
    [],
  );

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (disabled || submitting) return;
    setSubmitting(true);
    try {
      await onSubmit();
      // Refocus only on confirmed success — a refocus after a failure
      // would re-summon the mobile keyboard for nothing.
      inputRef.current?.focus();
      setAcked(true);
      if (ackTimer.current) clearTimeout(ackTimer.current);
      ackTimer.current = setTimeout(() => setAcked(false), 1800);
    } catch {
      // Failure state is owned by the parent (transmitFailed).
    } finally {
      setSubmitting(false);
    }
  };

  const status = submitting
    ? "Sending…"
    : transmitFailed
      ? "Send failed"
      : acked
        ? "Sent"
        : message.length === 0
          ? "Type a message"
          : "Ready";

  const near = message.length >= MAX_LEN - 16;
  const full = message.length >= MAX_LEN - 6;
  const countTone = full
    ? "text-(--color-danger)"
    : near
      ? "text-(--color-amber-text)"
      : "text-(--color-text-faint)";

  return (
    <ComposerShell
      title="Message"
      heading="New message"
      status={status}
      ariaLabel="Message composer"
      padded={false}
    >
      <form
        onSubmit={handleSubmit}
        className="relative space-y-5 px-4 py-4"
      >
        {submitting ? (
          <span
            aria-hidden
            className="tape-stripes pointer-events-none absolute inset-0 animate-[var(--animate-tape)] rounded-b-(--radius-card)"
          />
        ) : null}

        <div className="space-y-1.5">
          <div className="flex items-baseline justify-between">
            <label
              htmlFor="msg"
              className="text-[13px] font-medium text-(--color-text-muted)"
            >
              Message
            </label>
            <span
              id="msg-count"
              className={`font-mono text-[12px] tabular-nums ${countTone}`}
            >
              {message.length}/{MAX_LEN}
            </span>
          </div>
          <div className="relative">
            <input
              id="msg"
              ref={inputRef}
              type="text"
              value={message}
              maxLength={MAX_LEN}
              onChange={(e) => onMessageChange(e.target.value.slice(0, MAX_LEN))}
              placeholder="Say something to the wall"
              disabled={submitting}
              autoComplete="off"
              spellCheck={false}
              enterKeyHint="send"
              aria-describedby="msg-count"
              className="h-12 w-full rounded-(--radius-control) border border-(--color-border-strong) bg-(--color-bg)/70 px-3.5 font-mono text-[16px] text-(--color-text) placeholder:text-(--color-text-faint) focus:border-(--color-accent) focus:ring-2 focus:ring-(--color-accent-fade) focus:outline-none disabled:opacity-60"
            />
            <span
              aria-hidden
              className="pointer-events-none absolute inset-x-3 bottom-0 h-0.5 overflow-hidden rounded-full"
            >
              <span
                className="block h-full rounded-full transition-[width,background-color]"
                style={{
                  width: `${(message.length / MAX_LEN) * 100}%`,
                  background: full
                    ? "var(--color-danger)"
                    : near
                      ? "var(--color-amber)"
                      : "var(--color-accent)",
                }}
              />
            </span>
          </div>
        </div>

        <ColorPicker value={color} onChange={onColorChange} />

        <EffectsPanel
          value={effects}
          onChange={onEffectsChange}
          messageLength={message.length}
        />

        {transmitFailed ? (
          <Alert>Couldn&apos;t send. Your message is kept; try again.</Alert>
        ) : null}

        <AccentButton
          type="submit"
          label={
            submitting
              ? "Sending…"
              : panelName
                ? `Send to ${panelName}`
                : "Send"
          }
          kbd="↵"
          busy={submitting}
          disabled={disabled || submitting}
        />
        <p
          aria-hidden
          className={[
            "-mt-2 flex items-center justify-center gap-1 text-[13px] font-medium text-(--color-phosphor-text) transition-opacity duration-500",
            acked ? "opacity-100" : "opacity-0",
          ].join(" ")}
        >
          <CheckIcon className="h-4 w-4" /> Sent: it&apos;s in the queue
        </p>
      </form>
    </ComposerShell>
  );
}
