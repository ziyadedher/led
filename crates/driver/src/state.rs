use std::{future::Future, sync::Arc, time::Duration};

use parking_lot::RwLock;
use postgrest::Postgrest;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use crate::display::{Panel, PreparedConfig, PreparedSlot, TextEntry};
use crate::telemetry::Metrics;

const HEARTBEAT_PERIOD: Duration = Duration::from_secs(30);

// Not `Eq`: `Panel` carries an f32 brightness.
#[derive(PartialEq, Clone, Debug, Default, Deserialize, Serialize)]
pub struct State {
    /// Panel configuration.
    pub panel: Panel,
    /// List of text entries currently loaded on the display. Note that not all of them may be visible at once.
    pub entries: Vec<TextEntry>,
    /// Bumped on every write by sync. The render loop keys frame reuse
    /// on it, so anything that can change the picture must go through
    /// a new `State` (which `sync` does).
    #[serde(skip)]
    pub version: u64,
    /// Bumped only when the panel's mode or `mode_config` changes —
    /// the key for parsed-config reuse, so pause/brightness/flash
    /// toggles never re-parse a multi-MB bitmap.
    #[serde(skip)]
    pub config_generation: u64,
    /// `mode_config` pre-parsed by sync for the large-payload modes.
    #[serde(skip)]
    pub prepared: PreparedSlot,
}

#[derive(Deserialize, Serialize)]
struct TextEntryResponse {
    data: TextEntry,
}

// Wall-clock cap on a single Postgrest request during the initial
// panel-id resolve. The postgrest crate uses async reqwest with no
// timeout by default, so without this we'd hang forever on a
// transient network blip. 15s is long enough to absorb DNS slow
// starts on a freshly-up wlan0 + a slow first TLS handshake to
// Supabase.
const PANEL_ID_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const PANEL_ID_RETRY_BACKOFF: Duration = Duration::from_secs(5);

/// Resolve our panel id, retrying forever on failure. Driver renders
/// the boot frame in the meantime; once this returns the realtime
/// listener spawns + sync starts.
async fn get_panel_id(panel_name: &str, client: &Postgrest) -> String {
    loop {
        match tokio::time::timeout(
            PANEL_ID_REQUEST_TIMEOUT,
            try_get_panel_id(panel_name, client),
        )
        .await
        {
            Ok(Ok(id)) => return id,
            Ok(Err(err)) => {
                tracing::warn!(error = %err, "panel id resolve failed, retrying");
            }
            Err(_) => {
                tracing::warn!(
                    timeout_s = PANEL_ID_REQUEST_TIMEOUT.as_secs(),
                    "panel id resolve timed out, retrying"
                );
            }
        }
        tokio::time::sleep(PANEL_ID_RETRY_BACKOFF).await;
    }
}

/// Just the primary key — all the panel-id resolve needs.
#[derive(Deserialize)]
struct PanelId {
    id: String,
}

async fn try_get_panel_id(panel_name: &str, client: &Postgrest) -> anyhow::Result<String> {
    tracing::debug!("Getting panel ID for name {}...", panel_name);
    // `id` only: `*` pulled the whole (possibly multi-MB) row on every
    // driver start, right before the first sync pulls it again.
    let panels: Vec<PanelId> = serde_json::from_str(
        &client
            .from("panels")
            .select("id")
            .eq("name", panel_name)
            .execute()
            .await?
            .text()
            .await?,
    )?;

    match panels.len() {
        0 => {
            tracing::warn!("Panel not found, creating...");
            // `Default` for Panel leaves `mode = ""` (empty string), but the
            // dash and dispatch logic both expect `"text"`. Fill it explicitly
            // so freshly auto-created panels render text mode. mode_config
            // must be a JSON object too — the column is `not null` and our
            // Default for JsonValue is `Null`, which PostgREST refuses.
            let new_panel = Panel {
                name: panel_name.to_string(),
                mode: "text".to_string(),
                mode_config: serde_json::json!({}),
                ..Default::default()
            };
            let response = client
                .from("panels")
                .insert(serde_json::to_string(&new_panel)?)
                .execute()
                .await?;
            if !response.status().is_success() {
                let status = response.status();
                let text = response.text().await.unwrap_or_default();
                anyhow::bail!("panel insert returned {status}: {text}");
            }
            // Re-select by name; the insert response shape is `Prefer`-dependent.
            let _ = response.text().await;
            let panels: Vec<PanelId> = serde_json::from_str(
                &client
                    .from("panels")
                    .select("id")
                    .eq("name", panel_name)
                    .execute()
                    .await?
                    .text()
                    .await?,
            )?;
            panels
                .into_iter()
                .next()
                .map(|p| p.id)
                .ok_or_else(|| anyhow::anyhow!("freshly-created panel disappeared on read-back"))
        }
        1 => {
            tracing::debug!("Panel found with ID {}", panels[0].id);
            Ok(panels[0].id.clone())
        }
        _ => Err(anyhow::anyhow!(
            "Multiple panels found with name {}",
            panel_name
        )),
    }
}

