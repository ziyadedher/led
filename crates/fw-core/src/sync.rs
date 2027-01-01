//! Supabase sync as a sans-IO state machine.
//!
//! Same tables, columns and egress-saving behaviour as the Pi driver
//! (crates/driver/src/state.rs):
//!
//! 1. Resolve the panel id from its `name` (`select=id`), creating the
//!    row if missing.
//! 2. Write `driver_version` (`fw-<version>`) once.
//! 3. Heartbeat: `PATCH last_seen` every 30 s.
//! 4. Pull on every Realtime nudge (and every 150 s as a safety net):
//!    a ~100-byte probe of `last_updated,config_updated_at`; if only
//!    `last_updated` moved, fetch the small columns and keep the held
//!    `mode_config`; otherwise fetch the full row. Then the entries.
//!    A 400 on the probe (column missing: migration 20261128000001 not
//!    applied) falls back to `last_updated`-only probes and full-row
//!    pulls, re-checked hourly.
//! 5. Local control writes (`brightness`, `is_off`, `is_paused`, `mode`)
//!    are PATCHed exactly like the dash does: the column(s) plus a
//!    fresh `last_updated`.
//!
//! Every write uses `Prefer: return=minimal`, so PostgREST answers 204
//! with no body: the Pi driver had to use a narrow `select=id` for the
//! same effect because postgrest-rs always asks for the representation.
//!
//! The firmware owns the I/O: it asks [`SyncMachine::poll`] for the next
//! request, performs it, and feeds the result to
//! [`SyncMachine::on_response`]. Tests drive the same machine with
//! fixtures.

use std::sync::Arc;

use display_core::{FlashState, TextEntry};
use serde::Deserialize;
use serde_json::value::RawValue;

use crate::scene::PreparedMode;
use crate::time;

pub const HEARTBEAT_MS: u64 = 30_000;
pub const FALLBACK_PROBE_MS: u64 = 150_000;
pub const RETRY_MIN_MS: u64 = 5_000;
pub const RETRY_MAX_MS: u64 = 64_000;
pub const CAPS_RECHECK_MS: u64 = 3_600_000;
/// Timeout for small requests (probe, heartbeat, entries, writes).
pub const SMALL_TIMEOUT_MS: u32 = 15_000;
/// Timeout for the full panel row (can be megabytes of mode_config).
pub const FULL_TIMEOUT_MS: u32 = 90_000;
/// Largest response accepted for small requests.
pub const SMALL_MAX_BODY: usize = 256 * 1024;
/// Largest full row accepted (it's buffered in PSRAM; 8 MB total, and
/// the parsed gif needs room too).
pub const FULL_MAX_BODY: usize = 5 * 1024 * 1024;

/// Every column the renderer reads except `mode_config`. Keep in sync
/// with [`PanelRow`] (same list as the Pi driver).
pub const SMALL_PANEL_COLUMNS: &str =
    "id,name,scroll,is_paused,is_off,flash,last_updated,mode,brightness,timezone,config_updated_at";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub supabase_url: String,
    pub anon_key: String,
    pub panel_name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Patch,
}

/// One HTTP request for the firmware to perform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<String>,
    pub timeout_ms: u32,
    pub max_body: usize,
}

/// What came back (or the transport error).
pub type Response = Result<(u16, Vec<u8>), String>;

/// A panel row as PostgREST returns it. `mode_config` stays raw JSON
/// borrowed from the response body; it's parsed straight into the
/// scene type, never into a `Value` tree.
#[derive(Debug, Deserialize)]
pub struct PanelRow<'a> {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub scroll: i32,
    #[serde(default)]
    pub is_paused: bool,
    #[serde(default)]
    pub is_off: bool,
    #[serde(default)]
    pub flash: FlashState,
    pub last_updated: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default, borrow)]
    pub mode_config: Option<&'a RawValue>,
    #[serde(default)]
    pub config_updated_at: Option<String>,
    #[serde(default = "full")]
    pub brightness: f32,
    #[serde(default)]
    pub timezone: Option<String>,
}

fn full() -> f32 {
    1.0
}

/// The small, always-fetched part of the panel state.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelMeta {
    pub id: String,
    pub name: String,
    pub scroll: i32,
    pub is_paused: bool,
    pub is_off: bool,
    pub flash: FlashState,
    pub last_updated: String,
    pub mode: String,
    pub config_updated_at: Option<String>,
    pub brightness: f32,
    pub timezone: Option<String>,
}

impl From<&PanelRow<'_>> for PanelMeta {
    fn from(r: &PanelRow<'_>) -> Self {
        Self {
            id: r.id.clone(),
            name: r.name.clone(),
            scroll: r.scroll,
            is_paused: r.is_paused,
            is_off: r.is_off,
            flash: r.flash.clone(),
            last_updated: r.last_updated.clone(),
            mode: r.mode.clone(),
            config_updated_at: r.config_updated_at.clone(),
            brightness: if r.brightness.is_finite() { r.brightness.clamp(0.0, 1.0) } else { 1.0 },
            timezone: r.timezone.clone(),
        }
    }
}

/// A freshly parsed `mode_config`.
#[derive(Clone, Debug)]
pub struct NewConfig {
    pub mode: Arc<PreparedMode>,
    /// Raw JSON, kept only for small configs (mode cycling restores it).
    pub raw: Option<String>,
}

