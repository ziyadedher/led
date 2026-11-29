/**
 * Per-mode contracts shared between the dash UI and the WASM-bound
 * Frame shape. Each mode owns its own file under src/app/scenes/
 * and exports the components + helpers the page composes — keeps
 * the driver/dash frame layout isomorphic.
 */

import type { PanelMode } from "@/utils/actions";
import { LED_ORANGE } from "@/utils/color";

/**
 * Validate a raw value against a closed set of allowed literals,
 * falling back to `fallback` when it's not a member. Collapses the
 * repeated "is this one of N enum strings, else default" pattern the
 * scene parsers each re-implemented by hand.
 */
export function oneOf<T extends string>(
  raw: unknown,
  allowed: readonly T[],
  fallback: T,
): T {
  return (allowed as readonly unknown[]).includes(raw) ? (raw as T) : fallback;
}

/**
 * Clamp a raw numeric field into `[min, max]` (mirroring the Rust
 * `finite_clamp`), falling back when it's missing or non-finite.
 * `round` snaps to an integer for integer-typed Rust fields.
 */
export function clampNum(
  raw: unknown,
  min: number,
  max: number,
  fallback: number,
  round = false,
): number {
  if (typeof raw !== "number" || !Number.isFinite(raw)) return fallback;
  const v = Math.max(min, Math.min(max, raw));
  return round ? Math.round(v) : v;
}

/**
 * The viewer's IANA zone. A config with no zone falls back to the
 * panel's system clock, which on a stock Pi image is Europe/London, so
 * the dash fills in the zone of whoever is setting the panel up rather
 * than leave it blank (and the preview matches the panel).
 */
export function viewerTimezone(): string | null {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || null;
  } catch {
    return null;
  }
}

/** Stored IANA timezone, else the viewer's. */
export function parseTimezone(raw: unknown): string | null {
  return typeof raw === "string" && raw.length > 0 ? raw : viewerTimezone();
}

/**
 * Tagged union describing the contents of `display_core::Mode`.
 * Externally-tagged so JSON looks like `{ "Text": {...} }`.
 */
export type Mode =
  | { Text: TextScene }
  | { Clock: ClockScene }
  | { Life: LifeScene }
  | { Image: ImageScene }
  | { Gif: GifScene }
  | { Shapes: ShapesScene }
  | { Test: TestScene }
  | { Plasma: PlasmaScene }
  | { Fire: FireScene }
  | { Rain: RainScene }
  | { Starfield: StarfieldScene }
  | { Lava: LavaScene }
  | { Warp: WarpScene }
  | { Fx: FxScene }
  | { Sky: SkyScene }
  | { Pong: PongScene }
  | { Physarum: PhysarumSceneConfig }
  | { Rd: RdSceneConfig }
  | { Fluid: FluidSceneConfig }
  | { Sand: SandSceneConfig }
  | { Swarm: SwarmSceneConfig }
  | { Tetris: TetrisScene }
  | { Fireworks: FireworksScene }
  | { Aquarium: AquariumScene }
  | { City: CityScene }
  | { Maze: MazeSceneConfig }
  | { Sort: SortSceneConfig }
  // Driver-only frames the dash never constructs but the type
  // includes for completeness with display_core::Mode. The simulator
  // would render them correctly if it ever received one.
  | { Boot: { color: { r: number; g: number; b: number } } }
  | {
      Setup: {
        color: { r: number; g: number; b: number };
        ssid: string;
        portal_url: string;
      };
    };

export type TextEntry = {
  text: string;
  options: { color: WireColor; marquee: { speed: number } };
};

export type WireColor =
  | { Rgb: { r: number; g: number; b: number } }
  | { Rainbow: { is_per_letter: boolean; speed: number } };

export type TextScene = {
  entries: TextEntry[];
  /**
   * Vertical scroll offset in pixels. The dash-side builder leaves
   * this undefined so MatrixPreview can fill in the live panel scroll
   * before serializing for WASM (the Rust side has #[serde(default)]).
   */
  scroll?: number;
};

export type ClockScene = {
  format: "H12" | "H24";
  show_seconds: boolean;
  show_meridiem: boolean;
  color: { r: number; g: number; b: number };
  /** Caller fills this from `new Date()` each frame. */
  now: { hour: number; minute: number; second: number };
};

/**
 * Stored in panels.mode_config for clock-mode panels. Mirrors the
 * Rust `display_core::clock::ClockSceneConfig` shape.
 */