async fn touch_last_seen(panel_id: &str, client: &Postgrest) -> anyhow::Result<()> {
    let body = serde_json::json!({ "last_seen": chrono::Utc::now().to_rfc3339() }).to_string();
    // postgrest-rs sends `Prefer: return=representation` on every
    // update, so without a narrow `select` PostgREST echoes the whole
    // row back. In gif mode that row is multi-MB, and this runs every
    // 30s: ~10 GB/day of Supabase egress for a timestamp write.
    let response = client
        .from("panels")
        .select("id")
        .eq("id", panel_id)
        .update(body)
        .execute()
        .await?;
    if !response.status().is_success() {
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        anyhow::bail!("last_seen update returned {status}: {text}");
    }
    Ok(())
}

async fn report_driver_version(panel_id: &str, client: &Postgrest) -> anyhow::Result<()> {
    tracing::info!(version = crate::DRIVER_VERSION, "Reporting driver version");
    let body = serde_json::json!({ "driver_version": crate::DRIVER_VERSION }).to_string();
    // Narrow select: see `touch_last_seen`.
    let response = client
        .from("panels")
        .select("id")
        .eq("id", panel_id)
        .update(body)
        .execute()
        .await?;
    if !response.status().is_success() {
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        anyhow::bail!("driver_version update returned {status}: {text}");
    }
    Ok(())
}

/// Cap on a small `PostgREST` request (probe, heartbeat, entries).
/// `postgrest-rs` has no timeout of its own, so a blackholed pooled
/// connection would otherwise hang a pull until TCP gives up (~15 min).
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// Cap on the full panel-row pull, which can be several MB over the
/// Zero W's 2.4 GHz wifi.
const FULL_ROW_TIMEOUT: Duration = Duration::from_secs(90);

async fn with_timeout<T>(
    limit: Duration,
    what: &str,
    fut: impl Future<Output = anyhow::Result<T>>,
) -> anyhow::Result<T> {
    tokio::time::timeout(limit, fut)
        .await
        .map_err(|_| anyhow::anyhow!("{what} timed out after {}s", limit.as_secs()))?
}

/// GET helper: execute and return the HTTP status with the body.
async fn get_text(builder: postgrest::Builder) -> anyhow::Result<(u16, String)> {
    let response = builder.execute().await?;
    let status = response.status().as_u16();
    let text = response.text().await?;
    Ok((status, text))
}

/// Every `panels` column the driver reads except the (possibly
/// multi-MB) `mode_config`. Keep in sync with [`Panel`].
const SMALL_PANEL_COLUMNS: &str =
    "id,name,scroll,is_paused,is_off,flash,last_updated,mode,brightness,timezone,config_updated_at";

/// What sync knows about the state it currently holds.
#[derive(Debug, Default, Clone)]
pub struct Held {
    pub last_updated: String,
    pub config_updated_at: Option<String>,
    /// Whether a full row (with `mode_config`) has been pulled yet.
    pub has_config: bool,
}

/// Result of a pull that found newer state.
#[derive(Debug)]
pub struct Download {
    pub panel: Panel,
    pub entries: Vec<TextEntry>,
    /// `panel.mode_config` was not fetched (it's unchanged since the
    /// held state); carry the held one forward.
    pub config_unchanged: bool,
}

/// Whether the server has the `config_updated_at` column (migration
/// 20261128000001). Unknown until the first probe.
#[derive(Debug, Default, Clone, Copy)]
pub struct ServerCaps {
    pub config_version: Option<bool>,
    /// When the column was last found missing. A negative answer is
    /// re-checked after [`CAPS_RECHECK_PERIOD`] so applying the
    /// migration after the fleet updates takes effect without a
    /// driver restart.
    pub missing_since: Option<Instant>,
}

