/**
 * MCP server for the LED fleet, mounted at `/mcp`.
 *
 * Streamable-HTTP transport via `mcp-handler`. Unauthed — same data
 * surface the dash UI exposes to anyone on the public URL. Tools wrap
 * the same Supabase queries as `src/utils/actions.ts` but address
 * panels by `name` (the human-meaningful id like "floater") rather
 * than UUID, so an agent can list_panels once and then keep speaking
 * names.
 */

import { createMcpHandler } from "mcp-handler";
import { z } from "zod";
import { createClient } from "@supabase/supabase-js";

import {
  DEFAULT_CLOCK_CONFIG,
  DEFAULT_FIRE_CONFIG,
  DEFAULT_FLUID_CONFIG,
  DEFAULT_FX_CONFIG,
  DEFAULT_LAVA_CONFIG,
  DEFAULT_LIFE_CONFIG,
  DEFAULT_PHYSARUM_CONFIG,
  DEFAULT_PLASMA_CONFIG,
  DEFAULT_PONG_CONFIG,
  DEFAULT_RAIN_CONFIG,
  DEFAULT_RD_CONFIG,
  DEFAULT_SAND_CONFIG,
  DEFAULT_SHAPES_CONFIG,
  DEFAULT_SKY_CONFIG,
  DEFAULT_STARFIELD_CONFIG,
  DEFAULT_SWARM_CONFIG,
  DEFAULT_TEST_CONFIG,
  DEFAULT_WARP_CONFIG,
  DEFAULT_TETRIS_CONFIG,
  DEFAULT_FIREWORKS_CONFIG,
  DEFAULT_AQUARIUM_CONFIG,
  DEFAULT_CITY_CONFIG,
  DEFAULT_MAZE_CONFIG,
  DEFAULT_SORT_CONFIG,
  MODES,
} from "@/app/scenes/types";
import type { Database } from "@/types/supabase";

export const runtime = "nodejs";
// Keep the function alive long enough for streaming responses on
// stateless transports (per mcp-handler's docs).
export const maxDuration = 60;

const supabase = createClient<Database>(
  process.env.NEXT_PUBLIC_SUPABASE_URL,
  process.env.NEXT_PUBLIC_SUPABASE_ANON_KEY,
);

/* ─── helpers ─────────────────────────────────────────────────────── */

const ok = (body: unknown) => ({
  content: [
    { type: "text" as const, text: JSON.stringify(body, null, 2) },
  ],
});

const err = (message: string) => ({
  isError: true,
  content: [{ type: "text" as const, text: message }],
});

const panelByName = async (name: string) => {
  const { data, error } = await supabase
    .from("panels")
    .select("*")
    .eq("name", name)
    .maybeSingle()
    .throwOnError();
  if (error) throw error;
  return data;
};

const touchPanel = async (panelId: string) => {
  await supabase
    .from("panels")
    .update({ last_updated: new Date().toISOString() })
    .eq("id", panelId)
    .throwOnError();
};

/**
 * Resolve a panel name (or "all") to ids + names. Narrow select: the
 * live tools never need the (possibly multi-MB) mode_config.
 */
const panelTargets = async (name: string) => {
  const q = supabase.from("panels").select("id,name,is_off,last_seen");
  const { data } = await (name === "all" ? q : q.eq("name", name)).throwOnError();
  return data ?? [];
};

/**
 * Realtime Broadcast to panels' `driver:<id>` topics via the REST
 * endpoint: one request fans out to every target. Broadcast never
 * touches Postgres (no `last_updated` bump, so no row re-download by
 * drivers or open dashboards); a panel that's offline just misses it.
 */