export type ClockSceneConfig = {
  format: "H12" | "H24";
  show_seconds: boolean;
  show_meridiem: boolean;
  /**
   * IANA timezone name (e.g. "America/Los_Angeles"). When null/empty,
   * the Pi renders in its system local time and the dash sim renders
   * in the browser's local time.
   */
  timezone: string | null;
  color: { r: number; g: number; b: number };
};

export const DEFAULT_CLOCK_CONFIG: ClockSceneConfig = {
  format: "H24",
  show_seconds: false,
  show_meridiem: false,
  timezone: null,
  color: LED_ORANGE,
};

/** Fresh copy of the clock defaults (incl. a new `color` object) — a
 * shared mutable singleton would let one panel's edits leak into the
 * next parse fall-through. */
export function defaultClockConfig(): ClockSceneConfig {
  return { ...DEFAULT_CLOCK_CONFIG, color: { ...DEFAULT_CLOCK_CONFIG.color } };
}

/**
 * Game of Life. Both the dash (in TS) and the driver (in Rust) tick
 * an independent simulation locally; the dash ships its current cell
 * bitset to the WASM renderer so the preview animates without
 * round-tripping through Supabase. The driver keeps its own lattice
 * — `cells` here is just the current snapshot for whichever side is
 * doing the rendering.
 */
export type LifeScene = {
  color: { r: number; g: number; b: number };
  lattice_width: number;
  lattice_height: number;
  cells: number[];
};

/**
 * Stored in panels.mode_config for life-mode panels. Mirrors the
 * Rust `display_core::life::LifeSceneConfig` shape.
 */
export type LifeSceneConfig = {
  color: { r: number; g: number; b: number };
  /**
   * Render frames between lattice ticks. Higher → slower
   * generations. Driver runs ~60 FPS so 8 ≈ 7.5 generations/sec
   * (the original hardcoded value).
   */
  step_interval_frames: number;
};

export const DEFAULT_LIFE_CONFIG: LifeSceneConfig = {
  color: { r: 0x5d, g: 0xff, b: 0xa9 },
  step_interval_frames: 8,
};

/** Fresh copy of the life defaults — see `defaultClockConfig`. */
export function defaultLifeConfig(): LifeSceneConfig {
  return { ...DEFAULT_LIFE_CONFIG, color: { ...DEFAULT_LIFE_CONFIG.color } };
}

/**
 * Static image frame. The dash downsamples uploads/URLs to fit the
 * panel and stores raw RGBA row-major bytes (4-byte stride; length is
 * exactly `4 * width * height`). Alpha is binary on the panel side:
 * `0` = leave the pixel unset, anything else = render at full
 * intensity (the matrix has no partial transparency). Mirrors
 * `display_core::frames::image::ImageScene`.
 */
export type ImageScene = {
  width: number;
  height: number;
  bitmap: number[];
};

export type ImageSceneConfig = ImageScene & {
  /** Source filename or URL — purely cosmetic, shown in the UI. */
  source?: string;
};

/**
 * Returns a fresh copy each call — callers store this directly into
 * mode_config state, so a shared mutable singleton would let one
 * panel's edits leak into the next fall-through default.
 */
export function defaultImageConfig(): ImageSceneConfig {
  return { width: 0, height: 0, bitmap: [] };
}

/**
 * Animated GIF. The dash decodes the gif, downsamples each frame to
 * fit the panel, resolves disposal, and stores the resulting RGBA
 * frames (4-byte stride; length is exactly `4 * width * height`) +
 * per-frame delays in mode_config. Alpha is binary on the panel side
 * (`0` = transparent, e.g. disposal masks; anything else = full
 * intensity). The driver steps through the sequence based on
 * accumulated step time. Mirrors `display_core::frames::gif`.
 */
export type GifFrame = {
  bitmap: number[];
  delay_ms: number;
};

export type GifScene = {
  width: number;
  height: number;
  frames: GifFrame[];
  /**
   * Playback rate multiplier. 1.0 = native gif timing. 2.0 plays
   * twice as fast, 0.5 half-speed. The driver clamps to [0.05, 16].
   */
  speed: number;
};

export type GifSceneConfig = GifScene & {
  /** Source filename or URL — purely cosmetic, shown in the UI. */
  source?: string;
  /** Original frame count before any caps the dash applied. */
  source_frame_count?: number;
};

/**
 * Returns a fresh copy each call (incl. a new `frames` array) — see
 * `defaultImageConfig` for why a shared mutable singleton is unsafe.
 */