/// Result of a pull that found newer state.
#[derive(Clone, Debug)]
pub struct Download {
    pub meta: PanelMeta,
    /// `None`: `mode_config` unchanged since the last download.
    pub config: Option<NewConfig>,
    pub entries: Vec<TextEntry>,
}

/// Local control writes waiting to go out. Later writes to the same
/// field replace earlier ones.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Patch {
    pub brightness: Option<f32>,
    pub is_off: Option<bool>,
    pub is_paused: Option<bool>,
    /// New mode and its config (raw JSON object).
    pub mode: Option<(String, String)>,
}

impl Patch {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn merge(&mut self, other: Patch) {
        if other.brightness.is_some() {
            self.brightness = other.brightness;
        }
        if other.is_off.is_some() {
            self.is_off = other.is_off;
        }
        if other.is_paused.is_some() {
            self.is_paused = other.is_paused;
        }
        if other.mode.is_some() {
            self.mode = other.mode;
        }
    }

    /// JSON body: the changed columns plus `last_updated` (what the
    /// dash's `patchPanelOptimistic` writers send).
    #[must_use]
    pub fn body(&self, last_updated: &str) -> String {
        let mut parts = Vec::new();
        if let Some(b) = self.brightness {
            let b = if b.is_finite() { b.clamp(0.0, 1.0) } else { 1.0 };
            parts.push(format!("\"brightness\":{}", serde_json::to_string(&b).unwrap_or_default()));
        }
        if let Some(v) = self.is_off {
            parts.push(format!("\"is_off\":{v}"));
        }
        if let Some(v) = self.is_paused {
            parts.push(format!("\"is_paused\":{v}"));
        }
        if let Some((mode, config)) = &self.mode {
            let config = if serde_json::from_str::<&RawValue>(config).is_ok() {
                config.as_str()
            } else {
                "{}"
            };
            parts.push(format!(
                "\"mode\":{},\"mode_config\":{config}",
                serde_json::to_string(mode).unwrap_or_default()
            ));
        }
        parts.push(format!(
            "\"last_updated\":{}",
            serde_json::to_string(last_updated).unwrap_or_default()
        ));
        format!("{{{}}}", parts.join(","))
    }
}

/// What sync knows about the state it holds.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Held {
    pub last_updated: String,
    pub config_updated_at: Option<String>,
    pub has_config: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PullPlan {
    UpToDate,
    SmallColumns,
    FullRow,
}

/// Same decision as the driver's `plan_pull`.
#[must_use]
pub fn plan_pull(held: &Held, probe_last_updated: &str, probe_config: Option<&str>) -> PullPlan {
    if probe_last_updated == held.last_updated {
        PullPlan::UpToDate
    } else if held.has_config
        && probe_config.is_some()
        && probe_config == held.config_updated_at.as_deref()
    {
        PullPlan::SmallColumns
    } else {
        PullPlan::FullRow
    }
}

/// Events for the firmware.
#[derive(Debug)]
pub enum Event {
    /// Panel id known (start the Realtime subscription).
    Resolved(String),
    Downloaded(Box<Download>),
    /// A request failed; sync will retry. For logs / the status LED.
    Failed(String),
    /// A local control write landed.
    Patched,
}

#[derive(Debug)]
enum InFlight {
    Resolve,
    Create,
    Version,
    Heartbeat,
    Patch(Patch),
    Probe { with_version: bool },
    Small,
    Full,
    Entries { meta: PanelMeta, config: Option<NewConfig> },
}

/// Poll result.
#[derive(Debug, PartialEq, Eq)]
pub enum Poll {
    Request(Request),
    /// Nothing to do until this monotonic time (or a nudge / patch).
    Idle { until_ms: u64 },
    /// A request is outstanding; call `on_response` first.
    Busy,
}

pub struct SyncMachine {
    cfg: Config,
    panel_id: Option<String>,
    version_reported: bool,
    in_flight: Option<InFlight>,
    held: Held,
    /// `Some(true)`: server has `config_updated_at`; `Some(false)`:
    /// missing since the given time.
    caps: Option<bool>,
    caps_missing_since: u64,
    nudged: bool,
    next_pull_ms: u64,
    backoff_ms: u64,
    next_heartbeat_ms: u64,
    /// Resolve / create retry gate.
    next_resolve_ms: u64,
    patch: Patch,
    next_patch_ms: u64,
}