/// How long a "column missing" answer is trusted before re-probing.
/// One extra 400 per hour is negligible next to a full-row pull.
const CAPS_RECHECK_PERIOD: Duration = Duration::from_hours(1);

impl ServerCaps {
    /// Forget a stale negative answer so the next probe asks again.
    fn expire(&mut self, now: Instant) {
        if self.config_version == Some(false)
            && self
                .missing_since
                .is_none_or(|t| now.duration_since(t) >= CAPS_RECHECK_PERIOD)
        {
            self.config_version = None;
            self.missing_since = None;
        }
    }
}

/// How a pull should fetch the panel row, given a probe result.
#[derive(Debug, PartialEq, Eq)]
pub enum PullPlan {
    /// `last_updated` didn't move — nothing to fetch.
    UpToDate,
    /// Only small columns changed — fetch everything but `mode_config`.
    SmallColumns,
    /// Fetch the full row.
    FullRow,
}

/// Decide what to fetch. `probe_config_updated_at` is `None` when the
/// server doesn't have the column (or returned null).
#[must_use]
pub fn plan_pull(
    held: &Held,
    probe_last_updated: &str,
    probe_config_updated_at: Option<&str>,
) -> PullPlan {
    if probe_last_updated == held.last_updated {
        PullPlan::UpToDate
    } else if held.has_config
        && probe_config_updated_at.is_some()
        && probe_config_updated_at == held.config_updated_at.as_deref()
    {
        PullPlan::SmallColumns
    } else {
        PullPlan::FullRow
    }
}

async fn fetch_panel(
    panel_id: &str,
    client: &Postgrest,
    columns: &str,
    limit: Duration,
) -> anyhow::Result<Panel> {
    let (status, text) = with_timeout(
        limit,
        "panel fetch",
        get_text(client.from("panels").select(columns).eq("id", panel_id)),
    )
    .await?;
    if !(200..300).contains(&status) {
        anyhow::bail!("panel fetch returned {status}: {text}");
    }
    serde_json::from_str::<Vec<Panel>>(&text)?
        .into_iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("No panel found"))
}

async fn maybe_download(
    panel_id: &str,
    held: &Held,
    client: &Postgrest,
    caps: &mut ServerCaps,
) -> anyhow::Result<Option<Download>> {
    tracing::debug!("Downloading state...");
    let now = Instant::now();

    // Cheap freshness probe first. Every heartbeat write to
    // `panels.last_seen` fires a realtime nudge, and the full row can
    // carry megabytes of `mode_config` (gif/image frames as JSON
    // arrays). Pulling `*` on every nudge burned ~7 GB/day of Supabase
    // egress for a single gif panel; this keeps the steady state to a
    // ~100-byte response and only pulls the full row when it changed.
    #[derive(Deserialize)]
    struct Probe {
        last_updated: String,
        #[serde(default)]
        config_updated_at: Option<String>,
    }
    caps.expire(now);
    let probe = loop {
        let with_version = caps.config_version != Some(false);
        let columns = if with_version {
            "last_updated,config_updated_at"
        } else {
            "last_updated"
        };
        let (status, text) = with_timeout(
            REQUEST_TIMEOUT,
            "freshness probe",
            get_text(client.from("panels").select(columns).eq("id", panel_id)),
        )
        .await?;
        if with_version && status == 400 {
            // Column not there yet (migration unapplied): fall back to
            // the last_updated-only probe + full-row pulls.
            tracing::info!("panels.config_updated_at unavailable; using full-row pulls");
            caps.config_version = Some(false);
            caps.missing_since = Some(Instant::now());
            continue;
        }
        if !(200..300).contains(&status) {
            anyhow::bail!("freshness probe returned {status}: {text}");
        }
        if with_version {
            caps.config_version = Some(true);
        }
        break serde_json::from_str::<Vec<Probe>>(&text)?
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("No panel found"))?;
    };

    let mut config_unchanged = false;
    let panel = match plan_pull(
        held,
        &probe.last_updated,
        probe.config_updated_at.as_deref(),
    ) {
        PullPlan::UpToDate => {
            tracing::debug!("State is up to date, skipping download");
            return Ok(None);
        }
        PullPlan::SmallColumns => {
            // Only small columns moved `last_updated` (pause, brightness,
            // off, flash, entries...): skip re-downloading the config.
            tracing::debug!("Downloading panel information (config unchanged)...");
            // A 400 here most likely means a newer column (e.g.
            // `timezone`) isn't on this server yet: pull the full row.
            match fetch_panel(panel_id, client, SMALL_PANEL_COLUMNS, REQUEST_TIMEOUT).await {
                Ok(panel) if panel.config_updated_at == held.config_updated_at => {
                    config_unchanged = true;
                    panel
                }
                // The config changed between probe and fetch.
                Ok(_) => fetch_panel(panel_id, client, "*", FULL_ROW_TIMEOUT).await?,
                Err(e) => {
                    tracing::warn!("small-column fetch failed ({e:#}); pulling the full row");
                    fetch_panel(panel_id, client, "*", FULL_ROW_TIMEOUT).await?
                }
            }
        }
        PullPlan::FullRow => {
            tracing::debug!("Downloading panel information...");
            fetch_panel(panel_id, client, "*", FULL_ROW_TIMEOUT).await?
        }
    };

    if panel.last_updated == held.last_updated {
        tracing::debug!("State is up to date, skipping download");
        return Ok(None);
    }

    tracing::debug!("Downloading text entries...");
    let (status, text) = with_timeout(
        REQUEST_TIMEOUT,
        "entries fetch",
        get_text(
            client
                .from("entries")
                .select("*")
                .eq("panel_id", panel_id)
                .order("order.asc"),
        ),
    )
    .await?;
    if !(200..300).contains(&status) {
        anyhow::bail!("entries fetch returned {status}: {text}");
    }
    let entries: Vec<TextEntry> = serde_json::from_str::<Vec<TextEntryResponse>>(&text)?
        .into_iter()
        .map(|x| x.data)
        .collect();

    tracing::info!("Downloaded state, got {} entries", entries.len());
    tracing::debug!("Downloaded state in {:?}", now.elapsed());
    Ok(Some(Download {
        panel,
        entries,
        config_unchanged,
    }))
}