export function defaultGifConfig(): GifSceneConfig {
  return { width: 0, height: 0, frames: [], speed: 1 };
}

/**
 * Rotating 3-D wireframe. Picks a shape from a small catalogue
 * (cube / tetrahedron / octahedron / icosahedron / torus / hypercube)
 * and animates it on a per-frame yaw + pitch. Mirrors
 * `display_core::shapes::ShapesScene`.
 */
export type ShapeKind =
  | "Cube"
  | "Tetrahedron"
  | "Octahedron"
  | "Icosahedron"
  | "Torus"
  | "Hypercube";

export type ShapesScene = {
  kind: ShapeKind;
  color: { r: number; g: number; b: number };
  /**
   * Rotation rate. 1.0 ≈ 6 RPM around each axis. Driver clamps to
   * [0.05, 16] at render time.
   */
  speed: number;
  /**
   * Fade edges further from the camera. Reads as flicker on small
   * panels, so off by default. Independent of `opacity` — only
   * modulates the always-drawn edge silhouette.
   */
  depth_shade: boolean;
  /**
   * Face fill opacity in [0, 1]. 0 = wireframe (no fill); 1 = fully
   * opaque flat-shaded faces with back-face culling. Edges are
   * always drawn at full base color regardless.
   */
  opacity: number;
};

export type ShapesSceneConfig = ShapesScene;

export const DEFAULT_SHAPES_CONFIG: ShapesSceneConfig = {
  kind: "Cube",
  color: LED_ORANGE,
  speed: 1,
  depth_shade: false,
  opacity: 0,
};

/** Fresh copy of the shapes defaults — see `defaultClockConfig`. */
export function defaultShapesConfig(): ShapesSceneConfig {
  return { ...DEFAULT_SHAPES_CONFIG, color: { ...DEFAULT_SHAPES_CONFIG.color } };
}

/** The closed set of valid shape kinds — drives parse validation. */
export const SHAPE_KINDS: readonly ShapeKind[] = [
  "Cube",
  "Tetrahedron",
  "Octahedron",
  "Icosahedron",
  "Torus",
  "Hypercube",
];

/**
 * Test/diagnostic patterns. Render-only — no animation, no per-frame
 * state. Mirrors `display_core::test::TestPattern` + `TestScene`.
 */
export type TestPatternId = "ColorBars" | "Gradient" | "Checkerboard";

export type TestScene = {
  pattern: TestPatternId;
};

export type TestSceneConfig = TestScene;

export const DEFAULT_TEST_CONFIG: TestSceneConfig = {
  pattern: "ColorBars",
};

/** Fresh copy of the test defaults — see `defaultClockConfig`. */
export function defaultTestConfig(): TestSceneConfig {
  return { ...DEFAULT_TEST_CONFIG };
}

/** The closed set of valid test pattern ids — drives parse validation. */
export const TEST_PATTERNS: readonly TestPatternId[] = [
  "ColorBars",
  "Gradient",
  "Checkerboard",
];

/* ── stateless ambient scenes ─────────────────────────────────────
 * Scene == config for all five: they're pure functions of
 * (config, step) on both sides of the wire, so the dash stores the
 * same struct it renders. Each mirrors its Rust twin in
 * `display_core::frames::<mode>` — field names and defaults must
 * stay in lockstep. */

export type PlasmaPalette = "Ember" | "Phosphor" | "Aurora" | "Rainbow";

export type PlasmaScene = {
  palette: PlasmaPalette;
  /** Animation rate; driver clamps to [0.05, 8]. */
  speed: number;
  /** Spatial scale — higher = larger blobs; driver clamps [0.25, 4]. */
  scale: number;
};

export type PlasmaSceneConfig = PlasmaScene;

export const PLASMA_PALETTES: readonly PlasmaPalette[] = [
  "Ember",
  "Phosphor",
  "Aurora",
  "Rainbow",
];

export const DEFAULT_PLASMA_CONFIG: PlasmaSceneConfig = {
  palette: "Ember",
  speed: 1,
  scale: 1,
};

/** Fresh copy of the plasma defaults — see `defaultClockConfig`. */
export function defaultPlasmaConfig(): PlasmaSceneConfig {
  return { ...DEFAULT_PLASMA_CONFIG };
}

export type FirePalette = "Classic" | "Gas" | "Phosphor";

export type FireScene = {
  palette: FirePalette;
  /** Flame height / seed temperature in [0, 1]. */
  intensity: number;
  /** Lateral bias in [-1, 1]; negative leans left. */
  wind: number;
  /** Occasional detached sparks above the flame tips. */
  embers: boolean;
};

