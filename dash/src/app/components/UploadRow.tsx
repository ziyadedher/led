"use client";

import { ArrowUpTrayIcon } from "@heroicons/react/24/outline";
import { useRef, useState } from "react";

import { FOCUS_RING, Spinner } from "./ui";

/**
 * Shared upload control for the image / gif composers: a large drop
 * zone (tap to choose on phones, drag-and-drop on desktop) with a
 * filename/status readout.
 */
export function UploadRow({
  accept,
  idleLabel,
  busyLabel,
  busy,
  status,
  onFile,
}: {
  accept: string;
  idleLabel: string;
  busyLabel: string;
  busy: boolean;
  status: string;
  onFile: (file: File) => void;
}) {
  const fileInputRef = useRef<HTMLInputElement>(null);
  const [dragOver, setDragOver] = useState(false);

  return (
    <div className="space-y-2">
      <button
        type="button"
        onClick={() => fileInputRef.current?.click()}
        disabled={busy}
        aria-busy={busy}
        onDragOver={(e) => {
          e.preventDefault();
          setDragOver(true);
        }}
        onDragLeave={() => setDragOver(false)}
        onDrop={(e) => {
          e.preventDefault();
          setDragOver(false);
          const file = e.dataTransfer.files?.[0];
          if (file && !busy) onFile(file);
        }}
        className={[
          "flex min-h-20 w-full flex-col items-center justify-center gap-1.5 rounded-(--radius-card) border border-dashed px-4 py-4 text-center transition-colors",
          dragOver
            ? "border-(--color-accent) bg-(--color-accent)/10"
            : "border-(--color-border-strong) bg-(--color-bg)/40 hover:border-(--color-accent)/60 hover:bg-(--color-accent)/5",
          "disabled:cursor-progress disabled:opacity-70",
          FOCUS_RING,
        ].join(" ")}
      >
        <span className="flex items-center gap-2 text-[14px] font-semibold text-(--color-accent-deep) first-letter:uppercase">
          {busy ? (
            <Spinner />
          ) : (
            <ArrowUpTrayIcon aria-hidden className="h-4 w-4" />
          )}
          {busy ? busyLabel : idleLabel}
        </span>
        <span className="hidden text-[12px] text-(--color-text-faint) can-hover:block">
          or drop a file here
        </span>
      </button>
      <input
        ref={fileInputRef}
        type="file"
        accept={accept}
        className="hidden"
        onChange={(e) => {
          const file = e.target.files?.[0];
          if (file) onFile(file);
          e.target.value = "";
        }}
      />
      <p
        role="status"
        className="min-w-0 truncate font-mono text-[12px] text-(--color-text-faint)"
      >
        {status}
      </p>
    </div>
  );
}
