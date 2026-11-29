"use client";

import {
  Bars3Icon,
  ChevronDownIcon,
  ChevronUpIcon,
  TrashIcon,
} from "@heroicons/react/16/solid";
import {
  AnimatePresence,
  Reorder,
  useDragControls,
} from "framer-motion";
import { useContext, useEffect, useRef, useState } from "react";

import { PanelContext } from "@/app/context";
import {
  Alert,
  EmptyState,
  FOCUS_RING,
  Lamp,
} from "@/app/components/ui";
import { entries, type TextEntryItem } from "@/utils/actions";

const VISIBLE_SLOTS = 7;

// How long an armed delete confirm stays live before disarming itself.
// Long enough to read and reach the button, short enough that a
// forgotten confirm isn't a landmine for the next tap.
const CONFIRM_DISARM_MS = 4000;

export function EntriesList() {
  const panelId = useContext(PanelContext);
  const entriesData = entries.get.useSWR(panelId);
  const scrollData = entries.scroll.get.useSWR(panelId);

  // Local order is held ONLY while a drag is in progress (framer-motion
  // needs a stable `values` array to animate against mid-drag). On drag
  // end we commit once; otherwise we render straight from the SWR cache,
  // whose optimistic update is owned by actions.ts.
  const [dragOrder, setDragOrder] = useState<TextEntryItem[] | null>(null);
  // Inline error surfaced when a reorder/delete round-trip fails. The
  // optimistic cache rolls back in actions.ts; this tells the user why
  // the list snapped back.
  const [actionError, setActionError] = useState<string | null>(null);
  // Row pending delete confirmation — a first click arms it, a second
  // (or the explicit confirm button) commits. Guards against fat-finger
  // deletes from the tiny per-row control.
  const [confirmingId, setConfirmingId] = useState<string | null>(null);

  // An armed confirm must not survive a panel switch — the next panel's
  // queue would render with a live "delete" button on whatever row
  // happens to share the id-less slot. Render-time adjust, matching the
  // `effectsPanelId` idiom in page.tsx.
  const [confirmPanelId, setConfirmPanelId] = useState(panelId);
  if (confirmPanelId !== panelId) {
    setConfirmPanelId(panelId);
    setConfirmingId(null);
  }

  // Auto-disarm a confirm the user walked away from.
  useEffect(() => {
    if (confirmingId === null) return;
    const timer = setTimeout(() => setConfirmingId(null), CONFIRM_DISARM_MS);
    return () => clearTimeout(timer);
  }, [confirmingId]);

  const serverItems = entriesData.data?.entries ?? [];
  const items = dragOrder ?? serverItems;

  if (entriesData.isLoading) {
    return <EmptyState variant="block" title="Loading messages…" />;
  }
  if (entriesData.error || !entriesData.data) {
    return <Alert center>Couldn&apos;t load the message queue.</Alert>;
  }
  if (items.length === 0) {
    return (
      <EmptyState
        title="Nothing on the wall yet"
        detail="Send a message and it shows up here and on the panel."
      />
    );
  }

  const scroll = scrollData.data?.scroll ?? 0;
  const visibleCount = Math.min(VISIBLE_SLOTS, items.length - scroll);

  // During a drag framer-motion fires onReorder on every intermediate
  // position. We only stash the new order locally here — committing on
  // each move spammed N parallel UPDATEs per pixel of travel.
  const handleReorder = (next: TextEntryItem[]) => {
    setDragOrder(next);
  };

  // Commit the final order exactly once when the drag settles. Compare
  // against the server order so a click (no actual move) is a no-op.
  const handleReorderCommit = async () => {
    const next = dragOrder;
    if (!next) return;
    const serverIds = serverItems.map((e) => e.id).join(",");
    const nextIds = next.map((e) => e.id);
    if (nextIds.join(",") === serverIds) {
      setDragOrder(null);
      return;
    }
    setActionError(null);
    try {
      await entries.reorder.call(panelId, nextIds);
    } catch {
      // actions.ts already rolled back the optimistic cache; tell the
      // user why the list jumped back.
      setActionError("Couldn't reorder; the previous order is back.");
    } finally {
      // Drop back to the (now-authoritative or rolled-back) SWR cache.
      setDragOrder(null);
    }
  };

  // Keyboard/tap alternative to drag — order decides what's on-air, so
  // it can't be drag-only. Swap against the SERVER order, not the
  // rendered one, so a stale mid-drag snapshot can't be committed.
  const handleMove = async (entry: TextEntryItem, direction: -1 | 1) => {
    const ids = serverItems.map((e) => e.id);
    const from = ids.indexOf(entry.id);
    const to = from + direction;
    if (from === -1 || to < 0 || to >= ids.length) return;
    [ids[from], ids[to]] = [ids[to], ids[from]];
    setActionError(null);
    try {
      await entries.reorder.call(panelId, ids);
    } catch {
      setActionError("Couldn't reorder; the previous order is back.");
    }
  };

  const handleDelete = async (entry: TextEntryItem) => {
    setConfirmingId(null);
    setActionError(null);
    try {
      await entries.delete.call(panelId, entry.id);
    } catch {
      setActionError(`Couldn't delete “${entry.data.text}”; it's been restored.`);
    }
  };

  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex items-center justify-between gap-3 text-[13px] text-(--color-text-dim)">
        <span>
          <span className="font-semibold text-(--color-phosphor-text)">{visibleCount}</span> on the
          panel
          {items.length > visibleCount ? (
            <>
              {" · "}
              <span className="font-semibold text-(--color-text)">
                {items.length - visibleCount}
              </span>{" "}
              waiting
            </>
          ) : null}
        </span>
        {/* Seven-slot meter mirroring the on-air window. */}
        <span aria-hidden className="flex gap-[3px]">
          {Array.from({ length: VISIBLE_SLOTS }, (_, slot) => (
            <span
              key={slot}
              className={[
                "h-2 w-2 rounded-full",
                slot < visibleCount ? "bg-(--color-phosphor)" : "bg-white/8",
              ].join(" ")}
              style={
                slot < visibleCount
                  ? { boxShadow: "0 0 5px var(--color-phosphor)" }
                  : undefined
              }
            />
          ))}
        </span>
      </div>

      {actionError ? <Alert>{actionError}</Alert> : null}

      <Reorder.Group
        axis="y"
        values={items}
        onReorder={handleReorder}
        className="flex flex-col gap-1.5"
      >
        <AnimatePresence initial={false}>
          {items.map((entry, index) => (
            <Row
              key={entry.id}
              entry={entry}
              index={index}
              total={items.length}
              visible={index >= scroll && index < scroll + VISIBLE_SLOTS}
              confirming={confirmingId === entry.id}
              onArm={() => {
                setActionError(null);
                setConfirmingId(entry.id);
              }}
              onCancel={() => setConfirmingId(null)}
              onDelete={() => void handleDelete(entry)}
              onMove={(direction) => void handleMove(entry, direction)}
              onDragCommit={() => void handleReorderCommit()}
            />
          ))}
        </AnimatePresence>
      </Reorder.Group>
    </div>
  );
}

