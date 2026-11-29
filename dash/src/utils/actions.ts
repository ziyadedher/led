import { createClient } from "@supabase/supabase-js";
import { useEffect, useId, useRef, useState } from "react";
import useSWR, { mutate as globalMutate, useSWRConfig } from "swr";

import { Database } from "@/types/supabase";
import { rememberModeConfig } from "@/utils/modeConfigCache";

type PanelRow = Database["public"]["Tables"]["panels"]["Row"];

/**
 * The light panel index the whole dash subscribes to. Deliberately
 * EXCLUDES `mode_config` (image/gif/paint rows carry multi-MB bitmaps)
 * and `flash`: the index is refetched on polls, focus and realtime
 * changes, so it must stay a few hundred bytes per panel. The active
 * panel's config is fetched separately and only when it moved (see
 * `panels.config`).
 */
export type PanelIndexRow = Omit<
  PanelRow,
  "mode_config" | "flash" | "created_at" | "timezone"
> & {
  /** Present once migration 20261128000001 is applied. */
  config_updated_at?: string | null;
  /** Present once migration 20261130000001 is applied. */
  timezone?: string | null;
};
const PANEL_INDEX_COLUMNS =
  "id,name,description,mode,is_paused,is_off,brightness,scroll,last_seen,last_updated,driver_version";

/**
 * Cached config of ONE panel plus the `last_updated` it is known-true
 * for, the `mode` it belongs to, and (once migration 20261128000001 is
 * applied) the row's `config_updated_at`. `cfgAt` is what lets a
 * foreign brightness/pause/entry write — which moves `last_updated`
 * but not the config — skip re-downloading a multi-MB mode_config.
 */
export type PanelConfigCache = {
  config: PanelRow["mode_config"];
  at: string;
  mode?: string;
  cfgAt?: string | null;
};
const configKey = (panelId: string) => `/panel-config/${panelId}`;

/**
 * Columns from migrations that may not be applied yet
 * (`config_updated_at`: 20261128000001, `timezone`: 20261130000001).
 * Selecting a missing one fails with PostgREST 400 / Postgres 42703; we
 * drop it and retry, and re-check after a while so applying the
 * migration takes effect without a reload.
 */
const OPTIONAL_COLUMNS = ["config_updated_at", "timezone"] as const;
const missingSince = new Map<string, number>();
const OPTIONAL_RECHECK_MS = 10 * 60_000;
const missingColumn = (err: unknown): string | null => {
  const e = err as { code?: unknown; message?: unknown } | null;
  const msg = typeof e?.message === "string" ? e.message : "";
  const named = OPTIONAL_COLUMNS.find((c) => msg.includes(c));
  if (named) return named;
  return e?.code === "42703" ? "?" : null;
};

async function withConfigStamp<T>(run: (extraColumns: string) => Promise<T>): Promise<T> {
  const now = Date.now();
  const cols = OPTIONAL_COLUMNS.filter((c) => {
    const at = missingSince.get(c);
    return at === undefined || now - at > OPTIONAL_RECHECK_MS;
  }) as string[];
  for (;;) {
    try {
      const result = await run(cols.map((c) => `,${c}`).join(""));
      for (const c of cols) missingSince.delete(c);
      return result;
    } catch (err) {
      const col = missingColumn(err);
      if (!col || cols.length === 0) throw err;
      // An unnamed 42703: drop the newest optional column first.
      const drop = col === "?" ? cols[cols.length - 1] : col;
      if (!cols.includes(drop)) throw err;
      missingSince.set(drop, Date.now());
      cols.splice(cols.indexOf(drop), 1);
    }
  }
}

const ts = (iso: string | null | undefined) => {
  const t = iso ? Date.parse(iso) : NaN;
  return Number.isNaN(t) ? 0 : t;
};

type TextEntryOptions = {
  color:
    | { Rgb: { r: number; g: number; b: number } }
    | { Rainbow: { is_per_letter: boolean; speed: number } };
  marquee: { speed: number };
};

export type TextEntry = {
  text: string;
  options: TextEntryOptions;
};

export type TextEntryItem = Omit<
  Database["public"]["Tables"]["entries"]["Row"],
  "data"
> & { data: TextEntry };