export type FireSceneConfig = FireScene;

export const FIRE_PALETTES: readonly FirePalette[] = [
  "Classic",
  "Gas",
  "Phosphor",
];

export const DEFAULT_FIRE_CONFIG: FireSceneConfig = {
  palette: "Classic",
  intensity: 0.8,
  wind: 0,
  embers: true,
};

/** Fresh copy of the fire defaults — see `defaultClockConfig`. */
export function defaultFireConfig(): FireSceneConfig {
  return { ...DEFAULT_FIRE_CONFIG };
}

export type RainScene = {
  color: { r: number; g: number; b: number };
  /** Fraction of columns carrying an active stream, in [0, 1]. */
  density: number;
  /** Fall rate; driver clamps to [0.1, 4]. */
  speed: number;
  /** Tail length in pixels; driver clamps to [2, 48]. */
  tail: number;
};

export type RainSceneConfig = RainScene;

export const DEFAULT_RAIN_CONFIG: RainSceneConfig = {
  color: { r: 0x5d, g: 0xff, b: 0xa9 },
  density: 0.5,
  speed: 1,
  tail: 14,
};

/** Fresh copy of the rain defaults — see `defaultClockConfig`. */
export function defaultRainConfig(): RainSceneConfig {
  return { ...DEFAULT_RAIN_CONFIG, color: { ...DEFAULT_RAIN_CONFIG.color } };
}

export type StarfieldScene = {
  /** Star color when `thermal` is off. */
  color: { r: number; g: number; b: number };
  /** Flight speed; above ~3 stars streak. Driver clamps [0.1, 8]. */
  warp: number;
  /** Concurrent stars; driver clamps [8, 256]. */
  density: number;
  /** Map approach speed to color (blue → white → orange). */
  thermal: boolean;
  /** Subtle per-star shimmer at low warp. */
  twinkle: boolean;
};

export type StarfieldSceneConfig = StarfieldScene;

export const DEFAULT_STARFIELD_CONFIG: StarfieldSceneConfig = {
  color: { r: 0xff, g: 0xff, b: 0xff },
  warp: 1,
  density: 80,
  thermal: false,
  twinkle: true,
};

/** Fresh copy of the starfield defaults — see `defaultClockConfig`. */
export function defaultStarfieldConfig(): StarfieldSceneConfig {
  return {
    ...DEFAULT_STARFIELD_CONFIG,
    color: { ...DEFAULT_STARFIELD_CONFIG.color },
  };
}

export type LavaScene = {
  /** Blob core color. */
  color: { r: number; g: number; b: number };
  /** Background glow color (the "lamp fluid"). */
  glow: { r: number; g: number; b: number };
  /** Concurrent blobs; driver clamps [2, 8]. */
  blob_count: number;
  /** Drift rate; driver clamps [0.05, 4]. */
  speed: number;
  /** Threshold softness [0, 1]: 0 = crisp blobs, 1 = nebula. */
  goo: number;
};

export type LavaSceneConfig = LavaScene;

export const DEFAULT_LAVA_CONFIG: LavaSceneConfig = {
  color: { r: 0xff, g: 0x8a, b: 0x2c },
  glow: { r: 0x1a, g: 0x04, b: 0x00 },
  blob_count: 5,
  speed: 1,
  goo: 0.5,
};

/** Fresh copy of the lava defaults — see `defaultClockConfig`. */
export function defaultLavaConfig(): LavaSceneConfig {
  return {
    ...DEFAULT_LAVA_CONFIG,
    color: { ...DEFAULT_LAVA_CONFIG.color },
    glow: { ...DEFAULT_LAVA_CONFIG.glow },
  };
}


/* ── second-wave scenes ───────────────────────────────────────────
 * Same lockstep rule as the first wave: every field/default mirrors
 * the Rust twin in display_core::frames::<mode>. The sim modes
 * (physarum/rd/fluid/sand/swarm) carry CONFIG only — their state
 * lives in display-core's SimHost on both the driver and inside the
 * WASM preview, so the dash never simulates them in TS. */

type RgbV = { r: number; g: number; b: number };

