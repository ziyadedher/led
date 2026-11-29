"use client";

import {
  Combobox,
  ComboboxButton,
  ComboboxInput,
  ComboboxOption,
  ComboboxOptions,
} from "@headlessui/react";
import { useMemo, useState } from "react";

import {
  type ClockSceneConfig,
  type ClockScene,
  defaultClockConfig,
  DEFAULT_CLOCK_CONFIG,
} from "./types";

import { ComposerShell } from "@/app/components/ComposerShell";
import { ControlRow } from "@/app/components/ControlRow";
import { SegmentedToggle } from "@/app/components/SegmentedToggle";
import { SolidColorPicker } from "@/app/components/SolidColorPicker";
import { parseRgb } from "@/utils/color";
import { useComposerConfig } from "@/utils/useComposerConfig";

/** Build a renderable clock frame from saved config + current time. */
export function clockSceneFromConfig(config: ClockSceneConfig): ClockScene {
  const { hour, minute, second } = sampleTime(config.timezone);
  return {
    format: config.format,
    show_seconds: config.show_seconds,
    show_meridiem: config.show_meridiem,
    color: config.color,
    now: { hour, minute, second },
  };
}

/**
 * Sample wall-clock time honouring an IANA timezone if one is set.
 * Falls back to the browser's local time when missing/invalid.
 */
function sampleTime(timezone: string | null) {
  const d = new Date();
  if (!timezone) {
    return { hour: d.getHours(), minute: d.getMinutes(), second: d.getSeconds() };
  }
  try {
    const fmt = new Intl.DateTimeFormat("en-US", {
      timeZone: timezone,
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
      hour12: false,
    });
    const parts = Object.fromEntries(
      fmt.formatToParts(d).map((p) => [p.type, p.value]),
    );
    const hour = Number(parts.hour ?? "0") % 24;
    return {
      hour,
      minute: Number(parts.minute ?? "0"),
      second: Number(parts.second ?? "0"),
    };
  } catch {
    return { hour: d.getHours(), minute: d.getMinutes(), second: d.getSeconds() };
  }
}

/** Read a stored mode_config jsonb back into a typed `ClockSceneConfig`. */
export function parseClockConfig(raw: unknown): ClockSceneConfig {
  if (!raw || typeof raw !== "object") return defaultClockConfig();
  const obj = raw as Record<string, unknown>;
  const fmt = obj.format === "H12" ? "H12" : "H24";
  const color = parseRgb(obj.color, DEFAULT_CLOCK_CONFIG.color);
  const timezone =
    typeof obj.timezone === "string" && obj.timezone.length > 0
      ? obj.timezone
      : null;
  return {
    format: fmt,
    show_seconds: Boolean(obj.show_seconds),
    show_meridiem: Boolean(obj.show_meridiem),
    timezone,
    color,
  };
}

/**
 * Composer-side configuration for clock mode. Drag the dials, see
 * the simulator above tick the new format. Optimistic local state;
 * persisted to Supabase on a small debounce.
 */
export function ClockComposer({
  panelId,
  config,
}: {
  panelId: string;
  config: ClockSceneConfig;
}) {
  // Editable local mirror + debounced persist, keyed on the stable
  // panelId:mode identity so a server echo doesn't snap the form.
  const [draft, update] = useComposerConfig<ClockSceneConfig>(
    panelId,
    "clock",
    config,
  );

  return (
    <ComposerShell
      title="clock"
      status={draft.timezone ?? "local time"}
      ariaLabel="Clock configuration"
    >
      <ControlRow label="format">
        <SegmentedToggle<"H12" | "H24">
          ariaLabel="Time format"
          options={[
            { id: "H24", label: "24h" },
            { id: "H12", label: "12h" },
          ]}
          value={draft.format}
          onChange={(format) => update({ ...draft, format })}
        />
      </ControlRow>

      <ControlRow label="seconds">
        <SegmentedToggle
          ariaLabel="Show seconds"
          options={[
            { id: "off", label: "off" },
            { id: "on", label: "on" },
          ]}
          value={draft.show_seconds ? "on" : "off"}
          onChange={(v) => update({ ...draft, show_seconds: v === "on" })}
        />
      </ControlRow>

      {draft.format === "H12" ? (
        <ControlRow label="meridiem">
          <SegmentedToggle
            ariaLabel="Show meridiem"
            options={[
              { id: "off", label: "hidden" },
              { id: "on", label: "a/p" },
            ]}
            value={draft.show_meridiem ? "on" : "off"}
            onChange={(v) => update({ ...draft, show_meridiem: v === "on" })}
          />
        </ControlRow>
      ) : null}

      <ControlRow label="timezone">
        <TimezoneSelect
          value={draft.timezone}
          onChange={(timezone) => update({ ...draft, timezone })}
        />
      </ControlRow>

      <SolidColorPicker
        value={draft.color}
        onChange={(color) => update({ ...draft, color })}
      />
    </ComposerShell>
  );
}