const SUPABASE_URL = process.env.NEXT_PUBLIC_SUPABASE_URL;
const SUPABASE_ANON_KEY = process.env.NEXT_PUBLIC_SUPABASE_ANON_KEY;
if (!SUPABASE_URL || !SUPABASE_ANON_KEY) {
  throw new Error(
    "Missing NEXT_PUBLIC_SUPABASE_URL / NEXT_PUBLIC_SUPABASE_ANON_KEY — set them in dash/.env.local",
  );
}

const supabase = createClient<Database>(SUPABASE_URL, SUPABASE_ANON_KEY);

/**
 * The shared client, for Realtime Broadcast (reactions / doodles in
 * `utils/live.ts`). Broadcast never touches Postgres, so it doesn't
 * belong behind the table actions below.
 */
export const realtimeClient = supabase;
export const SUPABASE_REST = { url: SUPABASE_URL, anonKey: SUPABASE_ANON_KEY };

// Only the one column: the full row can be megabytes of mode_config.
const getPanelScroll = async (id: string) => {
  const { data } = await supabase
    .from("panels")
    .select("scroll")
    .eq("id", id)
    .maybeSingle()
    .throwOnError();
  if (data === null) {
    throw new Error(`panel ${id} not found`);
  }
  return data;
};

// A row's `data` JSON is untyped at the DB boundary. Narrow it to the
// shape composers rely on, dropping rows that don't match so one bad
// row can't crash the whole queue render.
const isTextEntry = (data: unknown): data is TextEntry => {
  if (typeof data !== "object" || data === null) return false;
  const d = data as Record<string, unknown>;
  return typeof d.text === "string" && typeof d.options === "object" && d.options !== null;
};

const getEntries = async (panel_id: string): Promise<TextEntryItem[]> => {
  const { data } = await supabase
    .from("entries")
    .select("*")
    .eq("panel_id", panel_id)
    .order("order", { ascending: true })
    .throwOnError();
  return (data ?? []).filter((row) => isTextEntry(row.data)) as TextEntryItem[];
};

type EntriesCache = { entries: TextEntryItem[] };
const entriesKey = (panelId: string) => `/entries/${panelId}`;

const updatePanelLastUpdated = async (panelId: string) => {
  const last_updated = new Date().toISOString();
  // Patch the local index + config stamp first so the realtime echo of
  // this bump reads as "already known" and triggers no refetch.
  touchLocal(panelId, { last_updated });
  await supabase
    .from("panels")
    .update({ last_updated })
    .eq("id", panelId)
    .throwOnError();
};

/**
 * Splice a small patch into the cached index row for `panelId` and, if
 * it moves `last_updated` without changing the config, advance the
 * cached config's `at` stamp to match. Otherwise the config hook would
 * see the index as "newer" and re-download the (possibly multi-MB)
 * mode_config after a brightness tweak.
 */
function touchLocal(panelId: string, patch: Partial<PanelIndexRow>) {
  void globalMutate(
    "/panels",
    (cur?: PanelIndexRow[]) =>
      cur ? cur.map((p) => (p.id === panelId ? { ...p, ...patch } : p)) : cur,
    { revalidate: false },
  );
  if (patch.last_updated) bumpConfigStamp(panelId, patch.last_updated);
}

function bumpConfigStamp(panelId: string, at: string) {
  void globalMutate(
    configKey(panelId),
    (cur?: PanelConfigCache) =>
      cur && ts(cur.at) < ts(at) ? { ...cur, at } : cur,
    { revalidate: false },
  );
}

// Realtime pushes invalidations to SWR, so polling is only a fallback
// for a missed websocket message. When the channel is live we poll
// rarely (60s backstop); when it's connecting/down we poll tighter
// (15s) to recover quickly. `realtimeLive` is updated by
// `useRealtimeRevalidation`; the page re-renders on status change so
// the factory re-reads the interval.
let realtimeLive = false;
const LIVE_REFRESH_INTERVAL = 60_000;
const FALLBACK_REFRESH_INTERVAL = 15_000;