export type WarpPalette = "Ember" | "Phosphor" | "Aurora" | "Ocean" | "Rainbow";
export const WARP_PALETTES: readonly WarpPalette[] = ["Ember", "Phosphor", "Aurora", "Ocean", "Rainbow"];
export type WarpScene = { palette: WarpPalette; speed: number; scale: number };
export type WarpSceneConfig = WarpScene;
export const DEFAULT_WARP_CONFIG: WarpSceneConfig = { palette: "Ember", speed: 1, scale: 1 };
export function defaultWarpConfig(): WarpSceneConfig { return { ...DEFAULT_WARP_CONFIG }; }

export type FxEffect =
  | "Tunnel" | "Rotozoom" | "Twister" | "Copper" | "Moire"
  | "Kefrens" | "Julia" | "Chladni" | "Aurora" | "BlackHole";
export const FX_EFFECTS: readonly FxEffect[] = [
  "Tunnel", "Rotozoom", "Twister", "Copper", "Moire",
  "Kefrens", "Julia", "Chladni", "Aurora", "BlackHole",
];
export type FxPalette = "Ember" | "Phosphor" | "Aurora" | "Rainbow";
export const FX_PALETTES: readonly FxPalette[] = ["Ember", "Phosphor", "Aurora", "Rainbow"];
export type FxScene = { effect: FxEffect; palette: FxPalette; speed: number };
export type FxSceneConfig = FxScene;
export const DEFAULT_FX_CONFIG: FxSceneConfig = { effect: "Tunnel", palette: "Ember", speed: 1 };
export function defaultFxConfig(): FxSceneConfig { return { ...DEFAULT_FX_CONFIG }; }

export type SkyFace = "Moon" | "Sun" | "Terminator";
export const SKY_FACES: readonly SkyFace[] = ["Moon", "Sun", "Terminator"];
/** UTC sample injected by buildFrame each minute-tick. */
export type SkyTime = { year: number; month: number; day: number; hour: number; minute: number };
export type SkySceneConfig = { face: SkyFace; lat: number; lon: number; color: RgbV };
export type SkyScene = SkySceneConfig & { now: SkyTime };
export const DEFAULT_SKY_CONFIG: SkySceneConfig = {
  face: "Moon", lat: 0, lon: 0, color: { r: 0xff, g: 0xe0, b: 0xb0 },
};
export function defaultSkyConfig(): SkySceneConfig {
  return { ...DEFAULT_SKY_CONFIG, color: { ...DEFAULT_SKY_CONFIG.color } };
}

export type PongFormat = "H24" | "H12";
export type PongSceneConfig = { color: RgbV; speed: number; format: PongFormat };
export type PongScene = PongSceneConfig & {
  now: { hour: number; minute: number; second: number };
};
export const DEFAULT_PONG_CONFIG: PongSceneConfig = {
  color: { r: 0xe6, g: 0xe6, b: 0xea }, speed: 1, format: "H24",
};
export function defaultPongConfig(): PongSceneConfig {
  return { ...DEFAULT_PONG_CONFIG, color: { ...DEFAULT_PONG_CONFIG.color } };
}

export type PhysarumSceneConfig = { color: RgbV; agents: number; decay: number; speed: number };
export const DEFAULT_PHYSARUM_CONFIG: PhysarumSceneConfig = {
  color: { r: 0x5d, g: 0xff, b: 0xa9 }, agents: 3000, decay: 0.94, speed: 1,
};
export function defaultPhysarumConfig(): PhysarumSceneConfig {
  return { ...DEFAULT_PHYSARUM_CONFIG, color: { ...DEFAULT_PHYSARUM_CONFIG.color } };
}

export type RdSceneConfig = { color: RgbV; feed: number; kill: number; drift: boolean; speed: number };
export const DEFAULT_RD_CONFIG: RdSceneConfig = {
  color: { r: 0x4d, g: 0xe0, b: 0xe0 }, feed: 0.0545, kill: 0.062, drift: true, speed: 1,
};
export function defaultRdConfig(): RdSceneConfig {
  return { ...DEFAULT_RD_CONFIG, color: { ...DEFAULT_RD_CONFIG.color } };
}

export type FluidSceneConfig = { color_a: RgbV; color_b: RgbV; swirl: number; speed: number };
export const DEFAULT_FLUID_CONFIG: FluidSceneConfig = {
  color_a: { r: 0xff, g: 0x8a, b: 0x2c }, color_b: { r: 0x4d, g: 0xa3, b: 0xff }, swirl: 1, speed: 1,
};
export function defaultFluidConfig(): FluidSceneConfig {
  return {
    ...DEFAULT_FLUID_CONFIG,
    color_a: { ...DEFAULT_FLUID_CONFIG.color_a },
    color_b: { ...DEFAULT_FLUID_CONFIG.color_b },
  };
}

