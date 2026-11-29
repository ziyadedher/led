"use client";

import { ArrowLeftIcon, PauseIcon, PowerIcon } from "@heroicons/react/24/solid";
import Link from "next/link";
import { useEffect, useRef, useState } from "react";

import { AccentButton } from "@/app/components/AccentButton";
import { CheckRow } from "@/app/components/CheckRow";
import { Fader } from "@/app/components/Fader";
import { LogoMark } from "@/app/components/LogoMark";
import { MatrixFrame } from "@/app/components/MatrixPreview";
import { SegmentedToggle } from "@/app/components/SegmentedToggle";
import { FOCUS_RING, Lamp } from "@/app/components/ui";
import { useAppearance, type Scheme, type SkinId } from "@/utils/appearance";
import { SKINS } from "@/utils/skins";

/**
 * The built-in brand book: every skin's rules, colours, type, shapes and
 * the real components, rendered in that skin. The specimen area carries
 * its own data-skin/data-scheme, so you can browse any skin without
 * changing the one the dash is wearing.
 */
export default function BrandBook() {
  const [appearance, setAppearance] = useAppearance();
  const [skin, setSkin] = useState<SkinId>(appearance.skin);
  const [scheme, setScheme] = useState<"light" | "dark">("light");
  const meta = SKINS.find((s) => s.id === skin)!;

  return (
    <main className="min-h-dvh">
      <header className="pt-safe sticky top-0 z-30 bg-(--color-bg)/85 backdrop-blur-xl">
        <div className="mx-auto flex max-w-5xl flex-wrap items-center gap-3 px-4 py-3">
          <Link href="/" className={`pg-key pg-key--small ${FOCUS_RING}`}>
            <ArrowLeftIcon aria-hidden className="h-4 w-4" />
            Back to panels
          </Link>
          <h1 className="font-display text-[20px] text-(--color-text)">Brand book</h1>
          <span className="flex-1" />
          <SegmentedToggle<"light" | "dark">
            ariaLabel="Preview in"
            value={scheme}
            onChange={setScheme}
            options={[
              { id: "light", label: "Light" },
              { id: "dark", label: "Dark" },
            ]}
          />
        </div>
        <nav aria-label="Skins" className="no-scrollbar mx-auto flex max-w-5xl gap-2 overflow-x-auto px-4 pb-3">
          {SKINS.map((s) => (
            <button
              key={s.id}
              type="button"
              aria-pressed={s.id === skin}
              onClick={() => setSkin(s.id)}
              className={`pg-option shrink-0 ${FOCUS_RING}`}
            >
              {s.name}
            </button>
          ))}
        </nav>
      </header>

      <div key={`${skin}-${scheme}`} data-skin={skin} data-scheme={scheme} className="bg-(--color-bg) font-sans text-(--color-text)">
        <div className="relative isolate overflow-hidden">
          <div aria-hidden className="absolute inset-0 -z-10" style={{ background: "var(--page-bg)" }} />
          <div className="mx-auto grid max-w-5xl gap-12 px-4 py-10 lg:py-14">
            {/* Hero */}
            <section className="grid items-center gap-8 md:grid-cols-[1fr_280px]">
              <div className="space-y-4">
                <p className="font-display text-[clamp(44px,8vw,84px)] leading-[0.95]">{meta.name}</p>
                <p className="text-[18px] text-(--color-text-muted)">{meta.blurb}</p>
                <ul className="space-y-2 text-[15px] leading-6">
                  {meta.principles.map((p) => (
                    <li key={p} className="flex gap-3">
                      <span aria-hidden className="mt-2 h-2 w-2 shrink-0 rounded-full bg-(--color-accent)" />
                      {p}
                    </li>
                  ))}
                </ul>
                <div className="flex flex-wrap gap-3 pt-2">
                  {appearance.skin === skin ? (
                    <span className="pg-key pg-key--small" aria-disabled>
                      <Lamp tone="phosphor" glow={false} /> The dash is wearing this
                    </span>
                  ) : (
                    <button
                      type="button"
                      className={`pg-key pg-key--primary ${FOCUS_RING}`}
                      onClick={() => setAppearance({ skin })}
                    >
                      Use {meta.name}
                    </button>
                  )}
                </div>
              </div>
              <Screen />
            </section>

            <Section title="Colour">
              <Swatches skin={skin} scheme={scheme} />
            </Section>

            <Section title="Type">
              <div className="grid gap-6 md:grid-cols-2">
                <div className="space-y-1">
                  <p className="text-[13px] text-(--color-text-faint)">Display: {meta.fonts.display}</p>
                  <p className="font-display text-[44px] leading-[1.05]">Tetris clock</p>
                  <p className="font-display text-[28px] leading-[1.1]">Aquarium 76%</p>
                </div>
                <div className="space-y-2">
                  <p className="text-[13px] text-(--color-text-faint)">Body: {meta.fonts.body}</p>
                  <p className="text-[17px] font-extrabold">Message queue</p>
                  <p className="text-[15px] leading-6">
                    Falling blocks rebuild the time every minute; the whole board clears on the hour.
                  </p>
                  <p className="text-[13px] text-(--color-text-faint)">Last seen 3 days ago</p>
                </div>
              </div>
            </Section>

            <Section title="Controls">
              <Controls />
            </Section>

            <Section title="Panels and modes">
              <div className="grid gap-8 md:grid-cols-2">
                <div className="grid max-w-sm gap-2">
                  <PanelRow name="home" status="Tetris clock" tone="phosphor" selected />
                  <PanelRow name="desk" status="Aquarium, paused" tone="amber" />
                  <PanelRow name="anna" status="Offline, last seen 3d ago" tone="unlit" />
                </div>
                <div className="grid grid-cols-3 gap-4">
                  {[
                    ["Plasma", "Soft waves of colour", true],
                    ["Paint", "Draw pixel art", false],
                    ["Fluid", "Ink swirling", false],
                  ].map(([name, blurb, on], i) => (
                    <div key={name as string} className="space-y-2">
                      <div
                        className={`aspect-square overflow-hidden rounded-(--radius-md) border-4 bg-(--color-screen) ${
                          on
                            ? "border-(--color-accent) shadow-[0_0_0_1.5px_var(--color-accent-deep)]"
                            : "border-(--color-surface) shadow-[0_0_0_1.5px_var(--color-border)]"
                        }`}
                      >
                        <MiniLeds seed={i} />
                      </div>
                      <p className="text-[14px] font-extrabold">{name}</p>
                      <p className="text-[13px] text-(--color-text-faint)">{blurb}</p>
                    </div>
                  ))}
                </div>
              </div>
            </Section>

            <Section title="Feedback">
              <div className="pg-float inline-flex max-w-full items-center gap-3 rounded-(--radius-lg) py-2 pr-2 pl-3.5">
                <Lamp tone="phosphor" glow={false} />
                <span className="text-[14px]">home is now showing Aquarium.</span>
                <span className="rounded-full bg-(--color-surface-2) px-3 py-1.5 text-[13px] font-extrabold text-(--color-accent-deep)">
                  Undo
                </span>
              </div>
            </Section>
          </div>
        </div>
      </div>
    </main>
  );
}

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="space-y-4">
      <h2 className="font-display text-[26px] leading-8">{title}</h2>
      {children}
    </section>
  );
}