const useSWRFactory = <Result>(
  key: string | null,
  func: () => Promise<Result>,
  { refreshInterval }: { refreshInterval?: number } = {},
) =>
  useSWR(key, func, {
    refreshInterval:
      refreshInterval ??
      (realtimeLive ? LIVE_REFRESH_INTERVAL : FALLBACK_REFRESH_INTERVAL),
  });

export type RealtimeStatus = "connecting" | "live" | "down";

/**
 * Subscribe to Postgres changes on the `panels` and `entries` tables
 * and trigger SWR revalidation for the affected keys. Mount once at
 * the page root. Returns the current channel status — useful for a
 * "live" indicator.
 */
export const useRealtimeRevalidation = (): RealtimeStatus => {
  const { mutate } = useSWRConfig();
  const [status, setStatus] = useState<RealtimeStatus>("connecting");
  // Unique per mount so a StrictMode double-invoke (or two consumers)
  // can't have the second subscribe race the first's removeChannel
  // onto the same channel name.
  const channelId = useId();

  useEffect(() => {
    realtimeLive = false;
    let wasDown = false;
    const channel = supabase
      .channel(`led-dash-realtime-${channelId}`)
      .on(
        "postgres_changes",
        { event: "*", schema: "public", table: "panels" },
        (payload) => {
          // Driver heartbeats rewrite `last_seen` every 30s per panel.
          // A full `/panels` refetch pulls every row's `mode_config`
          // (megabytes for gif/image panels), so for an UPDATE that
          // didn't move `last_updated` just splice the small columns
          // into the cache. Realtime still ships those: oversized rows
          // only drop fields over 64 bytes.
          if (payload.eventType === "UPDATE") {
            const row = payload.new as Partial<PanelRow>;
            let heartbeatOnly = false;
            void mutate(
              "/panels",
              (cur?: PanelIndexRow[]) => {
                const prev = cur?.find((p) => p.id === row.id);
                // Compare as instants, not strings: our optimistic
                // stamps are `toISOString()` ("…Z") while Postgres
                // echoes "…+00:00", so a string compare misread every
                // echo of our own write as a foreign change.
                if (
                  !prev ||
                  !row.last_updated ||
                  ts(prev.last_updated) !== ts(row.last_updated)
                ) {
                  return cur;
                }
                heartbeatOnly = true;
                return cur!.map((p) =>
                  p.id === row.id
                    ? {
                        ...p,
                        last_seen: row.last_seen ?? p.last_seen,
                        driver_version: row.driver_version ?? p.driver_version,
                      }
                    : p,
                );
              },
              { revalidate: false },
            ).then(() => {
              if (!heartbeatOnly) {
                mutate("/panels");
                if (row.id) mutate(`/entries/scroll/${row.id}`);
              }
            });
            return;
          }
          mutate("/panels");
          const id =
            (payload.new as { id?: string })?.id ??
            (payload.old as { id?: string })?.id;
          if (id) {
            mutate(`/entries/scroll/${id}`);
            // A cascade-deleted panel takes its entries with it; drop
            // the stale per-panel entries cache too.
            if (payload.eventType === "DELETE") mutate(entriesKey(id));
          }
        },
      )
      .on(
        "postgres_changes",
        { event: "*", schema: "public", table: "entries" },
        (payload) => {
          const panelId =
            (payload.new as { panel_id?: string })?.panel_id ??
            (payload.old as { panel_id?: string })?.panel_id;
          if (panelId) {
            mutate(`/entries/${panelId}`);
          } else {
            // DELETE events only carry the primary key under the default
            // replica identity (and RLS strips the rest even with
            // REPLICA IDENTITY FULL), so we can't tell which panel's
            // queue changed — invalidate every entries cache rather
            // than silently going stale until the 60s backstop poll.
            void mutate(
              (key) =>
                typeof key === "string" &&
                key.startsWith("/entries/") &&
                !key.startsWith("/entries/scroll/"),
            );
          }
        },
      )
      .subscribe((s) => {
        if (s === "SUBSCRIBED") {
          // Catch up on anything missed while the socket was down
          // (phones drop it whenever the tab is backgrounded). Only the
          // LIGHT keys: the index and the queues. The config hook
          // re-pulls a bitmap only if the index says it moved.
          if (wasDown) {
            void mutate("/panels");
            void mutate(
              (key) => typeof key === "string" && key.startsWith("/entries/"),
            );
          }
          wasDown = false;
          realtimeLive = true;
          setStatus("live");
        } else if (s === "CLOSED" || s === "CHANNEL_ERROR" || s === "TIMED_OUT") {
          wasDown = true;
          realtimeLive = false;
          setStatus("down");
        } else {
          realtimeLive = false;
          setStatus("connecting");
        }
      });

    return () => {
      realtimeLive = false;
      void supabase.removeChannel(channel);
    };
  }, [mutate, channelId]);

  return status;
};