export type SandSceneConfig = { color: RgbV; rainbow: boolean; pour_rate: number; reset_minutes: number };
export const DEFAULT_SAND_CONFIG: SandSceneConfig = {
  color: { r: 0xff, g: 0x8a, b: 0x2c }, rainbow: true, pour_rate: 1, reset_minutes: 0,
};
export function defaultSandConfig(): SandSceneConfig {
  return { ...DEFAULT_SAND_CONFIG, color: { ...DEFAULT_SAND_CONFIG.color } };
}

export type SwarmSceneConfig = { color: RgbV; count: number; trail: number; speed: number };
export const DEFAULT_SWARM_CONFIG: SwarmSceneConfig = {
  color: { r: 0x4d, g: 0xa3, b: 0xff }, count: 60, trail: 0.9, speed: 1,
};
export function defaultSwarmConfig(): SwarmSceneConfig {
  return { ...DEFAULT_SWARM_CONFIG, color: { ...DEFAULT_SWARM_CONFIG.color } };
}

/* ── third-wave scenes ────────────────────────────────────────────
 * Mirrors display_core::frames::{tetris,fireworks,aquarium,city,maze,
 * sort}. Tetris/aquarium/city are time-injected: the persisted config
 * carries an optional IANA `timezone` (driver-side), and the render
 * frame adds `now` (local wall-clock with millis). The frame may keep
 * `timezone` too: Rust ignores unknown fields, and the preview reads
 * it to sample time in the panel's zone every animation frame. Maze and
 * sort are SimHost sims (config only on the wire). */

/** Injected local wall-clock time (display_core::LocalTime). */
export type LocalTime = { hour: number; minute: number; second: number; millis: number };

export type TetrisPalette = "Classic" | "Neon" | "Pastel" | "Mono";
export const TETRIS_PALETTES: readonly TetrisPalette[] = ["Classic", "Neon", "Pastel", "Mono"];
export type TetrisSceneConfig = {
  palette: TetrisPalette;
  /** Used by the Mono palette only. */
  color: RgbV;
  /** Pixels per cell, 2–3 (3 fills the width). */
  cell: number;
  format: "H24" | "H12";
  speed: number;
  seconds_bar: boolean;
  timezone: string | null;
};
export type TetrisScene = TetrisSceneConfig & { now: LocalTime };
export const DEFAULT_TETRIS_CONFIG: TetrisSceneConfig = {
  palette: "Classic", color: { r: 0xff, g: 0x8a, b: 0x2c }, cell: 3, format: "H24",
  speed: 1, seconds_bar: false, timezone: null,
};
export function defaultTetrisConfig(): TetrisSceneConfig {
  return { ...DEFAULT_TETRIS_CONFIG, color: { ...DEFAULT_TETRIS_CONFIG.color } };
}

export type FireworksPalette = "Festive" | "Gold" | "Neon" | "Rainbow";
export const FIREWORKS_PALETTES: readonly FireworksPalette[] = ["Festive", "Gold", "Neon", "Rainbow"];
export type FireworksShape = "Mix" | "Peony" | "Ring" | "Willow" | "Palm" | "Heart" | "Crackle";
export const FIREWORKS_SHAPES: readonly FireworksShape[] = [
  "Mix", "Peony", "Ring", "Willow", "Palm", "Heart", "Crackle",
];
export type FireworksScene = {
  density: number;
  palette: FireworksPalette;
  shape: FireworksShape;
  /** Minutes between finales, 0–120 (0 = never). */
  finale_minutes: number;
  ground: boolean;
};
export type FireworksSceneConfig = FireworksScene;
export const DEFAULT_FIREWORKS_CONFIG: FireworksSceneConfig = {
  density: 1, palette: "Festive", shape: "Mix", finale_minutes: 10, ground: true,
};
export function defaultFireworksConfig(): FireworksSceneConfig { return { ...DEFAULT_FIREWORKS_CONFIG }; }

export type AquariumTheme = "Reef" | "Lagoon" | "Deep";
export const AQUARIUM_THEMES: readonly AquariumTheme[] = ["Reef", "Lagoon", "Deep"];
export type AquariumSceneConfig = {
  theme: AquariumTheme;
  fish: number;
  speed: number;
  follow_daylight: boolean;
  bubbles: boolean;
  timezone: string | null;
};
export type AquariumScene = AquariumSceneConfig & { now: LocalTime };
export const DEFAULT_AQUARIUM_CONFIG: AquariumSceneConfig = {
  theme: "Reef", fish: 7, speed: 1, follow_daylight: true, bubbles: true, timezone: null,
};
export function defaultAquariumConfig(): AquariumSceneConfig { return { ...DEFAULT_AQUARIUM_CONFIG }; }