/// Swap a freshly downloaded panel row into the shared state.
///
/// Expensive work — comparing configs, parsing a multi-MB bitmap —
/// happens here on the sync task, under at most a read lock, so the
/// render loop never stalls on it. The write lock is held only for
/// the final moves.
pub fn apply_download(state: &RwLock<State>, download: Download) {
    let Download {
        panel,
        entries,
        config_unchanged,
    } = download;
    let (same_config, prepared) = {
        let old = state.read();
        let same_mode = old.panel.mode == panel.mode;
        let same_config =
            same_mode && (config_unchanged || old.panel.mode_config == panel.mode_config);
        let prepared = if same_config {
            old.prepared.clone()
        } else {
            let config = if config_unchanged {
                &old.panel.mode_config
            } else {
                &panel.mode_config
            };
            PreparedSlot(PreparedConfig::parse(&panel.mode, config).map(Arc::new))
        };
        (same_config, prepared)
    };

    let mut current = state.write();
    let mut panel = panel;
    if config_unchanged {
        // Move, don't copy: the held tree can be tens of MB on 32-bit.
        panel.mode_config = std::mem::take(&mut current.panel.mode_config);
    }
    let next = State {
        panel,
        entries,
        version: current.version.wrapping_add(1),
        config_generation: if same_config {
            current.config_generation
        } else {
            current.config_generation.wrapping_add(1)
        },
        prepared,
    };
    *current = next;
}

/// Wait between the last failed pull and the next attempt; doubles up
/// to `RETRY_MAX`. Realtime nudges still trigger an immediate pull.
const RETRY_MIN: Duration = Duration::from_secs(5);
const RETRY_MAX: Duration = Duration::from_secs(64);
/// Safety-net probe when nothing has nudged us for this long, in case
/// the realtime socket is silently dead. One ~100-byte request.
const FALLBACK_PROBE_PERIOD: Duration = Duration::from_secs(150);