export type PanelMode =
  | "text"
  | "clock"
  | "life"
  | "image"
  | "paint"
  | "gif"
  | "shapes"
  | "plasma"
  | "fire"
  | "rain"
  | "starfield"
  | "lava"
  | "warp"
  | "fx"
  | "sky"
  | "pong"
  | "physarum"
  | "rd"
  | "fluid"
  | "sand"
  | "swarm"
  | "tetris"
  | "fireworks"
  | "aquarium"
  | "city"
  | "maze"
  | "sort"
  | "test";

/**
 * Optimistically patch one panel row in the `/panels` SWR cache while
 * the write round-trips, rolling back if it throws. This gives the
 * transport buttons / mode tiles / brightness fader the same instant
 * feel the entries pipeline already has — without it, a tap only takes
 * effect after the write AND a revalidation (up to 15s when the
 * realtime channel is down), which reads as a dead button.
 *
 * Mutations are serialized through a module-level chain: SWR's
 * overlapping-mutation semantics make the first mutation skip its
 * cache commit and let the second commit from a snapshot that
 * predates the first's patch — i.e. quick pause-then-off taps would
 * drop the pause from the cache until the realtime echo. One write at
 * a time sidesteps that class entirely (these are sub-second row
 * UPDATEs; queueing is imperceptible).
 */
let panelWriteChain: Promise<unknown> = Promise.resolve();

const patchPanelOptimistic = (
  panelId: string,
  patch: Partial<PanelIndexRow>,
  write: () => Promise<void>,
): Promise<void> => {
  // Leave an unpopulated cache alone — committing a fabricated []
  // would render "no panels registered" until the next revalidation.
  const apply = (cur?: PanelIndexRow[]) =>
    cur ? cur.map((p) => (p.id === panelId ? { ...p, ...patch } : p)) : cur;
  // A patch that moves last_updated must also advance the config
  // stamp, or the config hook would re-download mode_config.
  if (patch.last_updated) bumpConfigStamp(panelId, patch.last_updated);
  const run = async () => {
    await globalMutate(
      "/panels",
      async (cur?: PanelIndexRow[]) => {
        await write();
        return apply(cur);
      },
      {
        // Patch the DISPLAYED data, not the committed snapshot — the
        // displayed value carries any still-pending optimistic state.
        optimisticData: (cur?: PanelIndexRow[], displayed?: PanelIndexRow[]) =>
          apply(displayed ?? cur) ?? [],
        rollbackOnError: true,
        // The realtime echo revalidates with the authoritative row.
        revalidate: false,
      },
    );
  };
  const result = panelWriteChain.then(run, run);
  // The chain itself must never reject, or one failed write would
  // poison every later mutation.
  panelWriteChain = result.catch(() => {});
  return result;
};