export type CityTheme = "Classic" | "Neon" | "Snow";
export const CITY_THEMES: readonly CityTheme[] = ["Classic", "Neon", "Snow"];
export type CitySceneConfig = {
  /** Skyline seed (u32). */
  seed: number;
  theme: CityTheme;
  traffic: boolean;
  /** Ignore the clock and run a full day every 4 minutes. */
  timelapse: boolean;
  timezone: string | null;
};
export type CityScene = CitySceneConfig & { now: LocalTime };
export const DEFAULT_CITY_CONFIG: CitySceneConfig = {
  seed: 7, theme: "Classic", traffic: true, timelapse: false, timezone: null,
};
export function defaultCityConfig(): CitySceneConfig { return { ...DEFAULT_CITY_CONFIG }; }

export type MazeAlgorithm = "Cycle" | "Backtracker" | "Prim" | "Kruskal";
export const MAZE_ALGORITHMS: readonly MazeAlgorithm[] = ["Cycle", "Backtracker", "Prim", "Kruskal"];
export type MazeSolver = "Flood" | "Mouse";
export const MAZE_SOLVERS: readonly MazeSolver[] = ["Flood", "Mouse"];
export type MazePalette = "Rainbow" | "Ice" | "Ember";
export const MAZE_PALETTES: readonly MazePalette[] = ["Rainbow", "Ice", "Ember"];
export type MazeSceneConfig = {
  algorithm: MazeAlgorithm;
  solver: MazeSolver;
  palette: MazePalette;
  speed: number;
};
export const DEFAULT_MAZE_CONFIG: MazeSceneConfig = {
  algorithm: "Cycle", solver: "Flood", palette: "Rainbow", speed: 1,
};
export function defaultMazeConfig(): MazeSceneConfig { return { ...DEFAULT_MAZE_CONFIG }; }

export type SortAlgorithm =
  | "Cycle" | "Bubble" | "Cocktail" | "Insertion" | "Selection"
  | "Shell" | "Comb" | "Quick" | "Heap" | "Merge" | "Radix";
export const SORT_ALGORITHMS: readonly SortAlgorithm[] = [
  "Cycle", "Bubble", "Cocktail", "Insertion", "Selection",
  "Shell", "Comb", "Quick", "Heap", "Merge", "Radix",
];
export type SortStyle = "Bars" | "Dots" | "Wheel";
export const SORT_STYLES: readonly SortStyle[] = ["Bars", "Dots", "Wheel"];
export type SortPalette = "Rainbow" | "Ember" | "Ice";
export const SORT_PALETTES: readonly SortPalette[] = ["Rainbow", "Ember", "Ice"];
export type SortSceneConfig = {
  algorithm: SortAlgorithm;
  style: SortStyle;
  palette: SortPalette;
  speed: number;
  labels: boolean;
};
export const DEFAULT_SORT_CONFIG: SortSceneConfig = {
  algorithm: "Cycle", style: "Bars", palette: "Rainbow", speed: 1, labels: true,
};
export function defaultSortConfig(): SortSceneConfig { return { ...DEFAULT_SORT_CONFIG }; }

/** Mode-gallery grouping. Sections render in this order. */
export type ModeCategory = "signal" | "canvas" | "ambient" | "lab" | "diag";

export const MODE_CATEGORIES: { id: ModeCategory; label: string; blurb: string }[] = [
  { id: "signal", label: "Words & time", blurb: "Messages, clocks and the sky" },
  { id: "canvas", label: "Your pictures", blurb: "Upload, animate or draw pixels" },
  { id: "ambient", label: "Ambient", blurb: "Calm procedural motion" },
  { id: "lab", label: "Simulations", blurb: "Living systems that evolve" },
  { id: "diag", label: "Diagnostics", blurb: "Check the panel's health" },
];

export type ModeMeta = {
  id: PanelMode;
  /** Short display name (sentence case). */
  label: string;
  /** One readable line describing what it looks like. */
  blurb: string;
  category: ModeCategory;
  /** Extra search terms for the gallery filter. */
  keywords?: string;
};

/**
 * Every switchable mode, in gallery order. Adding a scene? See the
 * checklist at the top of scenes/index.ts.
 */
