//! State shared between the threads, plus the channels between them.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{mpsc, Arc, Mutex};

use display_core::{setup::SetupScene, FlashState};
use fw_core::{
    live::LiveEvent,
    scene::{PanelView, PreparedMode},
    status,
    sync::{Download, LocalOverrides, PanelMeta, Patch},
};

/// What the display thread renders from.
pub struct Panel {
    pub view: PanelView,
    pub is_off: bool,
    pub brightness: f32,
    pub flash: FlashState,
    pub mode: String,
    /// Bumped on every change; the render loop keys frame reuse on it.
    pub version: u64,
    pub setup: Option<SetupScene>,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            view: PanelView::default(),
            is_off: false,
            brightness: 1.0,
            flash: FlashState::default(),
            mode: "text".into(),
            version: 0,
            setup: None,
        }
    }
}

pub struct Shared {
    pub panel: Mutex<Panel>,
    /// Last pulled server state (before local overrides).
    pub server: Mutex<Option<PanelMeta>>,
    pub overrides: Mutex<LocalOverrides>,
    /// Last-seen raw config per mode (restored when the knob cycles).
    pub configs: Mutex<HashMap<String, String>>,
    /// Setup portal open.
    pub setup_active: AtomicBool,
    pub wifi_up: AtomicBool,
    pub updating: AtomicBool,
    /// An update check is running: the other threads drop their
    /// connections, because three TLS sessions don't fit without PSRAM.
    pub network_busy: AtomicBool,
    /// 0 = no pull yet, 1 = last request ok, 2 = last request failed.
    pub sync_state: AtomicU8,
    /// Resolved panel id (empty until sync resolves it).
    pub panel_id: Mutex<String>,
    /// `last_updated` sync holds (Realtime echo filter).
    pub held_last_updated: Mutex<String>,
    /// Supabase pull succeeded at least once since boot.
    pub synced_once: AtomicBool,
    /// Frames presented by the display thread.
    pub frames: AtomicU32,
    /// Current panel supply budget, mA.
    pub budget_ma: AtomicU32,
    pub logic_on_supply: AtomicBool,
    /// Ask the network supervisor to open the setup portal.
    pub want_setup: AtomicBool,
    pub has_wifi_creds: AtomicBool,
}

impl Shared {
    pub fn new(budget_ma: u32, logic_on_supply: bool) -> Arc<Self> {
        Arc::new(Self {
            panel: Mutex::new(Panel::default()),
            server: Mutex::new(None),
            overrides: Mutex::new(LocalOverrides::default()),
            configs: Mutex::new(HashMap::new()),
            setup_active: AtomicBool::new(false),
            wifi_up: AtomicBool::new(false),
            updating: AtomicBool::new(false),
            network_busy: AtomicBool::new(false),
            sync_state: AtomicU8::new(0),
            panel_id: Mutex::new(String::new()),
            held_last_updated: Mutex::new(String::new()),
            synced_once: AtomicBool::new(false),
            frames: AtomicU32::new(0),
            budget_ma: AtomicU32::new(budget_ma),
            logic_on_supply: AtomicBool::new(logic_on_supply),
            want_setup: AtomicBool::new(false),
            has_wifi_creds: AtomicBool::new(false),
        })
    }

    /// Whether sync and realtime may use the network.
    pub fn online(&self) -> bool {
        self.wifi_up.load(Ordering::Relaxed) && !self.network_busy.load(Ordering::Relaxed)
    }

    /// Status LED state, by priority.
    pub fn status(&self) -> status::State {
        if self.updating.load(Ordering::Relaxed) {
            status::State::Updating
        } else if self.setup_active.load(Ordering::Relaxed) {
            status::State::Setup
        } else if !self.wifi_up.load(Ordering::Relaxed) {
            status::State::Connecting
        } else {
            match self.sync_state.load(Ordering::Relaxed) {
                1 => status::State::Synced,
                2 => status::State::SyncError,
                _ => status::State::Online,
            }
        }
    }

    /// Offline / bring-up: render `mode` directly, no server involved.
    pub fn set_local_mode(&self, mode: &str, raw: Option<&str>) {
        self.edit_panel(|p| {
            p.view.resolved = true;
            p.view.mode = Arc::new(PreparedMode::parse(mode, raw));
            p.mode = mode.to_string();
        });
    }