const SWATCHES = [
  ["--color-bg", "Page"],
  ["--color-surface", "Surface"],
  ["--color-surface-2", "Well"],
  ["--color-text", "Ink"],
  ["--color-text-muted", "Ink, soft"],
  ["--color-accent", "Accent"],
  ["--color-accent-deep", "Accent text"],
  ["--color-phosphor", "Live"],
  ["--color-amber", "Paused"],
  ["--color-danger", "Error"],
  ["--color-bezel", "Bezel"],
  ["--color-screen", "Screen"],
] as const;

function Swatches({ skin, scheme }: { skin: SkinId; scheme: Scheme }) {
  const ref = useRef<HTMLDivElement>(null);
  const [values, setValues] = useState<Record<string, string>>({});
  useEffect(() => {
    if (!ref.current) return;
    const cs = getComputedStyle(ref.current);
    setValues(Object.fromEntries(SWATCHES.map(([v]) => [v, cs.getPropertyValue(v).trim()])));
  }, [skin, scheme]);
  return (
    <div ref={ref} className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-6">
      {SWATCHES.map(([v, label]) => (
        <div key={v} className="space-y-1.5">
          <div
            className="h-16 rounded-(--radius-md) shadow-[0_0_0_1px_var(--color-hairline)]"
            style={{ background: `var(${v})` }}
          />
          <p className="text-[14px] font-bold">{label}</p>
          <p className="font-code text-[12px] text-(--color-text-faint)">{values[v] ?? ""}</p>
        </div>
      ))}
    </div>
  );
}