export const MODES: ModeMeta[] = [
  { id: "text", label: "Messages", blurb: "Scrolling text from the message queue", category: "signal", keywords: "text marquee words queue send" },
  { id: "clock", label: "Clock", blurb: "The current time, big and clear", category: "signal", keywords: "time hours digital" },
  { id: "pong", label: "Pong clock", blurb: "Two paddles play; the score is the time", category: "signal", keywords: "game retro time" },
  { id: "sky", label: "Sky", blurb: "Tonight's moon, the sun, or day and night", category: "signal", keywords: "moon sun phase astronomy terminator" },
  { id: "tetris", label: "Tetris clock", blurb: "Falling blocks rebuild the time every minute", category: "signal", keywords: "tetromino blocks game time clock retro" },
  { id: "image", label: "Image", blurb: "Show a photo or picture you upload", category: "canvas", keywords: "photo picture upload bitmap png jpg" },
  { id: "gif", label: "GIF", blurb: "Loop an animated GIF you upload", category: "canvas", keywords: "animation upload loop" },
  { id: "paint", label: "Paint", blurb: "Draw pixel art right on the grid", category: "canvas", keywords: "draw pixel art brush doodle" },
  { id: "plasma", label: "Plasma", blurb: "Soft, drifting waves of colour", category: "ambient", keywords: "sine waves colour" },
  { id: "warp", label: "Warp", blurb: "Flowing, marbled noise", category: "ambient", keywords: "noise flow marble domain" },
  { id: "fire", label: "Fire", blurb: "A crackling fireplace", category: "ambient", keywords: "flame fireplace cozy" },
  { id: "rain", label: "Digital rain", blurb: "Falling streams of green code", category: "ambient", keywords: "matrix code streams" },
  { id: "starfield", label: "Starfield", blurb: "Flying through the stars", category: "ambient", keywords: "space stars warp hyperspace" },
  { id: "lava", label: "Lava lamp", blurb: "Slow, gooey blobs rising and falling", category: "ambient", keywords: "lava lamp metaballs blobs" },
  { id: "fx", label: "Demo effects", blurb: "Classic demoscene tunnels, twisters and more", category: "ambient", keywords: "demoscene tunnel rotozoom julia black hole" },
  { id: "fireworks", label: "Fireworks", blurb: "Shells bursting into peonies, rings and willows", category: "ambient", keywords: "celebration party new year bursts sparks" },
  { id: "aquarium", label: "Aquarium", blurb: "A pixel fish tank lit by the time of day", category: "ambient", keywords: "fish tank ocean reef sea water" },
  { id: "city", label: "Night city", blurb: "A skyline whose windows follow the real clock", category: "ambient", keywords: "skyline buildings windows traffic town night" },
  { id: "shapes", label: "3D shapes", blurb: "Spinning wireframe cubes and friends", category: "ambient", keywords: "cube wireframe 3d torus hypercube" },
  { id: "life", label: "Game of Life", blurb: "Conway's cells being born and dying", category: "lab", keywords: "conway cellular automaton" },
  { id: "physarum", label: "Slime mould", blurb: "Glowing vein networks that grow", category: "lab", keywords: "physarum veins network organic" },
  { id: "rd", label: "Turing patterns", blurb: "Coral and fingerprint patterns forming", category: "lab", keywords: "reaction diffusion gray scott coral turing" },
  { id: "fluid", label: "Fluid", blurb: "Two colours of ink swirling in water", category: "lab", keywords: "ink smoke swirl" },
  { id: "sand", label: "Sand", blurb: "Falling grains piling up like an hourglass", category: "lab", keywords: "hourglass grains particles" },
  { id: "swarm", label: "Swarm", blurb: "A flock of birds leaving light trails", category: "lab", keywords: "boids flock birds" },
  { id: "maze", label: "Maze", blurb: "A maze carves itself, then gets solved", category: "lab", keywords: "labyrinth solve path backtracker prim kruskal" },
  { id: "sort", label: "Sorting", blurb: "Ten algorithms sorting 64 bars, live", category: "lab", keywords: "algorithm bubble quick merge heap bars sort" },
  { id: "test", label: "Test pattern", blurb: "Colour bars and grids to check the panel", category: "diag", keywords: "diagnostic bars debug" },
];

/** Metadata for a mode id (unknown ids fall back to the first entry). */
export const modeMeta = (id: PanelMode): ModeMeta =>
  MODES.find((m) => m.id === id) ?? MODES[0];