pub async fn sync(
    panel_name: String,
    supabase_url: String,
    supabase_anon_key: String,
    state: Arc<RwLock<State>>,
    metrics: Arc<Metrics>,
    live_tx: std::sync::mpsc::SyncSender<crate::live::LiveEvent>,
) -> anyhow::Result<()> {
    tracing::info!("Initializing state sync...");
    let postgrest_url = format!("{}/rest/v1", supabase_url.trim_end_matches('/'));
    let client = Postgrest::new(&postgrest_url).insert_header("apikey", &supabase_anon_key);

    let panel_id = get_panel_id(&panel_name, &client).await;
    tracing::info!("Using panel ID: {}", panel_id);

    // Stamp our build version on the panel row so the dash can flag
    // Pis running an older binary than the rest of the fleet. Best
    // effort — a failure here doesn't block startup.
    if let Err(err) = with_timeout(
        REQUEST_TIMEOUT,
        "driver_version update",
        report_driver_version(&panel_id, &client),
    )
    .await
    {
        tracing::warn!(error = %err, "couldn't write driver_version");
    }

    // Realtime subscriber: each postgres_changes event for our panel
    // pushes a nudge here. The subscriber also nudges on every fresh
    // connection (initial startup + reconnect after drop), so we
    // always do a full pull when the channel comes up. It's told the
    // `last_updated` we hold so it can drop events that don't move it
    // (our own heartbeat writes).
    let (nudge_tx, mut nudge_rx) = mpsc::channel::<()>(8);
    let (held_tx, held_rx) = watch::channel(state.read().panel.last_updated.clone());
    {
        let url = supabase_url.clone();
        let key = supabase_anon_key.clone();
        let panel_id = panel_id.clone();
        let tx = nudge_tx.clone();
        tokio::spawn(async move {
            if let Err(err) = crate::realtime::run(url, key, panel_id, tx, held_rx, live_tx).await {
                tracing::error!(error = %err, "realtime subscriber exited (unrecoverable)");
            }
        });
    }

    // Heartbeat: bump the metric (telemetry liveness) and write
    // panels.last_seen (dash liveness) on the same cadence. The dash
    // marks panels offline when last_seen is stale — independent of
    // last_updated, which only moves when entry data changes.
    let heartbeat_metrics = metrics.clone();
    let heartbeat_client = client.clone();
    let heartbeat_panel_id = panel_id.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(HEARTBEAT_PERIOD);
        loop {
            tick.tick().await;
            heartbeat_metrics.heartbeat.add(1, &[]);
            let touched = with_timeout(
                REQUEST_TIMEOUT,
                "last_seen update",
                touch_last_seen(&heartbeat_panel_id, &heartbeat_client),
            )
            .await;
            if let Err(err) = touched {
                tracing::warn!(error = %err, "couldn't update last_seen");
            }
        }
    });

    tracing::info!("Sync loop running — pulling on realtime nudges");
    let mut caps = ServerCaps::default();
    let mut retry_in: Option<Duration> = None;
    let mut backoff = RETRY_MIN;
    loop {
        // Pull on a nudge, on the retry timer after a failure, or on
        // the slow safety-net timer if realtime has gone quiet.
        tokio::select! {
            nudge = nudge_rx.recv() => {
                if nudge.is_none() {
                    break;
                }
            }
            () = tokio::time::sleep(retry_in.unwrap_or(FALLBACK_PROBE_PERIOD)) => {}
        }
        // Drain any coalesced nudges; we only need one pull.
        while nudge_rx.try_recv().is_ok() {}

        let started = Instant::now();
        let held = {
            let s = state.read();
            Held {
                last_updated: s.panel.last_updated.clone(),
                config_updated_at: s.panel.config_updated_at.clone(),
                has_config: !s.panel.id.is_empty(),
            }
        };
        match maybe_download(&panel_id, &held, &client, &mut caps).await {
            Ok(download) => {
                retry_in = None;
                backoff = RETRY_MIN;
                if let Some(download) = download {
                    metrics
                        .entries_loaded
                        .record(download.entries.len() as u64, &[]);
                    apply_download(&state, download);
                    held_tx.send_replace(state.read().panel.last_updated.clone());
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, retry_s = backoff.as_secs(), "pull failed; retrying");
                retry_in = Some(backoff);
                backoff = (backoff * 2).min(RETRY_MAX);
            }
        }
        metrics
            .sync_duration_ms
            .record(started.elapsed().as_secs_f64() * 1000.0, &[]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(last_updated: &str, config: Option<&str>, has_config: bool) -> Held {
        Held {
            last_updated: last_updated.into(),
            config_updated_at: config.map(Into::into),
            has_config,
        }
    }

    #[test]
    fn plan_pull_skips_when_last_updated_unchanged() {
        assert_eq!(
            plan_pull(&held("t1", Some("c1"), true), "t1", Some("c2")),
            PullPlan::UpToDate
        );
    }

    #[test]
    fn plan_pull_reuses_config_when_only_small_columns_moved() {
        assert_eq!(
            plan_pull(&held("t1", Some("c1"), true), "t2", Some("c1")),
            PullPlan::SmallColumns
        );
    }

    #[test]
    fn plan_pull_fetches_full_row_when_config_moved_or_unknown() {
        // Config changed.
        assert_eq!(
            plan_pull(&held("t1", Some("c1"), true), "t2", Some("c2")),
            PullPlan::FullRow
        );
        // Server lacks the column (migration unapplied).
        assert_eq!(
            plan_pull(&held("t1", None, true), "t2", None),
            PullPlan::FullRow
        );
        // Nothing held yet (first pull).
        assert_eq!(
            plan_pull(&held("", Some("c1"), false), "t2", Some("c1")),
            PullPlan::FullRow
        );
    }

    #[test]
    fn caps_recheck_missing_column_after_period() {
        let t0 = Instant::now();
        let mut caps = ServerCaps {
            config_version: Some(false),
            missing_since: Some(t0),
        };
        caps.expire(t0 + Duration::from_secs(60));
        assert_eq!(caps.config_version, Some(false));
        caps.expire(t0 + CAPS_RECHECK_PERIOD);
        assert_eq!(caps.config_version, None);
        // A positive answer never expires.
        let mut caps = ServerCaps {
            config_version: Some(true),
            missing_since: None,
        };
        caps.expire(t0 + CAPS_RECHECK_PERIOD * 2);
        assert_eq!(caps.config_version, Some(true));
    }

    fn download(mode: &str, config: serde_json::Value, last_updated: &str) -> Download {
        Download {
            panel: Panel {
                id: "p".into(),
                mode: mode.into(),
                mode_config: config,
                last_updated: last_updated.into(),
                ..Panel::default()
            },
            entries: vec![],
            config_unchanged: false,
        }
    }

    fn image_config() -> serde_json::Value {
        serde_json::json!({ "width": 1, "height": 1, "bitmap": [255, 0, 0, 255] })
    }

    #[test]
    fn apply_download_reuses_prepared_config_for_small_column_changes() {
        let state = RwLock::new(State::default());
        apply_download(&state, download("image", image_config(), "t1"));
        let (gen1, prepared1, version1) = {
            let s = state.read();
            (s.config_generation, s.prepared.clone(), s.version)
        };
        assert!(
            prepared1.0.is_some(),
            "image config should be prepared by sync"
        );

        // Same config re-downloaded in full (no config_updated_at yet):
        // identical parsed Arc, same generation, new version.
        let mut again = download("image", image_config(), "t2");
        again.panel.is_paused = true;
        apply_download(&state, again);
        {
            let s = state.read();
            assert_eq!(s.config_generation, gen1);
            assert_eq!(s.prepared, prepared1);
            assert!(s.version > version1);
            assert!(s.panel.is_paused);
        }

        // Small-column pull: config carried forward by move.
        let mut small = download("image", serde_json::Value::Null, "t3");
        small.config_unchanged = true;
        apply_download(&state, small);
        {
            let s = state.read();
            assert_eq!(s.config_generation, gen1);
            assert_eq!(s.prepared, prepared1);
            assert_eq!(s.panel.mode_config, image_config());
        }
    }

    #[test]
    fn apply_download_reparses_when_config_or_mode_changes() {
        let state = RwLock::new(State::default());
        apply_download(&state, download("image", image_config(), "t1"));
        let (gen1, prepared1) = {
            let s = state.read();
            (s.config_generation, s.prepared.clone())
        };

        let mut changed = image_config();
        changed["bitmap"] = serde_json::json!([0, 255, 0, 255]);
        apply_download(&state, download("image", changed, "t2"));
        let (gen2, prepared2) = {
            let s = state.read();
            (s.config_generation, s.prepared.clone())
        };
        assert_ne!(gen2, gen1);
        assert_ne!(prepared2, prepared1);

        // Mode switch with the config carried forward still re-prepares
        // for the new mode.
        let mut to_text = download("text", serde_json::Value::Null, "t3");
        to_text.config_unchanged = true;
        apply_download(&state, to_text);
        let s = state.read();
        assert_ne!(s.config_generation, gen2);
        assert!(s.prepared.0.is_none(), "text mode has no prepared config");
    }
}