export const panels = {
  get: {
    call: async () =>
      withConfigStamp(async (extra) => {
        const { data } = await supabase
          .from("panels")
          .select(`${PANEL_INDEX_COLUMNS}${extra}`)
          .order("name", { ascending: true })
          .throwOnError();
        if (data === null) throw new Error("panel index unavailable");
        return data as unknown as PanelIndexRow[];
      }),
    useSWR: () => useSWRFactory("/panels", panels.get.call),
  },

  /**
   * mode_config of ONE panel (the selected one), downloaded only when
   * the light index says that panel's config moved past what we hold.
   * Never polled and never refetched on focus/reconnect: the multi-MB
   * bitmap columns are exactly what the egress fixes keep off the wire.
   *
   * "Moved" means `config_updated_at` (or `mode`) changed; without that
   * column, any newer `last_updated` counts. Each new index stamp
   * triggers at most ONE refetch — failures are left to SWR's
   * exponential error retry, never re-fired in a loop.
   *
   * `ready` is true once a config for the panel's CURRENT mode is held;
   * it stays true while a newer config is being pulled, so a mounted
   * editor keeps its local state (crop, undo, mid-drag) through a
   * foreign write. `fresh` additionally means nothing newer is pending.
   */
  config: {
    call: async (panelId: string): Promise<PanelConfigCache> =>
      withConfigStamp(async (extra) => {
        const { data } = await supabase
          .from("panels")
          .select(`mode,mode_config,last_updated${extra}`)
          .eq("id", panelId)
          .maybeSingle()
          .throwOnError();
        if (data === null) throw new Error(`panel ${panelId} not found`);
        const row = data as unknown as {
          mode: string;
          mode_config: PanelRow["mode_config"];
          last_updated: string;
          config_updated_at?: string | null;
        };
        return {
          config: row.mode_config,
          at: row.last_updated,
          mode: row.mode,
          cfgAt: row.config_updated_at ?? null,
        };
      }),
    useSWR: (panelId: string, index: PanelIndexRow | undefined) => {
      const swr = useSWR(
        panelId ? configKey(panelId) : null,
        () => panels.config.call(panelId),
        {
          refreshInterval: 0,
          revalidateOnFocus: false,
          revalidateOnReconnect: false,
          revalidateIfStale: false,
          dedupingInterval: 2_000,
        },
      );
      const { data, mutate } = swr;
      const idxAt = index?.last_updated;
      const idxCfg = index?.config_updated_at ?? null;
      const idxMode = index?.mode;
      const newer = data != null && idxAt != null && ts(idxAt) > ts(data.at);
      const modeMoved = data?.mode != null && idxMode != null && data.mode !== idxMode;
      const configMoved =
        newer &&
        (idxCfg == null || data.cfgAt == null || idxCfg !== data.cfgAt || modeMoved);

      // Refetch once per new index stamp.
      const requested = useRef<string | null>(null);
      useEffect(() => {
        if (!configMoved || !idxAt) return;
        const stamp = `${panelId}@${idxAt}`;
        if (requested.current === stamp) return;
        requested.current = stamp;
        void mutate();
      }, [configMoved, idxAt, panelId, mutate]);

      // Adopt index stamps that don't change the config, so later
      // comparisons start from the newest known row.
      useEffect(() => {
        if (!data || !idxAt || idxCfg == null) return;
        if (newer && !configMoved) {
          // A small-column write (brightness, pause, entries…).
          void mutate({ ...data, at: idxAt }, { revalidate: false });
        } else if (ts(idxAt) === ts(data.at) && data.cfgAt !== idxCfg && !modeMoved) {
          // The echo of our own config write: same row version.
          void mutate({ ...data, cfgAt: idxCfg }, { revalidate: false });
        }
      }, [data, idxAt, idxCfg, newer, configMoved, modeMoved, mutate]);

      return {
        data,
        error: swr.error as unknown,
        isLoading: swr.isLoading,
        ready: data != null && !modeMoved,
        fresh: data != null && !configMoved && !modeMoved,
      };
    },
  },

  setMode: {
    call: async (
      panelId: string,
      mode: PanelMode,
      modeConfig: Record<string, unknown>,
    ) => {
      const last_updated = new Date().toISOString();
      // Write-through cache of the last config actually written per
      // panel:mode, so ModeSwitcher restores the freshest value (the
      // SWR snapshot lags by debounce + RTT + echo). Stamped with the
      // same timestamp the row gets, so the cache's newest-wins
      // arbitration agrees with last_updated.
      rememberModeConfig(panelId, mode, modeConfig, Date.parse(last_updated));
      // Optimistic config: the editor and preview flip instantly, and
      // the stamp matches the index patch below so the realtime echo of
      // our own write never triggers a config re-download.
      void globalMutate(
        configKey(panelId),
        (cur?: PanelConfigCache) =>
          ({
            config: modeConfig as PanelRow["mode_config"],
            at: last_updated,
            mode,
            // Unknown until the echo; the hook adopts it then.
            cfgAt: cur?.cfgAt ?? null,
          }) satisfies PanelConfigCache,
        { revalidate: false },
      );
      try {
        await patchPanelOptimistic(panelId, { mode, last_updated }, async () => {
          await supabase
            .from("panels")
            .update({
              mode,
              mode_config:
                modeConfig as Database["public"]["Tables"]["panels"]["Update"]["mode_config"],
              last_updated,
            })
            .eq("id", panelId)
            .throwOnError();
        });
      } catch (err) {
        // The index rolled back; re-pull the authoritative config (rare
        // path: a failed write) so the editor doesn't show a phantom.
        void globalMutate(configKey(panelId));
        throw err;
      }
    },
  },

  /**
   * Update ONLY mode_config — and only while the panel is still in
   * `mode`. Used by the debounced composer-config path: a late flush
   * after the user has already switched modes becomes a silent no-op
   * (zero-row UPDATE) instead of yanking the panel back to the old
   * mode, which is exactly what `setMode` from a stale closure did.
   */
  setModeConfig: {
    call: async (
      panelId: string,
      mode: PanelMode,
      modeConfig: Record<string, unknown>,
    ) => {
      const last_updated = new Date().toISOString();
      rememberModeConfig(panelId, mode, modeConfig, Date.parse(last_updated));
      await supabase
        .from("panels")
        .update({
          mode_config:
            modeConfig as Database["public"]["Tables"]["panels"]["Update"]["mode_config"],
          last_updated,
        })
        .eq("id", panelId)
        .eq("mode", mode)
        .throwOnError();
      // Patch the caches only after the guarded write succeeds — we
      // can't know client-side whether the mode guard matched. An
      // unpopulated cache is left alone (don't fabricate a fleet).
      let matched = false;
      await globalMutate(
        "/panels",
        (cur?: PanelIndexRow[]) =>
          cur
            ? cur.map((p) => {
                if (p.id !== panelId || p.mode !== mode) return p;
                matched = true;
                return { ...p, last_updated };
              })
            : cur,
        { revalidate: false },
      );
      if (matched) {
        void globalMutate(
          configKey(panelId),
          (cur?: PanelConfigCache) =>
            ({
              config: modeConfig as PanelRow["mode_config"],
              at: last_updated,
              mode,
              cfgAt: cur?.cfgAt ?? null,
            }) satisfies PanelConfigCache,
          { revalidate: false },
        );
      }
    },
  },

  setPaused: {
    call: async (panelId: string, isPaused: boolean) => {
      const last_updated = new Date().toISOString();
      await patchPanelOptimistic(
        panelId,
        { is_paused: isPaused, last_updated },
        async () => {
          await supabase
            .from("panels")
            .update({ is_paused: isPaused, last_updated })
            .eq("id", panelId)
            .throwOnError();
        },
      );
    },
  },

  setOff: {
    call: async (panelId: string, isOff: boolean) => {
      const last_updated = new Date().toISOString();
      await patchPanelOptimistic(
        panelId,
        { is_off: isOff, last_updated },
        async () => {
          await supabase
            .from("panels")
            .update({ is_off: isOff, last_updated })
            .eq("id", panelId)
            .throwOnError();
        },
      );
    },
  },

  /** The panel's IANA time zone (null = the device's own clock). */
  setTimezone: {
    call: async (panelId: string, timezone: string | null) => {
      const last_updated = new Date().toISOString();
      await patchPanelOptimistic(panelId, { timezone, last_updated }, async () => {
        await supabase
          .from("panels")
          .update({ timezone, last_updated })
          .eq("id", panelId)
          .throwOnError();
      });
    },
  },

  setBrightness: {
    call: async (panelId: string, brightness: number) => {
      const clamped = Math.max(0, Math.min(1, brightness));
      const last_updated = new Date().toISOString();
      await patchPanelOptimistic(
        panelId,
        { brightness: clamped, last_updated },
        async () => {
          await supabase
            .from("panels")
            .update({ brightness: clamped, last_updated })
            .eq("id", panelId)
            .throwOnError();
        },
      );
    },
  },
};