const AUTO_VALUE = "__AUTO__";

/**
 * Searchable IANA-timezone combobox. ~600 zones via
 * `Intl.supportedValuesOf("timeZone")` is too many for a native
 * dropdown; this filters as you type. Empty value (`__AUTO__`)
 * means "follow Pi system local time".
 */
export function TimezoneSelect({
  value,
  onChange,
}: {
  value: string | null;
  onChange: (next: string | null) => void;
}) {
  const options = useMemo<string[]>(
    () =>
      typeof Intl.supportedValuesOf === "function"
        ? Intl.supportedValuesOf("timeZone")
        : [
            "UTC",
            "America/Los_Angeles",
            "America/New_York",
            "Europe/London",
            "Europe/Paris",
            "Asia/Tokyo",
            "Australia/Sydney",
          ],
    [],
  );

  const [query, setQuery] = useState("");
  const filtered = useMemo(() => {
    if (query.length === 0) return options.slice(0, 50);
    const q = query.toLowerCase();
    return options.filter((tz) => tz.toLowerCase().includes(q)).slice(0, 50);
  }, [options, query]);

  const display = value === null ? "auto · system local" : value;

  return (
    <Combobox
      value={value ?? AUTO_VALUE}
      onChange={(v: string | null) => onChange(v === AUTO_VALUE || !v ? null : v)}
      immediate
    >
      <div className="relative w-full max-w-64">
        <ComboboxInput
          aria-label="Timezone"
          displayValue={() => display}
          onChange={(e) => setQuery(e.target.value)}
          className="h-10 w-full rounded-(--radius-control) border border-(--color-border) bg-(--color-bg)/60 px-3 pr-8 font-mono text-[16px] sm:text-[14px] coarse:h-11 text-(--color-text) focus:border-(--color-accent) focus:outline-none"
          spellCheck={false}
        />
        <ComboboxButton
          aria-label="Toggle timezone list"
          className="absolute inset-y-0 right-0 flex w-10 items-center justify-center text-(--color-text-faint) hover:text-(--color-text)"
        >
          <span aria-hidden className="text-[14px]">
            ▾
          </span>
        </ComboboxButton>
        <ComboboxOptions className="absolute z-10 mt-1 max-h-60 w-full overflow-auto rounded-(--radius-control) border border-(--color-border-strong) bg-(--color-surface-2) py-1 shadow-[0_16px_40px_-12px_rgb(0_0_0/0.9)]">
          <ComboboxOption
            value={AUTO_VALUE}
            className="cursor-pointer px-3 py-2 text-[12.5px] text-(--color-text-faint) data-[focus]:bg-(--color-accent)/15 data-[focus]:text-(--color-accent-deep)"
          >
            auto · system local
          </ComboboxOption>
          {filtered.map((tz) => (
            <ComboboxOption
              key={tz}
              value={tz}
              className="cursor-pointer px-3 py-2 font-mono text-[12px] text-(--color-text-muted) data-[focus]:bg-(--color-accent)/15 data-[focus]:text-(--color-accent-deep) data-[selected]:text-(--color-accent-deep)"
            >
              {tz}
            </ComboboxOption>
          ))}
          {filtered.length === 0 ? (
            <div className="px-2 py-1 font-mono text-[12px] text-(--color-text-faint)">
              no match
            </div>
          ) : null}
        </ComboboxOptions>
      </div>
    </Combobox>
  );
}