    /// Change what's displayed; the render loop picks it up next frame.
    pub fn edit_panel(&self, edit: impl FnOnce(&mut Panel)) {
        let mut p = self.panel.lock().unwrap();
        edit(&mut p);
        p.version = p.version.wrapping_add(1);
    }

    /// Merge server meta with local overrides into the render state.
    fn publish(&self, meta: &PanelMeta, now_ms: u64) {
        let mut meta = meta.clone();
        self.overrides.lock().unwrap().apply(&mut meta, now_ms);
        self.edit_panel(|p| {
            p.view.resolved = true;
            p.view.scroll = meta.scroll;
            p.view.is_paused = meta.is_paused;
            p.view.timezone = meta.timezone;
            p.is_off = meta.is_off;
            p.brightness = meta.brightness;
            p.flash = meta.flash;
            if p.mode != meta.mode {
                // A local mode override: render it with the remembered config.
                let raw = self.configs.lock().unwrap().get(&meta.mode).cloned();
                p.view.mode = Arc::new(PreparedMode::parse(&meta.mode, raw.as_deref()));
                p.mode = meta.mode;
            }
        });
    }

    /// Apply a sync download.
    pub fn apply_download(&self, d: Download, now_ms: u64) {
        {
            let mut p = self.panel.lock().unwrap();
            if let Some(cfg) = &d.config {
                p.view.mode = cfg.mode.clone();
                p.mode = d.meta.mode.clone();
                if let Some(raw) = &cfg.raw {
                    self.configs.lock().unwrap().insert(d.meta.mode.clone(), raw.clone());
                }
            }
            p.view.entries = Arc::new(d.entries);
        }
        self.publish(&d.meta, now_ms);
        *self.server.lock().unwrap() = Some(d.meta);
        self.synced_once.store(true, Ordering::Relaxed);
    }

    /// Apply a local control change immediately (before the server
    /// echoes it) and return the patch to send.
    pub fn local_change(&self, patch: &Patch, now_ms: u64) {
        let until = now_ms + fw_core::sync::OVERRIDE_TTL_MS;
        {
            let mut o = self.overrides.lock().unwrap();
            if let Some(b) = patch.brightness {
                o.brightness = Some((b, until));
            }
            if let Some(v) = patch.is_off {
                o.is_off = Some((v, until));
            }
            if let Some(v) = patch.is_paused {
                o.is_paused = Some((v, until));
            }
            if let Some((m, raw)) = &patch.mode {
                o.mode = Some((m.clone(), until));
                self.configs.lock().unwrap().insert(m.clone(), raw.clone());
            }
        }
        let server = self.server.lock().unwrap().clone();
        if let Some(meta) = server {
            self.publish(&meta, now_ms);
        }
    }

    pub fn snapshot_mode_and_brightness(&self) -> (String, f32, bool, bool) {
        let p = self.panel.lock().unwrap();
        (p.mode.clone(), p.brightness, p.is_off, p.view.is_paused)
    }
}

/// Channels: realtime/controls -> sync, realtime -> display.
pub struct Channels {
    pub nudge_tx: mpsc::SyncSender<()>,
    pub nudge_rx: mpsc::Receiver<()>,
    pub patch_tx: mpsc::SyncSender<Patch>,
    pub patch_rx: mpsc::Receiver<Patch>,
    pub live_tx: mpsc::SyncSender<LiveEvent>,
    pub live_rx: mpsc::Receiver<LiveEvent>,
}

impl Channels {
    pub fn new() -> Self {
        let (nudge_tx, nudge_rx) = mpsc::sync_channel(8);
        let (patch_tx, patch_rx) = mpsc::sync_channel(16);
        let (live_tx, live_rx) = mpsc::sync_channel(64);
        Self {
            nudge_tx,
            nudge_rx,
            patch_tx,
            patch_rx,
            live_tx,
            live_rx,
        }
    }
}

/// Monotonic microseconds since boot.
pub fn now_us() -> u64 {
    // SAFETY: plain FFI read of the high-resolution timer.
    (unsafe { esp_idf_svc::sys::esp_timer_get_time() }) as u64
}

/// Monotonic milliseconds since boot.
pub fn now_ms() -> u64 {
    now_us() / 1000
}

/// Restart the board, leaving the log a moment to drain.
pub fn restart() -> ! {
    std::thread::sleep(std::time::Duration::from_millis(200));
    // SAFETY: plain FFI.
    unsafe { esp_idf_svc::sys::esp_restart() }
}

/// Wall clock (Unix ms); near zero until SNTP syncs.
pub fn unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}
