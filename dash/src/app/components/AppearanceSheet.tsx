"use client";

import { useRef } from "react";

import { SegmentedToggle } from "./SegmentedToggle";
import { Sheet } from "./Sheet";
import { FOCUS_RING } from "./ui";

import { SKINS, useAppearance, type Scheme, type SkinId } from "@/utils/appearance";

const HEART = "0101011111111110111000100";

/**
 * Settings: pick one of the five skins and force light/dark or follow the
 * system. Each skin card wears its own skin (data-skin on the card), in
 * the scheme currently chosen, so what you see is what you get.
 */
export function AppearanceSheet({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [{ skin, scheme }, set] = useAppearance();
  const refs = useRef<(HTMLButtonElement | null)[]>([]);

  const move = (delta: number) => {
    const i = SKINS.findIndex((s) => s.id === skin);
    const next = (i + delta + SKINS.length) % SKINS.length;
    set({ skin: SKINS[next].id });
    refs.current[next]?.focus();
  };

  return (
    <Sheet open={open} onClose={onClose} title="Settings" description="Saved on this device.">
      <div className="space-y-6 pb-2">
        <section aria-labelledby="look-heading" className="space-y-3">
          <h3 id="look-heading" className="text-[17px] font-extrabold text-(--color-text)">
            Look
          </h3>
          <div
            role="radiogroup"
            aria-labelledby="look-heading"
            className="grid grid-cols-1 gap-3 sm:grid-cols-2"
            onKeyDown={(e) => {
              if (e.key === "ArrowRight" || e.key === "ArrowDown") {
                e.preventDefault();
                move(1);
              } else if (e.key === "ArrowLeft" || e.key === "ArrowUp") {
                e.preventDefault();
                move(-1);
              }
            }}
          >
            {SKINS.map((s, i) => (
              <SkinCard
                key={s.id}
                ref={(el) => {
                  refs.current[i] = el;
                }}
                id={s.id}
                name={s.name}
                blurb={s.blurb}
                scheme={scheme}
                selected={s.id === skin}
                onPick={() => set({ skin: s.id })}
              />
            ))}
          </div>
        </section>

        <section aria-labelledby="scheme-heading" className="space-y-3">
          <h3 id="scheme-heading" className="text-[17px] font-extrabold text-(--color-text)">
            Light or dark
          </h3>
          <SegmentedToggle<Scheme>
            ariaLabel="Light or dark"
            value={scheme}
            onChange={(next) => set({ scheme: next })}
            options={[
              { id: "system", label: "Match device" },
              { id: "light", label: "Light" },
              { id: "dark", label: "Dark" },
            ]}
          />
        </section>
      </div>
    </Sheet>
  );
}

function SkinCard({
  ref,
  id,
  name,
  blurb,
  scheme,
  selected,
  onPick,
}: {
  ref: React.Ref<HTMLButtonElement>;
  id: SkinId;
  name: string;
  blurb: string;
  scheme: Scheme;
  selected: boolean;
  onPick: () => void;
}) {
  return (
    <button
      ref={ref}
      type="button"
      role="radio"
      aria-checked={selected}
      tabIndex={selected ? 0 : -1}
      onClick={onPick}
      data-skin={id}
      data-scheme={scheme}
      className={[
        // The card is a tiny copy of the dash in this skin.
        "flex items-center gap-3 rounded-(--radius-md) bg-(--color-bg) p-3 text-left font-sans text-(--color-text)",
        "border-(length:--pg-bw) transition-transform active:translate-y-px",
        selected
          ? "border-(--color-accent-deep) shadow-[0_0_0_3px_var(--color-accent-fade)]"
          : "border-(--color-border)",
        FOCUS_RING,
      ].join(" ")}
    >
      <span className="grid h-16 w-16 shrink-0 place-items-center rounded-(--radius-md) bg-(--color-bezel) shadow-[0_3px_0_0_var(--color-bezel-edge)]">
        <span className="grid grid-cols-[repeat(5,6px)] auto-rows-[6px] gap-[2px] rounded-[6px] bg-(--color-screen) p-1.5">
          {HEART.split("").map((c, i) => (
            <i
              key={i}
              className={`rounded-full ${c === "1" ? "bg-(--color-accent) shadow-[0_0_4px_var(--color-accent)]" : "bg-white/10"}`}
            />
          ))}
        </span>
      </span>
      <span className="min-w-0 flex-1">
        <span className="block truncate font-display text-[18px] leading-6">{name}</span>
        <span className="block text-[13px] leading-[18px] text-(--color-text-muted)">{blurb}</span>
        <span className="mt-2 flex items-center gap-1.5" aria-hidden>
          <span className="h-4 w-7 rounded-full border-(length:--pg-bw) border-(--color-accent-deep) bg-(--color-accent)" />
          <span className="h-4 w-4 rounded-full bg-(--color-phosphor)" />
          <span className="h-4 w-4 rounded-full bg-(--color-amber)" />
          <span className="h-4 w-4 rounded-full border-(length:--pg-bw) border-(--color-border) bg-(--color-surface)" />
          {selected ? (
            <span className="ml-auto text-[12px] font-extrabold text-(--color-accent-deep)">In use</span>
          ) : null}
        </span>
      </span>
    </button>
  );
}