impl SyncMachine {
    #[must_use]
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            panel_id: None,
            version_reported: false,
            in_flight: None,
            held: Held::default(),
            caps: None,
            caps_missing_since: 0,
            nudged: true,
            next_pull_ms: 0,
            backoff_ms: RETRY_MIN_MS,
            next_heartbeat_ms: 0,
            next_resolve_ms: 0,
            patch: Patch::default(),
            next_patch_ms: 0,
        }
    }

    #[must_use]
    pub fn panel_id(&self) -> Option<&str> {
        self.panel_id.as_deref()
    }

    /// `last_updated` of the state sync holds (Realtime echo filter).
    #[must_use]
    pub fn held_last_updated(&self) -> &str {
        &self.held.last_updated
    }

    /// A Realtime event (or reconnect) says state may have changed.
    pub fn nudge(&mut self) {
        self.nudged = true;
    }

    /// Queue a local control write (merged with anything pending).
    pub fn queue_patch(&mut self, p: Patch) {
        self.patch.merge(p);
    }

    #[must_use]
    pub fn has_pending_patch(&self) -> bool {
        !self.patch.is_empty() || matches!(self.in_flight, Some(InFlight::Patch(_)))
    }

    fn rest(&self, path_and_query: &str) -> String {
        format!("{}/rest/v1/{path_and_query}", self.cfg.supabase_url.trim_end_matches('/'))
    }

    fn get(&self, path_and_query: &str, timeout_ms: u32, max_body: usize) -> Request {
        Request {
            method: Method::Get,
            url: self.rest(path_and_query),
            headers: vec![("apikey", self.cfg.anon_key.clone()), ("Accept", "application/json".into())],
            body: None,
            timeout_ms,
            max_body,
        }
    }

    fn write(&self, method: Method, path_and_query: &str, body: String) -> Request {
        Request {
            method,
            url: self.rest(path_and_query),
            headers: vec![
                ("apikey", self.cfg.anon_key.clone()),
                ("Content-Type", "application/json".into()),
                ("Prefer", "return=minimal".into()),
            ],
            body: Some(body),
            timeout_ms: SMALL_TIMEOUT_MS,
            max_body: 4096,
        }
    }

    fn panel_filter(&self) -> String {
        format!("id=eq.{}", self.panel_id.as_deref().unwrap_or_default())
    }

    /// Next request to make, given monotonic `now_ms` and wall clock
    /// `unix_ms` (writes that carry a timestamp wait for SNTP).
    pub fn poll(&mut self, now_ms: u64, unix_ms: i64) -> Poll {
        if self.in_flight.is_some() {
            return Poll::Busy;
        }
        let synced = time::is_synced(unix_ms);
        let Some(_) = &self.panel_id else {
            if now_ms < self.next_resolve_ms {
                return Poll::Idle { until_ms: self.next_resolve_ms };
            }
            self.in_flight = Some(InFlight::Resolve);
            let name = urlencode(&self.cfg.panel_name);
            return Poll::Request(self.get(
                &format!("panels?select=id&name=eq.{name}"),
                SMALL_TIMEOUT_MS,
                SMALL_MAX_BODY,
            ));
        };
        let filter = self.panel_filter();
        if !self.version_reported {
            self.in_flight = Some(InFlight::Version);
            let body = format!(
                "{{\"driver_version\":{}}}",
                serde_json::to_string(&crate::driver_version()).unwrap_or_default()
            );
            return Poll::Request(self.write(Method::Patch, &format!("panels?{filter}"), body));
        }
        if !self.patch.is_empty() && synced && now_ms >= self.next_patch_ms {
            let patch = std::mem::take(&mut self.patch);
            let body = patch.body(&time::rfc3339_ms(unix_ms));
            self.in_flight = Some(InFlight::Patch(patch));
            return Poll::Request(self.write(Method::Patch, &format!("panels?{filter}"), body));
        }
        if synced && now_ms >= self.next_heartbeat_ms {
            self.in_flight = Some(InFlight::Heartbeat);
            self.next_heartbeat_ms = now_ms + HEARTBEAT_MS;
            let body = format!("{{\"last_seen\":\"{}\"}}", time::rfc3339_ms(unix_ms));
            return Poll::Request(self.write(Method::Patch, &format!("panels?{filter}"), body));
        }
        let fallback_due = now_ms >= self.next_pull_ms;
        if (self.nudged && now_ms >= self.retry_gate()) || fallback_due {
            self.nudged = false;
            if self.caps == Some(false)
                && now_ms.saturating_sub(self.caps_missing_since) >= CAPS_RECHECK_MS
            {
                self.caps = None;
            }
            let with_version = self.caps != Some(false);
            self.in_flight = Some(InFlight::Probe { with_version });
            let cols = if with_version { "last_updated,config_updated_at" } else { "last_updated" };
            return Poll::Request(self.get(
                &format!("panels?select={cols}&{filter}"),
                SMALL_TIMEOUT_MS,
                SMALL_MAX_BODY,
            ));
        }
        let mut until = self.next_pull_ms;
        if synced {
            until = until.min(self.next_heartbeat_ms);
        }
        if self.nudged {
            until = until.min(self.retry_gate());
        }
        if !self.patch.is_empty() && synced {
            until = until.min(self.next_patch_ms);
        }
        Poll::Idle { until_ms: until }
    }

    /// While backing off after a failure, nudges wait for the retry.
    fn retry_gate(&self) -> u64 {
        if self.backoff_ms > RETRY_MIN_MS {
            self.next_pull_ms
        } else {
            0
        }
    }

    fn fail_pull(&mut self, now_ms: u64, why: String) -> Option<Event> {
        self.next_pull_ms = now_ms + self.backoff_ms;
        self.backoff_ms = (self.backoff_ms * 2).min(RETRY_MAX_MS);
        Some(Event::Failed(why))
    }

    fn pull_ok(&mut self, now_ms: u64) {
        self.backoff_ms = RETRY_MIN_MS;
        self.next_pull_ms = now_ms + FALLBACK_PROBE_MS;
    }

    /// Feed the result of the request returned by the last `poll`.
    pub fn on_response(&mut self, now_ms: u64, resp: Response) -> Option<Event> {
        let flight = self.in_flight.take()?;
        let (status, body) = match resp {
            Ok(r) => r,
            Err(e) => return self.on_transport_error(now_ms, flight, e),
        };
        let ok = (200..300).contains(&status);
        let text = String::from_utf8_lossy(&body);
        match flight {
            InFlight::Resolve => {
                if !ok {
                    self.next_resolve_ms = now_ms + RETRY_MIN_MS;
                    return Some(Event::Failed(format!("panel resolve: HTTP {status}")));
                }
                #[derive(Deserialize)]
                struct Id {
                    id: String,
                }
                match serde_json::from_str::<Vec<Id>>(&text) {
                    Ok(ids) if ids.len() == 1 => {
                        let id = ids.into_iter().next().map(|i| i.id).unwrap_or_default();
                        self.panel_id = Some(id.clone());
                        self.nudged = true;
                        Some(Event::Resolved(id))
                    }
                    Ok(ids) if ids.is_empty() => {
                        self.in_flight = Some(InFlight::Create);
                        None
                    }
                    Ok(_) => {
                        self.next_resolve_ms = now_ms + RETRY_MAX_MS;
                        Some(Event::Failed(format!(
                            "multiple panels named {:?}",
                            self.cfg.panel_name
                        )))
                    }
                    Err(e) => {
                        self.next_resolve_ms = now_ms + RETRY_MIN_MS;
                        Some(Event::Failed(format!("panel resolve: {e}")))
                    }
                }
            }
            InFlight::Create => {
                // Created (or raced with another creator): resolve again.
                self.next_resolve_ms = if ok { now_ms } else { now_ms + RETRY_MIN_MS };
                (!ok).then(|| Event::Failed(format!("panel create: HTTP {status}: {text}")))
            }
            InFlight::Version => {
                // Best effort, like the driver: never block startup on it.
                self.version_reported = true;
                (!ok).then(|| Event::Failed(format!("driver_version: HTTP {status}")))
            }
            InFlight::Heartbeat => {
                (!ok).then(|| Event::Failed(format!("heartbeat: HTTP {status}")))
            }
            InFlight::Patch(p) => {
                if ok {
                    Some(Event::Patched)
                } else {
                    // Keep newer local edits, restore the rest, retry later.
                    let mut restored = p;
                    restored.merge(std::mem::take(&mut self.patch));
                    self.patch = restored;
                    self.next_patch_ms = now_ms + RETRY_MIN_MS;
                    Some(Event::Failed(format!("control write: HTTP {status}")))
                }
            }
            InFlight::Probe { with_version } => {
                if with_version && status == 400 {
                    self.caps = Some(false);
                    self.caps_missing_since = now_ms;
                    self.nudged = true;
                    return None;
                }
                if !ok {
                    return self.fail_pull(now_ms, format!("probe: HTTP {status}"));
                }
                if with_version {
                    self.caps = Some(true);
                }
                #[derive(Deserialize)]
                struct Probe {
                    last_updated: String,
                    #[serde(default)]
                    config_updated_at: Option<String>,
                }
                let probe = match serde_json::from_str::<Vec<Probe>>(&text) {
                    Ok(v) => match v.into_iter().next() {
                        Some(p) => p,
                        None => {
                            // Row deleted: resolve (and recreate) again.
                            self.panel_id = None;
                            return Some(Event::Failed("panel row disappeared".into()));
                        }
                    },
                    Err(e) => return self.fail_pull(now_ms, format!("probe: {e}")),
                };
                match plan_pull(&self.held, &probe.last_updated, probe.config_updated_at.as_deref()) {
                    PullPlan::UpToDate => {
                        self.pull_ok(now_ms);
                        None
                    }
                    PullPlan::SmallColumns => {
                        self.in_flight = Some(InFlight::Small);
                        None
                    }
                    PullPlan::FullRow => {
                        self.in_flight = Some(InFlight::Full);
                        None
                    }
                }
            }
            InFlight::Small => {
                if !ok {
                    // Most likely a newer column missing on this server.
                    self.in_flight = Some(InFlight::Full);
                    return None;
                }
                match parse_row(&body) {
                    Ok(Some(row)) if row.config_updated_at == self.held.config_updated_at => {
                        self.in_flight = Some(InFlight::Entries {
                            meta: PanelMeta::from(&row),
                            config: None,
                        });
                        None
                    }
                    // Config moved between probe and fetch, or garbage.
                    _ => {
                        self.in_flight = Some(InFlight::Full);
                        None
                    }
                }
            }
            InFlight::Full => {
                if !ok {
                    return self.fail_pull(now_ms, format!("panel fetch: HTTP {status}"));
                }
                match parse_row(&body) {
                    Ok(Some(row)) => {
                        let raw = row.mode_config.map(RawValue::get);
                        let mode = Arc::new(PreparedMode::parse(&row.mode, raw));
                        let keep_raw = !PreparedMode::is_bitmap(&row.mode)
                            && raw.is_some_and(|r| r.len() <= 16 * 1024);
                        let config = NewConfig {
                            mode,
                            raw: if keep_raw { raw.map(str::to_owned) } else { None },
                        };
                        self.in_flight = Some(InFlight::Entries {
                            meta: PanelMeta::from(&row),
                            config: Some(config),
                        });
                        None
                    }
                    Ok(None) => {
                        self.panel_id = None;
                        Some(Event::Failed("panel row disappeared".into()))
                    }
                    Err(e) => self.fail_pull(now_ms, format!("panel fetch: {e}")),
                }
            }
            InFlight::Entries { meta, config } => {
                if !ok {
                    return self.fail_pull(now_ms, format!("entries: HTTP {status}"));
                }
                #[derive(Deserialize)]
                struct EntryRow {
                    data: TextEntry,
                }
                // Skip malformed entries instead of dropping the pull.
                let entries = match serde_json::from_str::<Vec<&RawValue>>(&text) {
                    Ok(rows) => rows
                        .into_iter()
                        .filter_map(|r| serde_json::from_str::<EntryRow>(r.get()).ok())
                        .map(|r| r.data)
                        .collect(),
                    Err(e) => return self.fail_pull(now_ms, format!("entries: {e}")),
                };
                self.pull_ok(now_ms);
                if meta.last_updated == self.held.last_updated && config.is_none() {
                    return None;
                }
                self.held = Held {
                    last_updated: meta.last_updated.clone(),
                    config_updated_at: meta.config_updated_at.clone(),
                    has_config: self.held.has_config || config.is_some(),
                };
                Some(Event::Downloaded(Box::new(Download { meta, config, entries })))
            }
        }
    }

    fn on_transport_error(&mut self, now_ms: u64, flight: InFlight, e: String) -> Option<Event> {
        match flight {
            InFlight::Resolve | InFlight::Create => {
                self.next_resolve_ms = now_ms + RETRY_MIN_MS;
                Some(Event::Failed(format!("panel resolve: {e}")))
            }
            InFlight::Version => {
                self.version_reported = true;
                Some(Event::Failed(format!("driver_version: {e}")))
            }
            InFlight::Heartbeat => Some(Event::Failed(format!("heartbeat: {e}"))),
            InFlight::Patch(p) => {
                let mut restored = p;
                restored.merge(std::mem::take(&mut self.patch));
                self.patch = restored;
                self.next_patch_ms = now_ms + RETRY_MIN_MS;
                Some(Event::Failed(format!("control write: {e}")))
            }
            _ => self.fail_pull(now_ms, e),
        }
    }

    /// The request for a pull step that `on_response` queued internally
    /// (small/full/entries/create): call `poll` again to get it.
    fn follow_up(&self) -> Option<Request> {
        let filter = self.panel_filter();
        match self.in_flight.as_ref()? {
            InFlight::Create => {
                let body = format!(
                    "{{\"name\":{},\"mode\":\"text\",\"mode_config\":{{}}}}",
                    serde_json::to_string(&self.cfg.panel_name).unwrap_or_default()
                );
                Some(self.write(Method::Post, "panels", body))
            }
            InFlight::Small => Some(self.get(
                &format!("panels?select={SMALL_PANEL_COLUMNS}&{filter}"),
                SMALL_TIMEOUT_MS,
                SMALL_MAX_BODY,
            )),
            InFlight::Full => Some(self.get(
                &format!("panels?select=*&{filter}"),
                FULL_TIMEOUT_MS,
                FULL_MAX_BODY,
            )),
            InFlight::Entries { .. } => {
                let id = self.panel_id.as_deref().unwrap_or_default();
                Some(self.get(
                    &format!("entries?select=data&panel_id=eq.{id}&order=order.asc"),
                    SMALL_TIMEOUT_MS,
                    SMALL_MAX_BODY,
                ))
            }
            _ => None,
        }
    }

    /// Like [`Self::poll`], but also returns follow-up requests of a
    /// multi-step pull. This is the one the firmware loop calls.
    pub fn next(&mut self, now_ms: u64, unix_ms: i64) -> Poll {
        if let Some(req) = self.follow_up() {
            return Poll::Request(req);
        }
        self.poll(now_ms, unix_ms)
    }
}