export const entries = {
  get: {
    call: async (panelId: string) => ({
      entries: await getEntries(panelId),
    }),
    useSWR: (panelId: string) =>
      useSWRFactory(panelId ? `/entries/${panelId}` : null, () =>
        entries.get.call(panelId),
      ),
  },

  // All three mutations update the `/entries/${panelId}` SWR cache
  // optimistically and roll back on error, so callers just `await`
  // and surface a thrown error — no manual `mutate` needed. The
  // updater performs the write then returns the authoritative list.

  add: {
    call: async (panelId: string, entry: TextEntry) => {
      const key = entriesKey(panelId);
      // Client-generated id: the optimistic row carries the REAL id the
      // insert will persist, so a drag-reorder that settles while the
      // add is still in flight sends valid uuids (a fake placeholder id
      // used to fail the whole reorder against the uuid PK).
      const id = crypto.randomUUID();
      // The driver renders entries in ascending `order`; lowest order
      // shows at the top. min(existing)-1 is atomic (no row shifting)
      // and self-heals when a reorder rewrites everyone to 0..N-1.
      const optimisticRow: TextEntryItem = {
        id,
        panel_id: panelId,
        created_at: new Date().toISOString(),
        order: Number.NEGATIVE_INFINITY,
        data: entry,
      } as TextEntryItem;
      await globalMutate(
        key,
        async (current?: EntriesCache): Promise<EntriesCache> => {
          const existing = current?.entries ?? (await getEntries(panelId));
          const minOrder = existing.length
            ? Math.min(...existing.map((e) => e.order))
            : 0;
          await Promise.all([
            supabase
              .from("entries")
              .insert({ id, panel_id: panelId, data: entry, order: minOrder - 1 })
              .throwOnError(),
            updatePanelLastUpdated(panelId),
          ]);
          return { entries: await getEntries(panelId) };
        },
        {
          optimisticData: (current?: EntriesCache): EntriesCache => ({
            entries: [optimisticRow, ...(current?.entries ?? [])],
          }),
          rollbackOnError: true,
          revalidate: false,
        },
      );
    },
  },

  delete: {
    call: async (panelId: string, entryId: string) => {
      const key = entriesKey(panelId);
      await globalMutate(
        key,
        async (current?: EntriesCache): Promise<EntriesCache> => {
          await Promise.all([
            supabase
              .from("entries")
              .delete()
              .eq("id", entryId)
              .eq("panel_id", panelId)
              .throwOnError(),
            updatePanelLastUpdated(panelId),
          ]);
          const base = current?.entries ?? (await getEntries(panelId));
          return { entries: base.filter((e) => e.id !== entryId) };
        },
        {
          optimisticData: (current?: EntriesCache): EntriesCache => ({
            entries: (current?.entries ?? []).filter((e) => e.id !== entryId),
          }),
          rollbackOnError: true,
          revalidate: false,
        },
      );
    },
  },

  /**
   * Replace the order of every entry with positions derived from
   * `orderedIds`. Parallel UPDATEs — the driver re-pulls all entries
   * on `last_updated` change so a partial race self-heals next poll.
   */
  reorder: {
    call: async (panelId: string, orderedIds: string[]) => {
      const key = entriesKey(panelId);
      await globalMutate(
        key,
        async (current?: EntriesCache): Promise<EntriesCache> => {
          await Promise.all([
            ...orderedIds.map((id, order) =>
              supabase
                .from("entries")
                .update({ order })
                .eq("id", id)
                .eq("panel_id", panelId)
                .throwOnError(),
            ),
            updatePanelLastUpdated(panelId),
          ]);
          void current;
          return { entries: await getEntries(panelId) };
        },
        {
          optimisticData: (current?: EntriesCache): EntriesCache => {
            const byId = new Map((current?.entries ?? []).map((e) => [e.id, e]));
            return {
              entries: orderedIds
                .map((id, order) => {
                  const row = byId.get(id);
                  return row ? { ...row, order } : null;
                })
                .filter((e): e is TextEntryItem => e !== null),
            };
          },
          rollbackOnError: true,
          revalidate: false,
        },
      );
    },
  },

  scroll: {
    get: {
      call: async (panelId: string) => ({
        scroll: (await getPanelScroll(panelId)).scroll,
      }),
      useSWR: (panelId: string) =>
        useSWRFactory(panelId ? `/entries/scroll/${panelId}` : null, () =>
          entries.scroll.get.call(panelId),
        ),
    },
  },
};
