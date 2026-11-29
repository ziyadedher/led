"use client";

import {
  DEFAULT_TEST_CONFIG,
  defaultTestConfig,
  oneOf,
  TEST_PATTERNS,
  type TestSceneConfig,
  type TestPatternId,
} from "./types";

import { ComposerShell } from "@/app/components/ComposerShell";
import { FOCUS_RING } from "@/app/components/ui";
import { useRovingRadio } from "@/app/components/useRovingRadio";
import { useComposerConfig } from "@/utils/useComposerConfig";

const PATTERNS: { id: TestPatternId; label: string; blurb: string }[] = [
  { id: "ColorBars",    label: "color bars",    blurb: "RGB primaries + corner pixels for geometry" },
  { id: "Gradient",     label: "gradient",      blurb: "horizontal R/G/B brightness ramps" },
  { id: "Checkerboard", label: "checkerboard",  blurb: "1×1 checker — surfaces moiré + row-driver shadows" },
];

const PATTERN_IDS = PATTERNS.map((p) => p.id);

export function parseTestConfig(raw: unknown): TestSceneConfig {
  if (!raw || typeof raw !== "object") return defaultTestConfig();
  const obj = raw as Record<string, unknown>;
  return {
    pattern: oneOf(obj.pattern, TEST_PATTERNS, DEFAULT_TEST_CONFIG.pattern),
  };
}

export function TestComposer({
  panelId,
  config,
}: {
  panelId: string;
  config: TestSceneConfig;
}) {
  const [draft, update] = useComposerConfig<TestSceneConfig>(
    panelId,
    "test",
    config,
  );
  const patternRadio = useRovingRadio(PATTERN_IDS, draft.pattern, (pattern) =>
    update({ pattern }),
  );

  return (
    <ComposerShell title="test" status="diagnostic patterns" ariaLabel="Test pattern configuration">
      <div
        role="radiogroup"
        aria-label="Test pattern"
        onKeyDown={patternRadio.onKeyDown}
        className="flex flex-wrap gap-1.5"
      >
        {PATTERNS.map((pt, i) => (
          <button key={pt.id} {...patternRadio.itemProps(pt.id, i)} title={pt.blurb} className={`pg-option ${FOCUS_RING}`}>
            {sentence(pt.label)}
          </button>
        ))}
      </div>
    </ComposerShell>
  );
}

const sentence = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