fn parse_row(body: &[u8]) -> Result<Option<PanelRow<'_>>, serde_json::Error> {
    Ok(serde_json::from_slice::<Vec<PanelRow<'_>>>(body)?.into_iter().next())
}

/// Percent-encode a PostgREST filter value.
#[must_use]
pub fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Overrides local control changes onto pulled state until the server
/// reflects them, so a pull that raced with a knob turn doesn't make
/// the brightness jump back. Each override expires after `ttl_ms`.
#[derive(Clone, Debug, Default)]
pub struct LocalOverrides {
    pub brightness: Option<(f32, u64)>,
    pub is_off: Option<(bool, u64)>,
    pub is_paused: Option<(bool, u64)>,
    pub mode: Option<(String, u64)>,
}

pub const OVERRIDE_TTL_MS: u64 = 8_000;

impl LocalOverrides {
    /// Apply to pulled `meta`; overrides the server already agrees with
    /// (or that expired) are dropped.
    pub fn apply(&mut self, meta: &mut PanelMeta, now_ms: u64) {
        fn one<T: PartialEq + Clone>(slot: &mut Option<(T, u64)>, field: &mut T, now: u64) {
            if let Some((v, until)) = slot {
                if now >= *until || *field == *v {
                    *slot = None;
                } else {
                    *field = v.clone();
                }
            }
        }
        one(&mut self.brightness, &mut meta.brightness, now_ms);
        one(&mut self.is_off, &mut meta.is_off, now_ms);
        one(&mut self.is_paused, &mut meta.is_paused, now_ms);
        one(&mut self.mode, &mut meta.mode, now_ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "5b1f1c2e-9a43-4d55-8f0e-3c2b7f6a9d10";
    // Synced wall clock: 2026-11-29T16:01:02.345Z
    const WALL: i64 = 1_795_968_062_345;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    fn machine() -> SyncMachine {
        SyncMachine::new(Config {
            supabase_url: "https://abc.supabase.co/".into(),
            anon_key: "ANON".into(),
            panel_name: "desk room".into(),
        })
    }

    fn req(p: Poll) -> Request {
        match p {
            Poll::Request(r) => r,
            other => panic!("expected a request, got {other:?}"),
        }
    }

    fn ok(body: Vec<u8>) -> Response {
        Ok((200, body))
    }

    fn no_content() -> Response {
        Ok((204, Vec::new()))
    }

    /// Resolve + version report + first heartbeat, returning a machine
    /// sitting at the first probe.
    fn booted() -> SyncMachine {
        let mut m = machine();
        let r = req(m.next(0, WALL));
        assert_eq!(r.method, Method::Get);
        assert_eq!(r.url, "https://abc.supabase.co/rest/v1/panels?select=id&name=eq.desk%20room");
        assert_eq!(r.headers[0], ("apikey", "ANON".to_string()));
        assert!(!r.headers.iter().any(|h| h.0 == "Authorization"));
        assert!(matches!(m.on_response(0, ok(fixture("postgrest_panel_id.json"))), Some(Event::Resolved(id)) if id == ID));
        let v = req(m.next(0, WALL));
        assert_eq!(v.method, Method::Patch);
        assert_eq!(v.url, format!("https://abc.supabase.co/rest/v1/panels?id=eq.{ID}"));
        assert_eq!(v.body.as_deref().unwrap(), format!("{{\"driver_version\":\"fw-{}\"}}", crate::VERSION));
        assert!(v.headers.contains(&("Prefer", "return=minimal".into())));
        assert!(m.on_response(0, no_content()).is_none());
        let hb = req(m.next(0, WALL));
        assert_eq!(hb.body.as_deref().unwrap(), "{\"last_seen\":\"2026-11-29T16:01:02.345Z\"}");
        assert!(m.on_response(0, no_content()).is_none());
        m
    }

    /// Probe -> full -> entries, returning the download.
    fn first_pull(m: &mut SyncMachine, full_fixture: &str) -> Download {
        let p = req(m.next(1, WALL));
        assert_eq!(p.url, format!("https://abc.supabase.co/rest/v1/panels?select=last_updated,config_updated_at&id=eq.{ID}"));
        assert!(m.on_response(1, ok(fixture("postgrest_probe.json"))).is_none());
        let f = req(m.next(1, WALL));
        assert_eq!(f.url, format!("https://abc.supabase.co/rest/v1/panels?select=*&id=eq.{ID}"));
        assert_eq!(f.timeout_ms, FULL_TIMEOUT_MS);
        assert!(m.on_response(1, ok(fixture(full_fixture))).is_none());
        let e = req(m.next(1, WALL));
        assert_eq!(e.url, format!("https://abc.supabase.co/rest/v1/entries?select=data&panel_id=eq.{ID}&order=order.asc"));
        match m.on_response(1, ok(fixture("postgrest_entries.json"))) {
            Some(Event::Downloaded(d)) => *d,
            other => panic!("expected download, got {other:?}"),
        }
    }

    #[test]
    fn boot_resolves_reports_version_and_pulls_full_row() {
        let mut m = booted();
        let d = first_pull(&mut m, "postgrest_panel_full_clock.json");
        assert_eq!(d.meta.id, ID);
        assert_eq!(d.meta.mode, "clock");
        assert_eq!(d.meta.brightness, 0.7);
        assert_eq!(d.meta.timezone.as_deref(), Some("America/Los_Angeles"));
        let cfg = d.config.expect("first pull carries the config");
        assert!(matches!(&*cfg.mode, PreparedMode::Clock(c) if c.show_seconds));
        assert!(cfg.raw.unwrap().contains("H12"));
        assert_eq!(d.entries.len(), 2);
        assert_eq!(d.entries[0].text, "hello from the preview");
        assert_eq!(m.held_last_updated(), "2026-11-28T10:00:00.123456+00:00");
        // Idle until the next heartbeat / fallback probe.
        assert_eq!(m.next(2, WALL), Poll::Idle { until_ms: HEARTBEAT_MS });
    }

    #[test]
    fn unchanged_probe_costs_one_small_request() {
        let mut m = booted();
        first_pull(&mut m, "postgrest_panel_full_clock.json");
        m.nudge();
        let p = req(m.next(10, WALL));
        assert!(p.url.contains("select=last_updated,config_updated_at"));
        assert!(m.on_response(10, ok(fixture("postgrest_probe.json"))).is_none());
        // Nothing else to fetch.
        assert!(matches!(m.next(11, WALL), Poll::Idle { .. }));
    }

    #[test]
    fn small_column_change_keeps_the_held_config() {
        let mut m = booted();
        first_pull(&mut m, "postgrest_panel_full_clock.json");
        m.nudge();
        req(m.next(10, WALL));
        let probe = br#"[{"last_updated":"2026-11-28T11:00:00+00:00","config_updated_at":"2026-11-27T09:00:00.5+00:00"}]"#;
        assert!(m.on_response(10, ok(probe.to_vec())).is_none());
        let s = req(m.next(10, WALL));
        assert_eq!(s.url, format!("https://abc.supabase.co/rest/v1/panels?select={SMALL_PANEL_COLUMNS}&id=eq.{ID}"));
        let small = String::from_utf8(fixture("postgrest_panel_small.json"))
            .unwrap()
            .replace("2026-11-28T10:00:00.123456+00:00", "2026-11-28T11:00:00+00:00")
            .replace("0.7", "0.3");
        assert!(m.on_response(10, ok(small.into_bytes())).is_none());
        req(m.next(10, WALL));
        let Some(Event::Downloaded(d)) = m.on_response(10, ok(fixture("postgrest_entries.json"))) else {
            panic!()
        };
        assert!(d.config.is_none(), "config must be carried forward, not re-downloaded");
        assert_eq!(d.meta.brightness, 0.3);
    }

    #[test]
    fn config_change_between_probe_and_fetch_pulls_full_row() {
        let mut m = booted();
        first_pull(&mut m, "postgrest_panel_full_clock.json");
        m.nudge();
        req(m.next(10, WALL));
        let probe = br#"[{"last_updated":"2026-11-28T11:00:00+00:00","config_updated_at":"2026-11-27T09:00:00.5+00:00"}]"#;
        m.on_response(10, ok(probe.to_vec()));
        req(m.next(10, WALL));
        let small = String::from_utf8(fixture("postgrest_panel_small.json"))
            .unwrap()
            .replace("2026-11-27T09:00:00.5+00:00", "2026-11-28T11:00:00+00:00");
        assert!(m.on_response(10, ok(small.into_bytes())).is_none());
        assert!(req(m.next(10, WALL)).url.contains("select=*"));
    }

    #[test]
    fn missing_config_column_falls_back_and_rechecks_hourly() {
        let mut m = booted();
        req(m.next(1, WALL));
        assert!(m.on_response(1, Ok((400, fixture("postgrest_400_missing_column.json")))).is_none());
        let p = req(m.next(1, WALL));
        assert!(p.url.contains("select=last_updated&"), "{}", p.url);
        m.on_response(1, ok(br#"[{"last_updated":"2026-11-28T10:00:00+00:00"}]"#.to_vec()));
        assert!(req(m.next(1, WALL)).url.contains("select=*"));
        m.on_response(1, ok(fixture("postgrest_panel_full_legacy.json")));
        req(m.next(1, WALL));
        let Some(Event::Downloaded(d)) = m.on_response(1, ok(fixture("postgrest_entries.json"))) else {
            panic!()
        };
        // Legacy row: brightness defaults to full, not black.
        assert_eq!(d.meta.brightness, 1.0);
        assert!(!d.meta.is_off);
        // Within the hour: still the legacy probe.
        m.nudge();
        // Skip the heartbeat that's due.
        let later = CAPS_RECHECK_MS / 2;
        let r = req(m.next(later, WALL));
        if r.body.is_some() {
            m.on_response(later, no_content());
        }
        let p = req(m.next(later, WALL));
        assert!(p.url.contains("select=last_updated&"));
        m.on_response(later, ok(br#"[{"last_updated":"2026-11-28T10:00:00.123456+00:00"}]"#.to_vec()));
        // After an hour: probes for the column again.
        m.nudge();
        let t = CAPS_RECHECK_MS + 10;
        let r = req(m.next(t, WALL));
        if r.body.is_some() {
            m.on_response(t, no_content());
        }
        assert!(req(m.next(t, WALL)).url.contains("config_updated_at"));
    }

    #[test]
    fn gif_rows_are_parsed_without_keeping_raw_json() {
        let mut m = booted();
        let d = first_pull(&mut m, "postgrest_panel_full_gif.json");
        let cfg = d.config.unwrap();
        assert!(cfg.raw.is_none(), "bitmap configs are not retained as text");
        let PreparedMode::Gif(g) = &*cfg.mode else { panic!() };
        assert_eq!(g.frames.len(), 2);
        assert_eq!(g.frames[1].delay_ms, 150);
    }

    #[test]
    fn missing_panel_is_created_then_resolved() {
        let mut m = machine();
        req(m.next(0, WALL));
        assert!(m.on_response(0, ok(b"[]".to_vec())).is_none());
        let c = req(m.next(0, WALL));
        assert_eq!(c.method, Method::Post);
        assert_eq!(c.url, "https://abc.supabase.co/rest/v1/panels");
        assert_eq!(c.body.as_deref().unwrap(), "{\"name\":\"desk room\",\"mode\":\"text\",\"mode_config\":{}}");
        assert!(m.on_response(0, Ok((201, vec![]))).is_none());
        let r = req(m.next(0, WALL));
        assert!(r.url.contains("select=id&name=eq.desk%20room"));
    }

    #[test]
    fn failures_back_off_exponentially_and_reset() {
        let mut m = booted();
        req(m.next(1, WALL));
        assert!(matches!(m.on_response(1, Err("dns".into())), Some(Event::Failed(_))));
        // Nudges during backoff wait for the retry timer.
        m.nudge();
        assert_eq!(m.next(2, WALL), Poll::Idle { until_ms: 1 + RETRY_MIN_MS });
        req(m.next(1 + RETRY_MIN_MS, WALL));
        m.on_response(1 + RETRY_MIN_MS, Ok((503, vec![])));
        assert_eq!(m.backoff_ms, RETRY_MIN_MS * 4);
        let t = 1 + RETRY_MIN_MS + 2 * RETRY_MIN_MS;
        // Heartbeat comes due first; answer it.
        let mut r = req(m.next(t + HEARTBEAT_MS, WALL));
        if r.body.is_some() {
            m.on_response(t + HEARTBEAT_MS, no_content());
            r = req(m.next(t + HEARTBEAT_MS, WALL));
        }
        assert!(r.url.contains("select=last_updated"));
        m.on_response(t + HEARTBEAT_MS, ok(fixture("postgrest_probe.json")));
        req(m.next(t + HEARTBEAT_MS, WALL));
        m.on_response(t + HEARTBEAT_MS, ok(fixture("postgrest_panel_full_clock.json")));
        req(m.next(t + HEARTBEAT_MS, WALL));
        m.on_response(t + HEARTBEAT_MS, ok(fixture("postgrest_entries.json")));
        assert_eq!(m.backoff_ms, RETRY_MIN_MS);
    }

    #[test]
    fn control_writes_match_the_dash_and_wait_for_sntp() {
        let mut m = booted();
        first_pull(&mut m, "postgrest_panel_full_clock.json");
        m.queue_patch(Patch { brightness: Some(0.5), ..Patch::default() });
        m.queue_patch(Patch { brightness: Some(0.55), is_off: Some(true), ..Patch::default() });
        // Unsynced clock: no write (it would stamp 1970 into last_updated).
        assert!(matches!(m.next(5, 1000), Poll::Idle { .. }));
        let w = req(m.next(5, WALL));
        assert_eq!(w.method, Method::Patch);
        assert_eq!(w.url, format!("https://abc.supabase.co/rest/v1/panels?id=eq.{ID}"));
        assert_eq!(
            w.body.as_deref().unwrap(),
            "{\"brightness\":0.55,\"is_off\":true,\"last_updated\":\"2026-11-29T16:01:02.345Z\"}"
        );
        // Failed write is retried, merged under newer edits.
        m.queue_patch(Patch { brightness: Some(0.6), ..Patch::default() });
        assert!(matches!(m.on_response(5, Ok((500, vec![]))), Some(Event::Failed(_))));
        let w = req(m.next(5 + RETRY_MIN_MS, WALL));
        assert_eq!(
            w.body.as_deref().unwrap(),
            "{\"brightness\":0.6,\"is_off\":true,\"last_updated\":\"2026-11-29T16:01:02.345Z\"}"
        );
        assert!(matches!(m.on_response(5 + RETRY_MIN_MS, no_content()), Some(Event::Patched)));
    }

    #[test]
    fn mode_patch_body() {
        let p = Patch {
            mode: Some(("plasma".into(), "{\"palette\":\"ocean\"}".into())),
            ..Patch::default()
        };
        assert_eq!(
            p.body("T"),
            "{\"mode\":\"plasma\",\"mode_config\":{\"palette\":\"ocean\"},\"last_updated\":\"T\"}"
        );
        let bad = Patch { mode: Some(("clock".into(), "not json".into())), ..Patch::default() };
        assert!(bad.body("T").contains("\"mode_config\":{}"));
    }

    #[test]
    fn plan_pull_matches_driver_semantics() {
        let held = |lu: &str, c: Option<&str>, has: bool| Held {
            last_updated: lu.into(),
            config_updated_at: c.map(Into::into),
            has_config: has,
        };
        assert_eq!(plan_pull(&held("t1", Some("c1"), true), "t1", Some("c2")), PullPlan::UpToDate);
        assert_eq!(plan_pull(&held("t1", Some("c1"), true), "t2", Some("c1")), PullPlan::SmallColumns);
        assert_eq!(plan_pull(&held("t1", Some("c1"), true), "t2", Some("c2")), PullPlan::FullRow);
        assert_eq!(plan_pull(&held("t1", None, true), "t2", None), PullPlan::FullRow);
        assert_eq!(plan_pull(&held("", Some("c1"), false), "t2", Some("c1")), PullPlan::FullRow);
    }

    #[test]
    fn local_overrides_hold_until_server_agrees_or_expiry() {
        let mut o = LocalOverrides { brightness: Some((0.3, 1000)), ..Default::default() };
        let mut meta = PanelMeta {
            id: ID.into(),
            name: String::new(),
            scroll: 0,
            is_paused: false,
            is_off: false,
            flash: FlashState::default(),
            last_updated: String::new(),
            mode: "text".into(),
            config_updated_at: None,
            brightness: 0.9,
            timezone: None,
        };
        o.apply(&mut meta, 10);
        assert_eq!(meta.brightness, 0.3, "stale pull must not undo a knob turn");
        meta.brightness = 0.3;
        o.apply(&mut meta, 20);
        assert!(o.brightness.is_none(), "server agrees: override dropped");
        let mut o = LocalOverrides { is_off: Some((true, 100)), ..Default::default() };
        o.apply(&mut meta, 200);
        assert!(!meta.is_off, "expired override yields to the server");
    }

    #[test]
    fn urlencode_filter_values() {
        assert_eq!(urlencode("office"), "office");
        assert_eq!(urlencode("a b&c=d"), "a%20b%26c%3Dd");
    }
}