function Controls() {
  const [opt, setOpt] = useState("classic");
  const [on, setOn] = useState(true);
  const [speed, setSpeed] = useState(1.5);
  return (
    <div className="grid gap-8 md:grid-cols-2">
      <div className="space-y-4">
        <div className="flex flex-wrap gap-3">
          <button type="button" className={`pg-key pg-key--primary ${FOCUS_RING}`}>
            Send to home
          </button>
          <button type="button" className={`pg-key ${FOCUS_RING}`}>
            <PauseIcon aria-hidden className="h-4 w-4" /> Pause
          </button>
          <button type="button" aria-label="Turn off" className={`pg-key pg-key--icon ${FOCUS_RING}`}>
            <PowerIcon aria-hidden className="h-5 w-5" />
          </button>
          <button type="button" className={`pg-key pg-key--small pg-key--danger ${FOCUS_RING}`}>
            Clear
          </button>
        </div>
        <div className="max-w-xs">
          <AccentButton label="Save as painting" />
        </div>
        <input
          aria-label="Message"
          placeholder="Say something to the wall"
          className={`min-h-11 w-full max-w-sm rounded-(--radius-sm) border-(length:--pg-bw) border-(--color-border) bg-(--color-surface) px-3.5 text-[15px] text-(--color-text) placeholder:text-(--color-text-faint) ${FOCUS_RING}`}
        />
      </div>
      <div className="pg-stitch max-w-sm [&>*]:py-4 [&>*:first-child]:pt-0">
        <div className="flex items-center justify-between gap-3">
          <span className="text-[14px] font-bold">Palette</span>
          <SegmentedToggle
            ariaLabel="Palette"
            value={opt}
            onChange={setOpt}
            options={[
              { id: "classic", label: "Classic" },
              { id: "neon", label: "Neon" },
              { id: "mono", label: "Mono" },
            ]}
          />
        </div>
        <Fader
          label="Drop speed"
          value={speed}
          min={0.25}
          max={4}
          onChange={setSpeed}
          format={(v) => `${v.toFixed(2)}x`}
          endpoints={["slow", "fast"]}
        />
        <CheckRow label="Seconds bar" hint="A thin bar fills across each minute" checked={on} onChange={setOn} />
      </div>
    </div>
  );
}

function PanelRow({
  name,
  status,
  tone,
  selected,
}: {
  name: string;
  status: string;
  tone: "phosphor" | "amber" | "unlit";
  selected?: boolean;
}) {
  return (
    <div
      className={`flex items-center gap-3 rounded-(--radius-md) border-[1.5px] py-2.5 pr-3 pl-2.5 ${
        selected ? "border-(--color-border) bg-(--color-surface) shadow-(--shadow-key)" : "border-transparent"
      }`}
    >
      <span className="relative grid h-10 w-10 shrink-0 place-items-center rounded-[12px] bg-(--color-bezel) shadow-[0_2px_0_0_var(--color-bezel-edge)]">
        <span className="h-7 w-7 rounded-[7px] bg-(--color-screen)" />
        <span className="absolute -right-1 -bottom-1 rounded-full bg-(--color-bg) p-[2px]">
          <Lamp tone={tone} glow={tone !== "unlit"} className="block" />
        </span>
      </span>
      <span>
        <span className="block text-[15px] font-extrabold">{name}</span>
        <span className="block text-[13px] text-(--color-text-faint)">{status}</span>
      </span>
    </div>
  );
}

/** A panel screen with a little heart, drawn as round LEDs. */
function Screen() {
  return (
    <div className="mx-auto w-full max-w-[280px]">
      <MatrixFrame>
        <MiniLeds seed={-1} />
      </MatrixFrame>
      <div className="mt-6 flex justify-center">
        <LogoMark size={56} />
      </div>
    </div>
  );
}

const HEART = ["01100110", "11111111", "11111111", "01111110", "00111100", "00011000"];

function MiniLeds({ seed }: { seed: number }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const c = ref.current;
    if (!c) return;
    const size = (c.clientWidth || 200) * devicePixelRatio;
    c.width = c.height = size;
    const g = c.getContext("2d")!;
    const p = size / 32;
    const accent = getComputedStyle(c).getPropertyValue("--color-accent").trim() || "#ff6f9f";
    for (let y = 0; y < 32; y++)
      for (let x = 0; x < 32; x++) {
        let col: string | null = null;
        if (seed < 0) {
          const hx = Math.floor((x - 4) / 3);
          const hy = Math.floor((y - 7) / 3);
          if (HEART[hy]?.[hx] === "1") col = accent;
        } else {
          const v = Math.sin(x / (3 + seed)) + Math.sin(y / (2.5 + seed)) + Math.sin((x + y) / 5);
          const t = (v + 3) / 6;
          col = `hsl(${(seed * 110 + 300 + t * 80) % 360} 85% ${25 + t * 40}%)`;
        }
        g.beginPath();
        g.arc((x + 0.5) * p, (y + 0.5) * p, p * 0.36, 0, 7);
        g.fillStyle = col ?? "rgba(255,255,255,0.06)";
        g.fill();
      }
  }, [seed]);
  return <canvas ref={ref} aria-hidden className="block h-full w-full" />;
}