const broadcast = async (panelIds: string[], event: string, payloads: unknown[]) => {
  const url = process.env.NEXT_PUBLIC_SUPABASE_URL;
  const key = process.env.NEXT_PUBLIC_SUPABASE_ANON_KEY;
  const res = await fetch(`${url}/realtime/v1/api/broadcast`, {
    method: "POST",
    headers: {
      apikey: key,
      Authorization: `Bearer ${key}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({
      messages: panelIds.flatMap((id) =>
        payloads.map((payload) => ({ topic: `driver:${id}`, event, payload, private: false })),
      ),
    }),
  });
  if (!res.ok) throw new Error(`Realtime broadcast failed: ${res.status} ${res.statusText}`);
};

/**
 * Doodle burst limits. Each stroke is one Broadcast message per target
 * panel, sent in one REST call: Supabase Realtime throttles a project
 * at ~100 msgs/s (Free), and the driver's realtime → render channel
 * holds 64 events (`live::CHANNEL_CAPACITY`), shared with anyone
 * drawing from the dash at the same time. Stay well inside both.
 */
const DOODLE_MAX_STROKES = 32;
const DOODLE_MAX_MESSAGES = 96;

const OVERLAY_KINDS = [
  "hearts",
  "confetti",
  "fireworks",
  "sparkle",
  "smile",
  "ripple",
  "ping",
  "toast",
] as const;

/** Status colors for `notify` (the ping border + banner). */
const NOTIFY_COLORS = {
  attention: { r: 255, g: 170, b: 40 },
  done: { r: 70, g: 255, b: 140 },
  error: { r: 255, g: 60, b: 80 },
  info: { r: 80, g: 170, b: 255 },
} as const;

const randomSeed = () => (Math.floor(Math.random() * 0xfffffffe) + 1) >>> 0;

const liveResult = (
  targets: { name: string; is_off: boolean; last_seen: string }[],
  extra: Record<string, unknown>,
) => ({
  ...extra,
  sent_to: targets.map((t) => t.name),
  // Broadcast is fire-and-forget: say which panels won't show it.
  not_showing: targets
    .filter((t) => t.is_off || !isOnline(t.last_seen))
    .map((t) => `${t.name} (${t.is_off ? "off" : "offline"})`),
});

/** A panel is "online" if it pinged within ~3× its 30 s heartbeat. */
const isOnline = (lastSeen: string) =>
  Date.now() - new Date(lastSeen).getTime() < 90_000;

const summarisePanel = (
  p: Database["public"]["Tables"]["panels"]["Row"],
) => ({
  name: p.name,
  description: p.description,
  mode: p.mode,
  is_paused: p.is_paused,
  is_off: p.is_off,
  brightness: p.brightness,
  timezone: p.timezone,
  online: isOnline(p.last_seen),
  last_seen: p.last_seen,
  last_updated: p.last_updated,
  driver_version: p.driver_version,
});

/**
 * mode_config for image/gif/paint contains a bitmap (~16 KB for a
 * 64×64 RGBA image; multi-MB for gifs). Returning that verbatim from
 * get_panel pollutes the agent's context for no benefit — the agent
 * can render the panel via the dash. Strip the bitmap and report
 * dimensions only.
 */
const redactBitmaps = (
  mode: string,
  modeConfig: Database["public"]["Tables"]["panels"]["Row"]["mode_config"],
) => {
  if (!modeConfig || typeof modeConfig !== "object") return modeConfig;
  if (mode === "image" || mode === "paint") {
    const cfg = modeConfig as { width?: number; height?: number; bitmap?: number[]; source?: string };
    return {
      width: cfg.width,
      height: cfg.height,
      pixel_count: Array.isArray(cfg.bitmap) ? cfg.bitmap.length / 4 : 0,
      source: cfg.source,
      _redacted: "bitmap stripped — fetch via the dashboard if you need pixel data",
    };
  }
  if (mode === "gif") {
    const cfg = modeConfig as {
      width?: number;
      height?: number;
      frames?: { delay_ms: number }[];
      speed?: number;
      source?: string;
    };
    return {
      width: cfg.width,
      height: cfg.height,
      frame_count: cfg.frames?.length ?? 0,
      total_duration_ms: (cfg.frames ?? []).reduce((a, f) => a + (f.delay_ms ?? 0), 0),
      speed: cfg.speed,
      source: cfg.source,
      _redacted: "frame bitmaps stripped — fetch via the dashboard if you need pixel data",
    };
  }
  return modeConfig;
};

/* ─── shared zod fragments ────────────────────────────────────────── */

const Rgb = z.object({
  r: z.number().int().min(0).max(255),
  g: z.number().int().min(0).max(255),
  b: z.number().int().min(0).max(255),
});

const TextColor = z.union([
  z.object({ Rgb }),
  z.object({
    Rainbow: z.object({
      is_per_letter: z.boolean(),
      speed: z
        .number()
        .int()
        .min(1)
        .max(50)
        .describe("Hue cycle rate. Integer 1-50 (driver wants u32)."),
    }),
  }),
]);

const ClockConfig = z
  .object({
    format: z.enum(["H12", "H24"]).optional(),
    show_seconds: z.boolean().optional(),
    show_meridiem: z.boolean().optional(),
    timezone: z.string().nullable().optional(),
    color: Rgb.optional(),
  })
  .optional();

const LifeConfig = z
  .object({
    color: Rgb.optional(),
    step_interval_frames: z.number().int().min(1).max(120).optional(),
  })
  .optional();

const ShapesConfig = z
  .object({
    kind: z
      .enum([
        "Cube",
        "Tetrahedron",
        "Octahedron",
        "Icosahedron",
        "Torus",
        "Hypercube",
      ])
      .optional(),
    color: Rgb.optional(),
    speed: z.number().min(0.05).max(16).optional(),
    depth_shade: z.boolean().optional(),
    opacity: z.number().min(0).max(1).optional(),
  })
  .optional();

const TestConfig = z
  .object({
    pattern: z.enum(["ColorBars", "Gradient", "Checkerboard"]).optional(),
  })
  .optional();

const PlasmaConfig = z
  .object({
    palette: z.enum(["Ember", "Phosphor", "Aurora", "Rainbow"]).optional(),
    speed: z.number().min(0.05).max(8).optional(),
    scale: z.number().min(0.25).max(4).optional(),
  })
  .optional();

const FireConfig = z
  .object({
    palette: z.enum(["Classic", "Gas", "Phosphor"]).optional(),
    intensity: z.number().min(0).max(1).optional(),
    wind: z.number().min(-1).max(1).optional(),
    embers: z.boolean().optional(),
  })
  .optional();

const RainConfig = z
  .object({
    color: Rgb.optional(),
    density: z.number().min(0).max(1).optional(),
    speed: z.number().min(0.1).max(4).optional(),
    tail: z.number().int().min(2).max(48).optional(),
  })
  .optional();

const StarfieldConfig = z
  .object({
    color: Rgb.optional(),
    warp: z.number().min(0.1).max(8).optional(),
    density: z.number().int().min(8).max(256).optional(),
    thermal: z.boolean().optional(),
    twinkle: z.boolean().optional(),
  })
  .optional();

const LavaConfig = z
  .object({
    color: Rgb.optional(),
    glow: Rgb.optional(),
    blob_count: z.number().int().min(2).max(8).optional(),
    speed: z.number().min(0.05).max(4).optional(),
    goo: z.number().min(0).max(1).optional(),
  })
  .optional();

const WarpConfig = z
  .object({
    palette: z
      .enum(["Ember", "Phosphor", "Aurora", "Ocean", "Rainbow"])
      .optional(),
    speed: z.number().min(0.05).max(8).optional(),
    scale: z.number().min(0.25).max(4).optional(),
  })
  .optional();

const FxConfig = z
  .object({
    effect: z
      .enum([
        "Tunnel",
        "Rotozoom",
        "Twister",
        "Copper",
        "Moire",
        "Kefrens",
        "Julia",
        "Chladni",
        "Aurora",
        "BlackHole",
      ])
      .optional(),
    palette: z.enum(["Ember", "Phosphor", "Aurora", "Rainbow"]).optional(),
    speed: z.number().min(0.05).max(8).optional(),
  })
  .optional();

const SkyConfig = z
  .object({
    face: z.enum(["Moon", "Sun", "Terminator"]).optional(),
    lat: z.number().min(-90).max(90).optional(),
    lon: z.number().min(-180).max(180).optional(),
    color: Rgb.optional(),
  })
  .optional();

const PongConfig = z
  .object({
    color: Rgb.optional(),
    speed: z.number().min(0.25).max(4).optional(),
    format: z.enum(["H24", "H12"]).optional(),
  })
  .optional();

const PhysarumConfig = z
  .object({
    color: Rgb.optional(),
    agents: z.number().int().min(200).max(8000).optional(),
    decay: z.number().min(0.8).max(0.99).optional(),
    speed: z.number().min(0.1).max(4).optional(),
  })
  .optional();

const RdConfig = z
  .object({
    color: Rgb.optional(),
    feed: z.number().min(0.01).max(0.12).optional(),
    kill: z.number().min(0.04).max(0.08).optional(),
    drift: z.boolean().optional(),
    speed: z.number().min(0.1).max(4).optional(),
  })
  .optional();

const FluidConfig = z
  .object({
    color_a: Rgb.optional(),
    color_b: Rgb.optional(),
    swirl: z.number().min(0.2).max(4).optional(),
    speed: z.number().min(0.1).max(4).optional(),
  })
  .optional();

const SandConfig = z
  .object({
    color: Rgb.optional(),
    rainbow: z.boolean().optional(),
    pour_rate: z.number().min(0.1).max(4).optional(),
    reset_minutes: z.number().int().min(0).max(1440).optional(),
  })
  .optional();

const SwarmConfig = z
  .object({
    color: Rgb.optional(),
    count: z.number().int().min(10).max(200).optional(),
    trail: z.number().min(0.5).max(0.98).optional(),
    speed: z.number().min(0.1).max(4).optional(),
  })
  .optional();

// Third-wave scenes. Ranges mirror the Rust clamps in
// display_core::frames::{tetris,fireworks,aquarium,city,maze,sort} and
// the dash parse*Config helpers.
const TetrisConfig = z
  .object({
    palette: z.enum(["Classic", "Neon", "Pastel", "Mono"]).optional(),
    color: Rgb.optional().describe("Block color; used by the Mono palette only."),
    cell: z.number().int().min(2).max(3).optional(),
    format: z.enum(["H24", "H12"]).optional(),
    speed: z.number().min(0.25).max(4).optional(),
    seconds_bar: z.boolean().optional(),
    timezone: z.string().nullable().optional(),
  })
  .optional();

const FireworksConfig = z
  .object({
    density: z.number().min(0.25).max(3).optional(),
    palette: z.enum(["Festive", "Gold", "Neon", "Rainbow"]).optional(),
    shape: z
      .enum(["Mix", "Peony", "Ring", "Willow", "Palm", "Heart", "Crackle"])
      .optional(),
    finale_minutes: z.number().int().min(0).max(120).optional(),
    ground: z.boolean().optional(),
  })
  .optional();

const AquariumConfig = z
  .object({
    theme: z.enum(["Reef", "Lagoon", "Deep"]).optional(),
    fish: z.number().int().min(0).max(12).optional(),
    speed: z.number().min(0.25).max(3).optional(),
    follow_daylight: z.boolean().optional(),
    bubbles: z.boolean().optional(),
    timezone: z.string().nullable().optional(),
  })
  .optional();

const CityConfig = z
  .object({
    seed: z.number().int().min(0).max(4294967295).optional(),
    theme: z.enum(["Classic", "Neon", "Snow"]).optional(),
    traffic: z.boolean().optional(),
    timelapse: z.boolean().optional(),
    timezone: z.string().nullable().optional(),
  })
  .optional();

const MazeConfig = z
  .object({
    algorithm: z.enum(["Cycle", "Backtracker", "Prim", "Kruskal"]).optional(),
    solver: z.enum(["Flood", "Mouse"]).optional(),
    palette: z.enum(["Rainbow", "Ice", "Ember"]).optional(),
    speed: z.number().min(0.25).max(4).optional(),
  })
  .optional();

const SortConfig = z
  .object({
    algorithm: z
      .enum([
        "Cycle",
        "Bubble",
        "Cocktail",
        "Insertion",
        "Selection",
        "Shell",
        "Comb",
        "Quick",
        "Heap",
        "Merge",
        "Radix",
      ])
      .optional(),
    style: z.enum(["Bars", "Dots", "Wheel"]).optional(),
    palette: z.enum(["Rainbow", "Ember", "Ice"]).optional(),
    speed: z.number().min(0.25).max(4).optional(),
    labels: z.boolean().optional(),
  })
  .optional();

/* ─── handler ─────────────────────────────────────────────────────── */

const handler = createMcpHandler(
  (server) => {
    /* ── reads ──────────────────────────────────────────────────── */

    server.registerTool(
      "list_panels",
      {
        title: "List LED panels",
        description:
          "List every deployed LED panel with current state: name, mode, paused flag, online flag, last_seen, last_updated, driver version. Always start here when addressing panels — every other tool takes a panel by `name`.",
        inputSchema: {},
        annotations: {
          readOnlyHint: true,
          idempotentHint: true,
          openWorldHint: false,
        },
      },
      async () => {
        const { data, error } = await supabase
          .from("panels")
          .select("*")
          .order("name", { ascending: true })
          .throwOnError();
        if (error) throw error;
        return ok({ panels: (data ?? []).map(summarisePanel) });
      },
    );

    server.registerTool(
      "get_panel",
      {
        title: "Inspect one panel",
        description:
          "Read the full state of one panel by name: mode, mode-specific config (clock/life/shapes/test/etc.), paused flag, online flag, queued text entries (only meaningful when mode is 'text'). Errors if no panel matches the given name — call list_panels first.",
        inputSchema: {
          name: z.string().min(1).describe("Panel name, e.g. 'floater'."),
        },
        annotations: {
          readOnlyHint: true,
          idempotentHint: true,
          openWorldHint: false,
        },
      },
      async ({ name }) => {
        const panel = await panelByName(name);
        if (!panel) return err(`No panel named '${name}'. Try list_panels.`);
        const { data: entries, error } = await supabase
          .from("entries")
          .select("*")
          .eq("panel_id", panel.id)
          .order("order", { ascending: true })
          .throwOnError();
        if (error) throw error;
        return ok({
          ...summarisePanel(panel),
          mode_config: redactBitmaps(panel.mode, panel.mode_config),
          entries: entries ?? [],
        });
      },
    );

    server.registerTool(
      "list_messages",
      {
        title: "List queued text messages",
        description:
          "List the text entries queued on a panel, in display order. The driver renders the top entries (up to ~7) on the matrix; the rest sit in the queue. Each entry has an id, text, and per-entry color + marquee speed options.",
        inputSchema: {
          name: z.string().min(1).describe("Panel name."),
        },
        annotations: {
          readOnlyHint: true,
          idempotentHint: true,
          openWorldHint: false,
        },
      },
      async ({ name }) => {
        const panel = await panelByName(name);
        if (!panel) return err(`No panel named '${name}'. Try list_panels.`);
        const { data, error } = await supabase
          .from("entries")
          .select("*")
          .eq("panel_id", panel.id)
          .order("order", { ascending: true })
          .throwOnError();
        if (error) throw error;
        return ok({ entries: data ?? [] });
      },
    );

    server.registerTool(
      "list_modes",
      {
        title: "List available modes",
        description:
          "List the modes a panel can be set to via MCP, with the mode_config shape each accepts. Modes that need a bitmap upload (image, gif, paint) aren't switchable from MCP — change those from the dashboard. Use this before set_mode if unsure of the schema.",
        inputSchema: {},
        annotations: {
          readOnlyHint: true,
          idempotentHint: true,
          openWorldHint: false,
        },
      },
      async () => {
        const supportsConfig: Record<string, unknown> = {
          text: { description: "No mode_config — use send_message to add text." },
          clock: {
            description: "Wall clock. All fields optional; defaults shown.",
            schema: {
              format: "'H12' | 'H24'",
              show_seconds: "boolean",
              show_meridiem: "boolean",
              timezone: "IANA tz string or null (use Pi system tz)",
              color: "{ r, g, b } 0-255",
            },
            defaults: DEFAULT_CLOCK_CONFIG,
          },
          life: {
            description: "Game of Life ambient pattern.",
            schema: {
              color: "{ r, g, b } 0-255",
              step_interval_frames:
                "integer 1-120; lower = faster generations (~60 fps base)",
            },
            defaults: DEFAULT_LIFE_CONFIG,
          },
          shapes: {
            description: "Rotating 3D wireframe.",
            schema: {
              kind: "'Cube' | 'Tetrahedron' | 'Octahedron' | 'Icosahedron' | 'Torus' | 'Hypercube'",
              color: "{ r, g, b } 0-255",
              speed: "0.05-16 (1.0 ≈ 6 RPM/axis)",
              depth_shade: "boolean (off by default; reads as flicker on small panels)",
              opacity: "0-1 (0 = wireframe, 1 = solid faces)",
            },
            defaults: DEFAULT_SHAPES_CONFIG,
          },
          test: {
            description: "Static diagnostic patterns.",
            schema: { pattern: "'ColorBars' | 'Gradient' | 'Checkerboard'" },
            defaults: DEFAULT_TEST_CONFIG,
          },
          plasma: {
            description: "Demoscene plasma — drifting sine fields.",
            schema: {
              palette: "'Ember' | 'Phosphor' | 'Aurora' | 'Rainbow'",
              speed: "0.05-8 animation rate",
              scale: "0.25-4 blob size (higher = larger)",
            },
            defaults: DEFAULT_PLASMA_CONFIG,
          },
          fire: {
            description: "Procedural flame with palette presets.",
            schema: {
              palette: "'Classic' | 'Gas' | 'Phosphor'",
              intensity: "0-1 flame height",
              wind: "-1..1 lateral lean",
              embers: "boolean — detached sparks above the tips",
            },
            defaults: DEFAULT_FIRE_CONFIG,
          },
          rain: {
            description: "Digital rain — falling streams with decaying tails.",
            schema: {
              color: "{ r, g, b } 0-255",
              density: "0-1 fraction of active columns",
              speed: "0.1-4 fall rate",
              tail: "integer 2-48 tail length in pixels",
            },
            defaults: DEFAULT_RAIN_CONFIG,
          },
          starfield: {
            description: "Perspective starfield flying toward the viewer.",
            schema: {
              color: "{ r, g, b } 0-255 (ignored when thermal=true)",
              warp: "0.1-8 flight speed (streaks above ~3)",
              density: "integer 8-256 concurrent stars",
              thermal: "boolean — speed-mapped blue→white→orange",
              twinkle: "boolean — per-star shimmer at low warp",
            },
            defaults: DEFAULT_STARFIELD_CONFIG,
          },
          lava: {
            description: "Lava lamp — slow metaballs over a background glow.",
            schema: {
              color: "{ r, g, b } blob core color",
              glow: "{ r, g, b } background fluid color",
              blob_count: "integer 2-8",
              speed: "0.05-4 drift rate",
              goo: "0-1 edge softness (0 crisp, 1 nebula)",
            },
            defaults: DEFAULT_LAVA_CONFIG,
          },
          warp: {
            description: "Domain-warped noise flow — slow organic drift.",
            schema: {
              palette: "'Ember' | 'Phosphor' | 'Aurora' | 'Ocean' | 'Rainbow'",
              speed: "0.05-8 animation rate",
              scale: "0.25-4 feature size (higher = larger)",
            },
            defaults: DEFAULT_WARP_CONFIG,
          },
          fx: {
            description: "Demoscene effect pack — one effect at a time.",
            schema: {
              effect:
                "'Tunnel' | 'Rotozoom' | 'Twister' | 'Copper' | 'Moire' | 'Kefrens' | 'Julia' | 'Chladni' | 'Aurora' | 'BlackHole'",
              palette: "'Ember' | 'Phosphor' | 'Aurora' | 'Rainbow'",
              speed: "0.05-8 animation rate",
            },
            defaults: DEFAULT_FX_CONFIG,
          },
          sky: {
            description:
              "Astronomy face: live moon phase, sun position, or day/night terminator for a given location.",
            schema: {
              face: "'Moon' | 'Sun' | 'Terminator'",
              lat: "-90..90 latitude in degrees",
              lon: "-180..180 longitude in degrees",
              color: "{ r, g, b } 0-255",
            },
            defaults: DEFAULT_SKY_CONFIG,
          },
          pong: {
            description:
              "Pong clock — two paddles rally and the score is the time.",
            schema: {
              color: "{ r, g, b } 0-255",
              speed: "0.25-4 ball/rally rate",
              format: "'H24' | 'H12'",
            },
            defaults: DEFAULT_PONG_CONFIG,
          },
          physarum: {
            description: "Slime-mold simulation — emergent vein networks.",
            schema: {
              color: "{ r, g, b } 0-255",
              agents: "integer 200-8000 concurrent agents",
              decay: "0.8-0.99 trail decay (higher = longer-lived veins)",
              speed: "0.1-4 sim rate",
            },
            defaults: DEFAULT_PHYSARUM_CONFIG,
          },
          rd: {
            description:
              "Gray-Scott reaction-diffusion — coral/fingerprint patterns.",
            schema: {
              color: "{ r, g, b } 0-255",
              feed: "0.01-0.12 feed rate (with kill, selects the pattern regime)",
              kill: "0.04-0.08 kill rate",
              drift: "boolean — slowly wander the feed/kill parameters",
              speed: "0.1-4 sim rate",
            },
            defaults: DEFAULT_RD_CONFIG,
          },
          fluid: {
            description: "Two dyes advected in a stable-fluids velocity field.",
            schema: {
              color_a: "{ r, g, b } first dye color",
              color_b: "{ r, g, b } second dye color",
              swirl: "0.2-4 vorticity strength",
              speed: "0.1-4 sim rate",
            },
            defaults: DEFAULT_FLUID_CONFIG,
          },
          sand: {
            description: "Falling-sand hourglass — grains pour and pile.",
            schema: {
              color: "{ r, g, b } grain color (ignored when rainbow=true)",
              rainbow: "boolean — hue-cycle the pouring grains",
              pour_rate: "0.1-4 grains-per-step multiplier",
              reset_minutes:
                "integer 0-1440; hourglass fill window in minutes (0 = continuous fill/drain loop)",
            },
            defaults: DEFAULT_SAND_CONFIG,
          },
          swarm: {
            description: "Boids flock with decaying light trails.",
            schema: {
              color: "{ r, g, b } 0-255",
              count: "integer 10-200 boids",
              trail: "0.5-0.98 trail persistence (higher = longer trails)",
              speed: "0.1-4 flight rate",
            },
            defaults: DEFAULT_SWARM_CONFIG,
          },
          tetris: {
            description:
              "Tetris clock — falling tetrominoes rebuild HH:MM at every minute change; the board clears on the hour.",
            schema: {
              palette: "'Classic' | 'Neon' | 'Pastel' | 'Mono'",
              color: "{ r, g, b } 0-255 (Mono palette only)",
              cell: "integer 2-3 pixels per block (3 fills the width)",
              format: "'H24' | 'H12'",
              speed: "0.25-4 drop speed",
              seconds_bar: "boolean — thin bar under the digits fills across the minute",
              timezone: "IANA zone string, or null for the Pi's local time",
            },
            defaults: DEFAULT_TETRIS_CONFIG,
          },
          fireworks: {
            description:
              "Fireworks — shells burst into peonies, rings, willows, palms, hearts and crackle, with a periodic finale.",
            schema: {
              density: "0.25-3 launch rate",
              palette: "'Festive' | 'Gold' | 'Neon' | 'Rainbow'",
              shape: "'Mix' | 'Peony' | 'Ring' | 'Willow' | 'Palm' | 'Heart' | 'Crackle'",
              finale_minutes: "integer 0-120 minutes between finales (0 = never)",
              ground: "boolean — hill silhouette along the bottom",
            },
            defaults: DEFAULT_FIREWORKS_CONFIG,
          },
          aquarium: {
            description:
              "Aquarium — pixel fish tank whose lighting follows the time of day (dawn, golden hour, moonlit night).",
            schema: {
              theme: "'Reef' | 'Lagoon' | 'Deep'",
              fish: "integer 0-12",
              speed: "0.25-3 swim rate",
              follow_daylight: "boolean — light follows the local clock (false = always day)",
              bubbles: "boolean",
              timezone: "IANA zone string, or null for the Pi's local time",
            },
            defaults: DEFAULT_AQUARIUM_CONFIG,
          },
          city: {
            description:
              "Night city — a seeded skyline whose windows, sky and traffic follow the real clock.",
            schema: {
              seed: "integer 0-4294967295 skyline seed",
              theme: "'Classic' | 'Neon' | 'Snow'",
              traffic: "boolean — cars following rush hours",
              timelapse: "boolean — ignore the clock and run a full day every 4 minutes",
              timezone: "IANA zone string, or null for the Pi's local time",
            },
            defaults: DEFAULT_CITY_CONFIG,
          },
          maze: {
            description:
              "Maze — a 31×31 maze carves itself live, gets solved, and its shortest path lights up.",
            schema: {
              algorithm: "'Cycle' | 'Backtracker' | 'Prim' | 'Kruskal' (changing restarts)",
              solver: "'Flood' | 'Mouse' (changing restarts)",
              palette: "'Rainbow' | 'Ice' | 'Ember'",
              speed: "0.25-4 sim rate",
            },
            defaults: DEFAULT_MAZE_CONFIG,
          },
          sort: {
            description:
              "Sorting show — 64 shuffled values sorted live by ten algorithms (compares flash white, writes red).",
            schema: {
              algorithm:
                "'Cycle' | 'Bubble' | 'Cocktail' | 'Insertion' | 'Selection' | 'Shell' | 'Comb' | 'Quick' | 'Heap' | 'Merge' | 'Radix' (changing restarts)",
              style: "'Bars' | 'Dots' | 'Wheel'",
              palette: "'Rainbow' | 'Ember' | 'Ice'",
              speed: "0.25-4 sort rate",
              labels: "boolean — show the algorithm's name as each run starts",
            },
            defaults: DEFAULT_SORT_CONFIG,
          },
          image: {
            description:
              "Static 64×64 bitmap. Switch from the dashboard — bitmap uploads aren't supported over MCP.",
            switchable_via_mcp: false,
          },
          gif: {
            description:
              "Animated frame loop. Switch from the dashboard — gif uploads aren't supported over MCP.",
            switchable_via_mcp: false,
          },
          paint: {
            description:
              "Pixel-grid bitmap (same shape as image). Switch via the paint_pixels tool — pass a sparse list of (x, y, r, g, b) coordinates and a 64×64 canvas is rendered.",
            switchable_via_mcp: "via paint_pixels",
          },
        };
        return ok({
          modes: MODES.map((m) => ({
            id: m.id,
            label: m.label,
            blurb: m.blurb,
            ...(supportsConfig[m.id] as Record<string, unknown>),
          })),
        });
      },
    );

    /* ── writes ─────────────────────────────────────────────────── */

    server.registerTool(
      "send_message",
      {
        title: "Send a text message",
        description:
          "Append a text message to a panel's queue. The panel must already be in 'text' mode — if it isn't, this errors and you should call set_mode with mode='text' first. New messages appear at the top of the queue. Color can be solid RGB or a Rainbow effect.",
        inputSchema: {
          name: z.string().min(1).describe("Panel name."),
          text: z.string().min(1).max(64).describe("Message body. Hard cap matches the dash composer."),
          color: TextColor.optional().describe(
            "Optional. Defaults to LED-orange RGB(255,138,44). Use { Rgb: { r, g, b } } or { Rainbow: { is_per_letter, speed } }.",
          ),
          marquee_speed: z
            .number()
            .int()
            .min(0)
            .max(50)
            .optional()
            .describe(
              "Scroll speed in pixels per render step. Integer 0-50 (driver wants u32). 0 = static — the driver auto-forces marquee for messages ≥ 12 chars regardless. Default 0; the dash typically uses ~6 for forced scrolls.",
            ),
        },
        annotations: {
          readOnlyHint: false,
          destructiveHint: false,
          idempotentHint: false,
          openWorldHint: false,
        },
      },
      async ({ name, text, color, marquee_speed }) => {
        const panel = await panelByName(name);
        if (!panel) return err(`No panel named '${name}'. Try list_panels.`);
        if (panel.mode !== "text") {
          return err(
            `Panel '${name}' is in '${panel.mode}' mode, not 'text'. Call set_mode with mode='text' first, then retry.`,
          );
        }

        const entry = {
          text,
          options: {
            color: color ?? { Rgb: { r: 255, g: 138, b: 44 } },
            marquee: { speed: marquee_speed ?? 0 },
          },
        };

        // Match entries.add.call: insert at min(order)-1 so it lands
        // at the top of the queue without rewriting other rows.
        const { data: existing } = await supabase
          .from("entries")
          .select("order")
          .eq("panel_id", panel.id)
          .throwOnError();
        const minOrder = existing && existing.length > 0
          ? Math.min(...existing.map((e) => e.order))
          : 0;

        const { data: inserted, error: insertErr } = await supabase
          .from("entries")
          .insert({ panel_id: panel.id, data: entry, order: minOrder - 1 })
          .select()
          .single()
          .throwOnError();
        if (insertErr) throw insertErr;
        await touchPanel(panel.id);
        return ok({ inserted });
      },
    );

    server.registerTool(
      "set_mode",
      {
        title: "Switch panel mode",
        description:
          "Switch a panel to a new mode. Valid modes via MCP: text, clock, pong, sky, tetris, life, shapes, plasma, warp, fire, rain, starfield, lava, fx, fireworks, aquarium, city, physarum, rd, fluid, sand, swarm, maze, sort, test (image/gif/paint require a bitmap upload from the dashboard). Pass mode_config matching the mode's schema (see list_modes); omitted fields fall back to mode defaults.",
        inputSchema: {
          name: z.string().min(1).describe("Panel name."),
          mode: z
            .enum([
              "text",
              "clock",
              "pong",
              "sky",
              "life",
              "shapes",
              "plasma",
              "warp",
              "fire",
              "rain",
              "starfield",
              "lava",
              "fx",
              "physarum",
              "rd",
              "fluid",
              "sand",
              "swarm",
              "tetris",
              "fireworks",
              "aquarium",
              "city",
              "maze",
              "sort",
              "test",
            ])
            .describe("Target mode."),
          clock_config: ClockConfig.describe("Used only when mode='clock'."),
          life_config: LifeConfig.describe("Used only when mode='life'."),
          shapes_config: ShapesConfig.describe("Used only when mode='shapes'."),
          test_config: TestConfig.describe("Used only when mode='test'."),
          plasma_config: PlasmaConfig.describe("Used only when mode='plasma'."),
          fire_config: FireConfig.describe("Used only when mode='fire'."),
          rain_config: RainConfig.describe("Used only when mode='rain'."),
          starfield_config: StarfieldConfig.describe(
            "Used only when mode='starfield'.",
          ),
          lava_config: LavaConfig.describe("Used only when mode='lava'."),
          warp_config: WarpConfig.describe("Used only when mode='warp'."),
          fx_config: FxConfig.describe("Used only when mode='fx'."),
          sky_config: SkyConfig.describe("Used only when mode='sky'."),
          pong_config: PongConfig.describe("Used only when mode='pong'."),
          physarum_config: PhysarumConfig.describe(
            "Used only when mode='physarum'.",
          ),
          rd_config: RdConfig.describe("Used only when mode='rd'."),
          fluid_config: FluidConfig.describe("Used only when mode='fluid'."),
          sand_config: SandConfig.describe("Used only when mode='sand'."),
          swarm_config: SwarmConfig.describe("Used only when mode='swarm'."),
          tetris_config: TetrisConfig.describe("Used only when mode='tetris'."),
          fireworks_config: FireworksConfig.describe(
            "Used only when mode='fireworks'.",
          ),
          aquarium_config: AquariumConfig.describe(
            "Used only when mode='aquarium'.",
          ),
          city_config: CityConfig.describe("Used only when mode='city'."),
          maze_config: MazeConfig.describe("Used only when mode='maze'."),
          sort_config: SortConfig.describe("Used only when mode='sort'."),
        },
        annotations: {
          readOnlyHint: false,
          destructiveHint: false,
          idempotentHint: true,
          openWorldHint: false,
        },
      },
      async ({
        name,
        mode,
        clock_config,
        life_config,
        shapes_config,
        test_config,
        plasma_config,
        fire_config,
        rain_config,
        starfield_config,
        lava_config,
        warp_config,
        fx_config,
        sky_config,
        pong_config,
        physarum_config,
        rd_config,
        fluid_config,
        sand_config,
        swarm_config,
        tetris_config,
        fireworks_config,
        aquarium_config,
        city_config,
        maze_config,
        sort_config,
      }) => {
        const panel = await panelByName(name);
        if (!panel) return err(`No panel named '${name}'. Try list_panels.`);

        let modeConfig: Record<string, unknown> = {};
        if (mode === "clock") {
          modeConfig = { ...DEFAULT_CLOCK_CONFIG, ...(clock_config ?? {}) };
        } else if (mode === "life") {
          modeConfig = { ...DEFAULT_LIFE_CONFIG, ...(life_config ?? {}) };
        } else if (mode === "shapes") {
          modeConfig = { ...DEFAULT_SHAPES_CONFIG, ...(shapes_config ?? {}) };
        } else if (mode === "test") {
          modeConfig = { ...DEFAULT_TEST_CONFIG, ...(test_config ?? {}) };
        } else if (mode === "plasma") {
          modeConfig = { ...DEFAULT_PLASMA_CONFIG, ...(plasma_config ?? {}) };
        } else if (mode === "fire") {
          modeConfig = { ...DEFAULT_FIRE_CONFIG, ...(fire_config ?? {}) };
        } else if (mode === "rain") {
          modeConfig = { ...DEFAULT_RAIN_CONFIG, ...(rain_config ?? {}) };
        } else if (mode === "starfield") {
          modeConfig = {
            ...DEFAULT_STARFIELD_CONFIG,
            ...(starfield_config ?? {}),
          };
        } else if (mode === "lava") {
          modeConfig = { ...DEFAULT_LAVA_CONFIG, ...(lava_config ?? {}) };
        } else if (mode === "warp") {
          modeConfig = { ...DEFAULT_WARP_CONFIG, ...(warp_config ?? {}) };
        } else if (mode === "fx") {
          modeConfig = { ...DEFAULT_FX_CONFIG, ...(fx_config ?? {}) };
        } else if (mode === "sky") {
          modeConfig = { ...DEFAULT_SKY_CONFIG, ...(sky_config ?? {}) };
        } else if (mode === "pong") {
          modeConfig = { ...DEFAULT_PONG_CONFIG, ...(pong_config ?? {}) };
        } else if (mode === "physarum") {
          modeConfig = {
            ...DEFAULT_PHYSARUM_CONFIG,
            ...(physarum_config ?? {}),
          };
        } else if (mode === "rd") {
          modeConfig = { ...DEFAULT_RD_CONFIG, ...(rd_config ?? {}) };
        } else if (mode === "fluid") {
          modeConfig = { ...DEFAULT_FLUID_CONFIG, ...(fluid_config ?? {}) };
        } else if (mode === "sand") {
          modeConfig = { ...DEFAULT_SAND_CONFIG, ...(sand_config ?? {}) };
        } else if (mode === "swarm") {
          modeConfig = { ...DEFAULT_SWARM_CONFIG, ...(swarm_config ?? {}) };
        } else if (mode === "tetris") {
          modeConfig = { ...DEFAULT_TETRIS_CONFIG, ...(tetris_config ?? {}) };
        } else if (mode === "fireworks") {
          modeConfig = {
            ...DEFAULT_FIREWORKS_CONFIG,
            ...(fireworks_config ?? {}),
          };
        } else if (mode === "aquarium") {
          modeConfig = {
            ...DEFAULT_AQUARIUM_CONFIG,
            ...(aquarium_config ?? {}),
          };
        } else if (mode === "city") {
          modeConfig = { ...DEFAULT_CITY_CONFIG, ...(city_config ?? {}) };
        } else if (mode === "maze") {
          modeConfig = { ...DEFAULT_MAZE_CONFIG, ...(maze_config ?? {}) };
        } else if (mode === "sort") {
          modeConfig = { ...DEFAULT_SORT_CONFIG, ...(sort_config ?? {}) };
        }
        // text: no config

        await supabase
          .from("panels")
          .update({
            mode,
            mode_config: modeConfig as Database["public"]["Tables"]["panels"]["Update"]["mode_config"],
            last_updated: new Date().toISOString(),
          })
          .eq("id", panel.id)
          .throwOnError();
        return ok({ name, mode, mode_config: modeConfig });
      },
    );

    server.registerTool(
      "paint_pixels",
      {
        title: "Paint pixel art",
        description:
          "Render pixel art on a panel. Switches the panel to 'paint' mode (which the driver renders identically to image mode but signals 'an agent did this' in the dash) and writes a 64×64 bitmap with the given pixels lit; unspecified pixels stay transparent/black. Coordinates: x ∈ [0, 63] left-to-right, y ∈ [0, 63] top-to-bottom — (0,0) is top-left. By default starts from a blank canvas; pass clear=false to paint on top of the panel's existing 64×64 image.",
        inputSchema: {
          name: z.string().min(1).describe("Panel name."),
          pixels: z
            .array(
              z.object({
                x: z.number().int().min(0).max(63),
                y: z.number().int().min(0).max(63),
                r: z.number().int().min(0).max(255),
                g: z.number().int().min(0).max(255),
                b: z.number().int().min(0).max(255),
              }),
            )
            .max(64 * 64)
            .describe(
              "Pixels to light. Coordinates 0-indexed; (0,0) is top-left. Up to 4096 entries (full panel). Order doesn't matter; later entries overwrite earlier ones at the same coordinate.",
            ),
          clear: z
            .boolean()
            .optional()
            .describe(
              "Start from a blank canvas (default true). Set false to keep the panel's existing 64×64 image as the base — only valid when the panel is already in 'paint' or 'image' mode with a 64×64 bitmap.",
            ),
        },
        annotations: {
          readOnlyHint: false,
          destructiveHint: false,
          idempotentHint: true,
          openWorldHint: false,
        },
      },
      async ({ name, pixels, clear }) => {
        const panel = await panelByName(name);
        if (!panel) return err(`No panel named '${name}'. Try list_panels.`);

        const W = 64;
        const H = 64;
        const startBlank = clear ?? true;
        const bitmap = new Uint8ClampedArray(W * H * 4);

        if (!startBlank) {
          const cfg = panel.mode_config as {
            width?: number;
            height?: number;
            bitmap?: number[];
          } | null;
          const sameSize = cfg?.width === W && cfg?.height === H;
          const validBitmap =
            Array.isArray(cfg?.bitmap) && cfg!.bitmap.length === W * H * 4;
          const bitmapMode = panel.mode === "paint" || panel.mode === "image";
          if (!bitmapMode || !sameSize || !validBitmap) {
            return err(
              `clear=false needs the panel already in 'paint' or 'image' mode with a 64×64 bitmap. '${name}' is in '${panel.mode}' mode${cfg ? ` (${cfg.width}×${cfg.height})` : ""}. Pass clear=true to start from a blank canvas.`,
            );
          }
          bitmap.set(cfg!.bitmap as number[]);
        }

        for (const p of pixels) {
          const idx = (p.y * W + p.x) * 4;
          bitmap[idx] = p.r;
          bitmap[idx + 1] = p.g;
          bitmap[idx + 2] = p.b;
          bitmap[idx + 3] = 255;
        }

        const config = {
          width: W,
          height: H,
          bitmap: Array.from(bitmap),
        };

        await supabase
          .from("panels")
          .update({
            mode: "paint",
            mode_config: config as Database["public"]["Tables"]["panels"]["Update"]["mode_config"],
            last_updated: new Date().toISOString(),
          })
          .eq("id", panel.id)
          .throwOnError();

        return ok({
          name,
          mode: "paint",
          width: W,
          height: H,
          pixels_written: pixels.length,
          base: startBlank ? "blank" : "existing",
        });
      },
    );

    server.registerTool(
      "set_paused",
      {
        title: "Pause or resume a panel",
        description:
          "Pause or resume a panel's render loop. While paused the panel freezes on its current frame; resuming continues from there.",
        inputSchema: {
          name: z.string().min(1).describe("Panel name."),
          paused: z.boolean().describe("true = pause, false = resume."),
        },
        annotations: {
          readOnlyHint: false,
          destructiveHint: false,
          idempotentHint: true,
          openWorldHint: false,
        },
      },
      async ({ name, paused }) => {
        const panel = await panelByName(name);
        if (!panel) return err(`No panel named '${name}'. Try list_panels.`);
        await supabase
          .from("panels")
          .update({ is_paused: paused, last_updated: new Date().toISOString() })
          .eq("id", panel.id)
          .throwOnError();
        return ok({ name, is_paused: paused });
      },
    );

    server.registerTool(
      "set_off",
      {
        title: "Turn a panel off (or back on)",
        description:
          "Power-toggle a panel: when off=true the driver short-circuits the render to a fully black frame, without changing the configured mode or losing the queue. Composes with set_paused. Flipping back to off=false resumes the same scene the panel was on before.",
        inputSchema: {
          name: z.string().min(1).describe("Panel name."),
          off: z.boolean().describe("true = render fully black, false = resume normal rendering."),
        },
        annotations: {
          readOnlyHint: false,
          destructiveHint: false,
          idempotentHint: true,
          openWorldHint: false,
        },
      },
      async ({ name, off }) => {
        const panel = await panelByName(name);
        if (!panel) return err(`No panel named '${name}'. Try list_panels.`);
        await supabase
          .from("panels")
          .update({ is_off: off, last_updated: new Date().toISOString() })
          .eq("id", panel.id)
          .throwOnError();
        return ok({ name, is_off: off });
      },
    );

    server.registerTool(
      "set_brightness",
      {
        title: "Set a panel's global brightness",
        description:
          "Set the panel's global brightness: a final 0–1 multiplier the driver applies to every pixel, independent of mode and composing with set_paused / set_off. 1 = full, 0 = black. Useful for dimming a panel at night without changing its scene.",
        inputSchema: {
          name: z.string().min(1).describe("Panel name."),
          brightness: z
            .number()
            .min(0)
            .max(1)
            .describe("Brightness multiplier in [0, 1]. 1 = full, 0 = black."),
        },
        annotations: {
          readOnlyHint: false,
          destructiveHint: false,
          idempotentHint: true,
          openWorldHint: false,
        },
      },
      async ({ name, brightness }) => {
        const panel = await panelByName(name);
        if (!panel) return err(`No panel named '${name}'. Try list_panels.`);
        await supabase
          .from("panels")
          .update({ brightness, last_updated: new Date().toISOString() })
          .eq("id", panel.id)
          .throwOnError();
        return ok({ name, brightness });
      },
    );

    server.registerTool(
      "set_timezone",
      {
        title: "Set a panel's time zone",
        description:
          "Set where a panel lives: an IANA zone like 'America/Los_Angeles'. Clock-type modes (clock, pong, tetris, aquarium, city) show this local time unless the mode sets its own zone. null clears it (the device's own clock).",
        inputSchema: {
          name: z.string().min(1).describe("Panel name."),
          timezone: z.string().min(1).nullable().describe("IANA zone, or null to clear."),
        },
        annotations: {
          readOnlyHint: false,
          destructiveHint: false,
          idempotentHint: true,
          openWorldHint: false,
        },
      },
      async ({ name, timezone }) => {
        const panel = await panelByName(name);
        if (!panel) return err(`No panel named '${name}'. Try list_panels.`);
        if (timezone) {
          try {
            new Intl.DateTimeFormat("en-US", { timeZone: timezone });
          } catch {
            return err(`'${timezone}' isn't an IANA time zone (try e.g. 'Europe/Berlin').`);
          }
        }
        await supabase
          .from("panels")
          .update({ timezone, last_updated: new Date().toISOString() })
          .eq("id", panel.id)
          .throwOnError();
        return ok({ name, timezone });
      },
    );

    server.registerTool(
      "clear_messages",
      {
        title: "Clear the text queue",
        description:
          "Delete every queued text entry on the panel. Doesn't change mode. Returns the count of removed entries.",
        inputSchema: {
          name: z.string().min(1).describe("Panel name."),
        },
        annotations: {
          readOnlyHint: false,
          destructiveHint: true,
          idempotentHint: true,
          openWorldHint: false,
        },
      },
      async ({ name }) => {
        const panel = await panelByName(name);
        if (!panel) return err(`No panel named '${name}'. Try list_panels.`);
        const { data: deleted, error } = await supabase
          .from("entries")
          .delete()
          .eq("panel_id", panel.id)
          .select("id")
          .throwOnError();
        if (error) throw error;
        await touchPanel(panel.id);
        return ok({ name, deleted: deleted?.length ?? 0 });
      },
    );

    server.registerTool(
      "delete_message",
      {
        title: "Delete one queued message",
        description:
          "Remove a single text entry by its UUID (from list_messages or get_panel). No-op if no entry matches that id on this panel.",
        inputSchema: {
          name: z.string().min(1).describe("Panel name."),
          entry_id: z.string().uuid().describe("Entry UUID."),
        },
        annotations: {
          readOnlyHint: false,
          destructiveHint: true,
          idempotentHint: true,
          openWorldHint: false,
        },
      },
      async ({ name, entry_id }) => {
        const panel = await panelByName(name);
        if (!panel) return err(`No panel named '${name}'. Try list_panels.`);
        const { data: deleted, error } = await supabase
          .from("entries")
          .delete()
          .eq("id", entry_id)
          .eq("panel_id", panel.id)
          .select("id")
          .throwOnError();
        if (error) throw error;
        await touchPanel(panel.id);
        return ok({ name, deleted: deleted?.length ?? 0 });
      },
    );

    server.registerTool(
      "reorder_messages",
      {
        title: "Reorder the text queue",
        description:
          "Replace the queue order with the given list of entry UUIDs. The list must contain every existing entry id for the panel exactly once — otherwise this errors without changing anything.",
        inputSchema: {
          name: z.string().min(1).describe("Panel name."),
          ordered_entry_ids: z
            .array(z.string().uuid())
            .min(1)
            .describe(
              "Entry UUIDs in the desired display order. Index 0 renders first.",
            ),
        },
        annotations: {
          readOnlyHint: false,
          destructiveHint: false,
          idempotentHint: true,
          openWorldHint: false,
        },
      },
      async ({ name, ordered_entry_ids }) => {
        const panel = await panelByName(name);
        if (!panel) return err(`No panel named '${name}'. Try list_panels.`);

        const { data: existing, error: listErr } = await supabase
          .from("entries")
          .select("id")
          .eq("panel_id", panel.id)
          .throwOnError();
        if (listErr) throw listErr;
        const existingIds = (existing ?? []).map((e) => e.id);
        const givenSet = new Set(ordered_entry_ids);
        if (
          existingIds.length !== givenSet.size ||
          existingIds.some((id) => !givenSet.has(id))
        ) {
          return err(
            `ordered_entry_ids must be a permutation of the panel's current entry ids. Have ${existingIds.length}, got ${givenSet.size}.`,
          );
        }

        await Promise.all(
          ordered_entry_ids.map((id, order) =>
            supabase
              .from("entries")
              .update({ order })
              .eq("id", id)
              .eq("panel_id", panel.id)
              .throwOnError(),
          ),
        );
        await touchPanel(panel.id);
        return ok({ name, ordered_entry_ids });
      },
    );

    /* ── live layers (Realtime Broadcast; nothing is persisted) ── */

    server.registerTool(
      "react",
      {
        title: "Play a reaction on a panel",
        description:
          "Play a short (2-5 s) animation over whatever a panel is showing, then get out of the way: hearts, confetti, fireworks, sparkle, smile, ripple, ping (a pulsing glowing border), or toast (a text banner only). Optional `text` adds a banner message (max 40 printable ASCII chars; long text scrolls). Use name='all' for every panel. Ephemeral: nothing is saved and the panel's mode is untouched; offline or switched-off panels simply miss it.",
        inputSchema: {
          name: z.string().min(1).describe("Panel name, or 'all' for every panel."),
          kind: z.enum(OVERLAY_KINDS).describe("Which animation."),
          text: z
            .string()
            .max(40)
            .optional()
            .describe("Optional banner message (required for kind='toast')."),
          color: z
            .object({
              r: z.number().int().min(0).max(255),
              g: z.number().int().min(0).max(255),
              b: z.number().int().min(0).max(255),
            })
            .optional()
            .describe("Optional tint; each kind has a default palette."),
        },
        annotations: {
          readOnlyHint: false,
          destructiveHint: false,
          idempotentHint: false,
          openWorldHint: false,
        },
      },
      async ({ name, kind, text, color }) => {
        if (kind === "toast" && !text?.trim()) return err("kind='toast' needs `text`.");
        const targets = await panelTargets(name);
        if (targets.length === 0) return err(`No panel named '${name}'. Try list_panels.`);
        const payload = { kind, seed: randomSeed(), ...(text ? { text } : {}), ...(color ? { color } : {}) };
        await broadcast(
          targets.map((t) => t.id),
          "overlay",
          [payload],
        );
        return ok(liveResult(targets, { kind, text }));
      },
    );

    server.registerTool(
      "notify",
      {
        title: "Signal a status on a panel",
        description:
          "Light a panel up as an ambient status signal: a glowing border that pulses three times (~5 s) in a status color, with an optional short banner. status: attention (amber — e.g. a Claude session is waiting for approval), done (green — a long task finished), error (red), info (blue). Designed for agent hooks such as Claude Code's Notification/Stop hooks. Ephemeral, like `react`.",
        inputSchema: {
          name: z.string().min(1).describe("Panel name, or 'all'."),
          status: z.enum(["attention", "done", "error", "info"]),
          text: z.string().max(40).optional().describe("Optional banner, e.g. 'build done'."),
        },
        annotations: {
          readOnlyHint: false,
          destructiveHint: false,
          idempotentHint: false,
          openWorldHint: false,
        },
      },
      async ({ name, status, text }) => {
        const targets = await panelTargets(name);
        if (targets.length === 0) return err(`No panel named '${name}'. Try list_panels.`);
        await broadcast(
          targets.map((t) => t.id),
          "overlay",
          [{ kind: "ping", color: NOTIFY_COLORS[status], seed: randomSeed(), ...(text ? { text } : {}) }],
        );
        return ok(liveResult(targets, { status, text }));
      },
    );

    server.registerTool(
      "doodle",
      {
        title: "Draw live on a panel",
        description:
          "Draw strokes live over whatever a panel is showing (the scene dims underneath). The drawing holds for 30 s, then fades out; nothing is saved (use paint_pixels for a permanent picture). Coordinates are 0-63, origin top-left. Each stroke is a polyline. Pass clear=true to wipe the previous doodle first.",
        inputSchema: {
          name: z.string().min(1).describe("Panel name, or 'all'."),
          strokes: z
            .array(
              z.object({
                points: z
                  .array(z.tuple([z.number().int().min(0).max(63), z.number().int().min(0).max(63)]))
                  .min(1)
                  .max(256)
                  .describe("Polyline vertices [x, y]."),
                color: z
                  .object({
                    r: z.number().int().min(0).max(255),
                    g: z.number().int().min(0).max(255),
                    b: z.number().int().min(0).max(255),
                  })
                  .optional()
                  .describe("Ink; default LED orange."),
                width: z.number().int().min(1).max(3).optional().describe("Brush size in pixels (default 1)."),
              }),
            )
            .max(DOODLE_MAX_STROKES)
            .describe(
              `At most ${DOODLE_MAX_STROKES} strokes, and at most ${DOODLE_MAX_MESSAGES} strokes × panels per call (each stroke is one Realtime message per panel). Prefer fewer, longer polylines.`,
            ),
          clear: z.boolean().optional().describe("Wipe the existing doodle first."),
        },
        annotations: {
          readOnlyHint: false,
          destructiveHint: false,
          idempotentHint: false,
          openWorldHint: false,
        },
      },
      async ({ name, strokes, clear }) => {
        if (strokes.length === 0 && !clear) return err("Pass at least one stroke, or clear=true.");
        const targets = await panelTargets(name);
        if (targets.length === 0) return err(`No panel named '${name}'. Try list_panels.`);
        const messages = Math.max(1, strokes.length) * targets.length;
        if (messages > DOODLE_MAX_MESSAGES)
          return err(
            `That's ${messages} Realtime messages (${strokes.length} strokes × ${targets.length} panels); the limit is ${DOODLE_MAX_MESSAGES} per call so none get throttled. Use fewer, longer strokes or target one panel.`,
          );
        let seq = Math.floor(Math.random() * 1e6);
        const payloads: unknown[] = strokes.map((st, i) => ({
          seq: ++seq,
          c: st.color ? [st.color.r, st.color.g, st.color.b] : [255, 138, 44],
          w: st.width ?? 1,
          p: st.points.flat(),
          clear: !!clear && i === 0,
        }));
        if (payloads.length === 0) payloads.push({ seq: ++seq, c: [0, 0, 0], w: 1, p: [], clear: true });
        await broadcast(
          targets.map((t) => t.id),
          "doodle",
          payloads,
        );
        return ok(liveResult(targets, { strokes: strokes.length, cleared: !!clear, fades_after_s: 30 }));
      },
    );
  },
  {
    serverInfo: { name: "led-fleet", version: "1.0.0" },
    instructions: [
      "MCP server for ziyad's LED matrix fleet (64×64 RGB panels, each driven by a Raspberry Pi).",
      "",
      "Each panel renders one mode at a time: text (scrolling messages queued via send_message), clock, pong (pong clock), tetris (tetris clock), sky (moon/sun/terminator), shapes (rotating 3D wireframes), plasma / warp / fire / rain / starfield / lava / fx / fireworks / aquarium / city (ambient procedural scenes; aquarium and city follow the time of day), life / physarum / rd / fluid / sand / swarm / maze / sort (living simulations and algorithm shows), test (diagnostic patterns), or one of the bitmap modes (image/gif/paint) which can't be set via MCP.",
      "",
      "Conventions:",
      "- Address panels by `name` (e.g. 'floater', 'office'). Always call list_panels first to discover names.",
      "- send_message is text-mode only; if a panel is in another mode, call set_mode mode='text' first.",
      "- 'online' means the driver pinged within the last ~90 s (heartbeat is 30 s).",
      "- Colors are { r, g, b } in 0-255. Default LED-orange is (255, 138, 44).",
      "- Live layers: react (hearts/confetti/fireworks/sparkle/smile/ripple/ping/toast), notify (status ping: attention/done/error/info) and doodle (live strokes) play OVER the current scene for a few seconds and are never saved; they don't change the mode. Use name='all' to reach every panel. Prefer these over set_mode for quick, momentary signals.",
    ].join("\n"),
  },
  {
    basePath: "",
    streamableHttpEndpoint: "/mcp",
    disableSse: true,
    verboseLogs: false,
  },
);