// Per-row subcomponent so each row owns its useDragControls instance.
function Row({
  entry,
  index,
  total,
  visible,
  confirming,
  onArm,
  onCancel,
  onDelete,
  onMove,
  onDragCommit,
}: {
  entry: TextEntryItem;
  index: number;
  total: number;
  visible: boolean;
  confirming: boolean;
  onArm: () => void;
  onCancel: () => void;
  onDelete: () => void;
  onMove: (direction: -1 | 1) => void;
  onDragCommit: () => void;
}) {
  // Drag starts ONLY from the handle button (dragListener={false}).
  // With the whole row draggable, a touch swipe over the queue
  // reordered instead of scrolling the page.
  const controls = useDragControls();
  const text = entry.data.text;

  // When the armed confirm disarms (cancel / Escape / auto-timeout),
  // the focused confirm button unmounts and keyboard focus falls to
  // <body> — restore it to the trash button so the user keeps their
  // place in the queue. Gated on focus actually being orphaned, so a
  // 4s auto-disarm can't yank focus from wherever the user went next.
  const trashRef = useRef<HTMLButtonElement>(null);
  const wasConfirming = useRef(false);
  useEffect(() => {
    if (
      wasConfirming.current &&
      !confirming &&
      document.activeElement === document.body
    ) {
      trashRef.current?.focus();
    }
    wasConfirming.current = confirming;
  }, [confirming]);

  // Row controls are always visible on touch; on hover-capable
  // devices they fade in on hover/focus (keyboard users still reach
  // them — focus-within reveals).
  const revealOnHover =
    "can-hover:opacity-0 can-hover:group-hover:opacity-100 can-hover:group-focus-within:opacity-100";
  const iconBtn = `flex h-9 w-9 shrink-0 items-center justify-center rounded-[8px] text-(--color-text-faint) transition-colors hover:bg-(--color-surface-3) hover:text-(--color-text) disabled:opacity-30 disabled:hover:bg-transparent coarse:h-10 coarse:w-10 ${FOCUS_RING}`;

  return (
    <Reorder.Item
      value={entry}
      dragListener={false}
      dragControls={controls}
      onDragEnd={onDragCommit}
      initial={{ opacity: 0, y: -4 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0 }}
      transition={{ duration: 0.15 }}
      whileDrag={{
        scale: 1.015,
        boxShadow: "0 10px 30px rgba(0,0,0,0.6), 0 0 0 1px var(--color-accent)",
        zIndex: 10,
      }}
      className={[
        "group relative flex items-center gap-1 rounded-(--radius-control) border py-1 pr-1 pl-1 select-none",
        visible
          ? "border-(--color-phosphor)/25 bg-(--color-phosphor)/[0.05] shadow-[inset_3px_0_0_var(--color-phosphor)]"
          : "border-(--color-border) bg-(--color-surface)/60",
      ].join(" ")}
    >
      <button
        type="button"
        onPointerDown={(e) => controls.start(e)}
        className={`${iconBtn} cursor-grab touch-none active:cursor-grabbing`}
        aria-label={`Drag to reorder “${text}”`}
      >
        <Bars3Icon aria-hidden className="h-4 w-4" />
      </button>

      <span className="flex min-w-0 flex-1 flex-col py-1 pl-1">
        <span
          className={`truncate font-mono text-[14px] ${visible ? "text-(--color-text)" : "text-(--color-text-muted)"}`}
        >
          {text}
        </span>
        <span
          className={`flex items-center gap-1.5 text-[11.5px] ${visible ? "text-(--color-phosphor-text)" : "text-(--color-text-faint)"}`}
        >
          {visible ? <Lamp tone="phosphor" glow={false} className="h-1.5 w-1.5" /> : null}#{index + 1} ·{" "}
          {visible ? "On the panel" : "Waiting"}
        </span>
      </span>

      <span className={`flex shrink-0 items-center ${revealOnHover}`}>
        <button
          type="button"
          onClick={() => onMove(-1)}
          disabled={index === 0}
          className={iconBtn}
          aria-label={`Move “${text}” up to position ${index}`}
        >
          <ChevronUpIcon className="h-4 w-4" />
        </button>
        <button
          type="button"
          onClick={() => onMove(1)}
          disabled={index === total - 1}
          className={iconBtn}
          aria-label={`Move “${text}” down to position ${index + 2}`}
        >
          <ChevronDownIcon className="h-4 w-4" />
        </button>
      </span>

      {confirming ? (
        <span
          className="flex shrink-0 items-center gap-1"
          onKeyDown={(e) => {
            if (e.key === "Escape") onCancel();
          }}
        >
          <button
            type="button"
            autoFocus
            onClick={onDelete}
            className={`flex h-9 items-center rounded-[8px] bg-(--color-danger) px-3 text-[13px] font-semibold text-black coarse:h-10 ${FOCUS_RING}`}
            aria-label={`Confirm delete message “${text}”`}
          >
            Delete
          </button>
          <button
            type="button"
            onClick={onCancel}
            className={`flex h-9 items-center rounded-[8px] px-2.5 text-[13px] text-(--color-text-dim) hover:text-(--color-text) coarse:h-10 ${FOCUS_RING}`}
            aria-label="Cancel delete"
          >
            Cancel
          </button>
        </span>
      ) : (
        <button
          type="button"
          ref={trashRef}
          onClick={onArm}
          className={`${iconBtn} hover:text-(--color-danger) ${revealOnHover}`}
          aria-label={`Delete message “${text}”`}
        >
          <TrashIcon className="h-4 w-4" />
        </button>
      )}
    </Reorder.Item>
  );
}