export { handler as POST };

export async function GET(): Promise<Response> {
  const html = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<title>led-fleet · MCP</title>
<style>
  :root { color-scheme: dark; }
  html, body { margin: 0; background: #0b0b0e; color: #e5e5e5; font: 14px/1.55 ui-monospace, "JetBrains Mono", Menlo, Consolas, monospace; }
  main { max-width: 60ch; margin: 8vh auto; padding: 0 1.5rem; }
  h1 { font-size: 1.05rem; letter-spacing: .25em; text-transform: uppercase; color: #ff8a2c; margin: 0 0 1.5rem; }
  h2 { font-size: .8rem; letter-spacing: .25em; text-transform: uppercase; color: #ff8a2c; margin: 2rem 0 .5rem; }
  code, pre { background: #15151a; border: 1px solid #2a2a30; padding: .1em .35em; border-radius: 2px; }
  pre { padding: .75rem 1rem; overflow-x: auto; }
  ul { padding-left: 1.25rem; } li { margin: .15rem 0; }
  a { color: #ff8a2c; }
  .muted { color: #8a8a92; }
</style>
</head>
<body>
<main>
  <h1>led-fleet · model context protocol</h1>
  <p class="muted">Streamable-HTTP MCP server. Speak JSON-RPC at <code>POST /mcp</code>.</p>

  <h2>Tools</h2>
  <ul>
    <li><code>list_panels</code> — list every panel with state</li>
    <li><code>get_panel</code> — full state of one panel</li>
    <li><code>list_messages</code> — text queue for a panel</li>
    <li><code>list_modes</code> — modes + config schemas</li>
    <li><code>send_message</code> — append text (panel must be in text mode)</li>
    <li><code>set_mode</code> — text/clock/pong/tetris/sky/life/shapes/plasma/warp/fire/rain/starfield/lava/fx/fireworks/aquarium/city/physarum/rd/fluid/sand/swarm/maze/sort/test</li>
    <li><code>paint_pixels</code> — set 64×64 pixel art via sparse (x,y,r,g,b) list</li>
    <li><code>set_paused</code> — freeze/resume render loop</li>
    <li><code>set_off</code> — power-toggle: render fully black, mode + queue preserved</li>
    <li><code>set_brightness</code> — global 0–1 brightness multiplier</li>
    <li><code>set_timezone</code> — where the panel lives (clock modes use it)</li>
    <li><code>clear_messages</code> — wipe text queue</li>
    <li><code>delete_message</code> — remove one entry</li>
    <li><code>reorder_messages</code> — reshuffle the queue</li>
    <li><code>react</code> — play a reaction (hearts, confetti, fireworks, ping, text banner…) over the scene</li>
    <li><code>notify</code> — status ping (attention / done / error / info), e.g. from agent hooks</li>
    <li><code>doodle</code> — draw strokes live over the scene; fades after 30 s</li>
  </ul>

  <h2>Example client config</h2>
<pre>{
  "mcpServers": {
    "led-fleet": {
      "type": "http",
      "url": "https://led.ziyadedher.com/mcp"
    }
  }
}</pre>
</main>
</body>
</html>`;
  return new Response(html, {
    headers: { "content-type": "text/html; charset=utf-8" },
  });
}
