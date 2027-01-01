//! Wi-Fi supervisor (runs on the main thread): keeps the station
//! connected, and opens the setup network + portal when it can't be.

use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use display_core::{setup::SetupScene, text::Rgb};
use esp_idf_svc::{
    eventloop::{EspSubscription, EspSystemEventLoop, System},
    hal::modem::Modem,
    http::server::EspHttpServer,
    ipv4,
    netif::{EspNetif, NetifConfiguration, NetifStack},
    nvs::EspDefaultNvsPartition,
    sntp::EspSntp,
    wifi::{
        AccessPointConfiguration, AuthMethod, BlockingWifi, ClientConfiguration, Configuration,
        EspWifi, WifiDriver, WifiEvent,
    },
};
use fw_core::provision::{ap_ssid, join_failure, password_rejected, setup_note};

use crate::net::Settings;
use crate::portal::{self, PORTAL_IP};
use crate::shared::{restart, Shared};

/// Failed joins before the setup network opens alongside.
const TRIES_BEFORE_SETUP: u32 = 3;
/// How long setup opened with the knob waits for a phone.
const ASKED_SETUP_TIMEOUT: Duration = Duration::from_secs(300);
/// Supervisor period while there is nothing to do.
const IDLE: Duration = Duration::from_secs(1);

/// Reason code of the last failed join (0 = none).
static LAST_DISCONNECT: AtomicU16 = AtomicU16::new(0);

pub fn last_disconnect() -> u16 {
    LAST_DISCONNECT.load(Ordering::Relaxed)
}

/// What the supervisor needs to know about this panel.
pub struct Config {
    /// Saved network and password.
    pub creds: Option<(String, String)>,
    pub panel_name: String,
}

pub struct Supervisor {
    cfg: Config,
    shared: Arc<Shared>,
    settings: Arc<Mutex<Settings>>,
    nudge_tx: SyncSender<()>,
    wifi: BlockingWifi<EspWifi<'static>>,
    ap_name: String,
    /// The setup portal, once open. Only a restart closes it.
    portal: Option<EspHttpServer<'static>>,
    sntp: Option<EspSntp<'static>>,
    started: bool,
    failures: u32,
    /// Setup was asked for with the knob: until then, don't rejoin the
    /// saved network.
    asked_until: Option<Instant>,
    _events: EspSubscription<'static, System>,
}

impl Supervisor {
    pub fn new(
        modem: Modem<'static>,
        sysloop: EspSystemEventLoop,
        nvs: EspDefaultNvsPartition,
        cfg: Config,
        shared: Arc<Shared>,
        settings: Arc<Mutex<Settings>>,
        nudge_tx: SyncSender<()>,
    ) -> Result<Self> {
        let events = sysloop.subscribe::<WifiEvent, _>(|ev| {
            if let WifiEvent::StaDisconnected(d) = ev {
                // 8 (we left on purpose) and 205 (generic retry failure)
                // follow the real cause; keep that.
                if !matches!(d.reason(), 8 | 205) {
                    LAST_DISCONNECT.store(d.reason(), Ordering::Relaxed);
                }
            }
        })?;
        let driver = WifiDriver::new(modem, sysloop.clone(), Some(nvs))?;
        // Phones on the setup network must ask us for DNS (the default is
        // 8.8.8.8, unreachable from there): see `portal::start_dns`.
        let ap = NetifConfiguration {
            ip_configuration: Some(ipv4::Configuration::Router(ipv4::RouterConfiguration {
                dns: Some(PORTAL_IP),
                ..Default::default()
            })),
            ..NetifConfiguration::wifi_default_router()
        };
        let wifi = EspWifi::wrap_all(driver, EspNetif::new(NetifStack::Sta)?, EspNetif::new_with_conf(&ap)?)?;
        let wifi = BlockingWifi::wrap(wifi, sysloop)?;
        let mac = wifi.wifi().sta_netif().get_mac().unwrap_or_default();
        Ok(Self {
            cfg,
            shared,
            settings,
            nudge_tx,
            wifi,
            ap_name: ap_ssid(mac),
            portal: None,
            sntp: None,
            started: false,
            failures: 0,
            asked_until: None,
            _events: events,
        })
    }

    pub fn run(mut self) -> Result<()> {
        loop {
            let wait = self.step()?;
            std::thread::sleep(wait);
        }
    }

    /// Do the next thing; returns how long to wait before the one after.
    fn step(&mut self) -> Result<Duration> {
        if self.shared.want_setup.swap(false, Ordering::Relaxed) {
            self.asked_until = Some(Instant::now() + ASKED_SETUP_TIMEOUT);
        }
        if self.portal.is_none() && self.needs_setup() {
            self.open_setup()?;
        }
        let Some((ssid, pass)) = self.cfg.creds.clone() else {
            return Ok(IDLE); // the portal restarts us with credentials
        };
        if self.cfg.panel_name.is_empty() {
            // Nothing to sync as. Joining would only close setup again.
            return Ok(IDLE);
        }
        // Joining moves the radio to the router's channel, which would
        // drop a phone that's filling in the setup form.
        if self.portal.is_some() && portal::clients() > 0 {
            return Ok(IDLE);
        }
        if let Some(until) = self.asked_until {
            if Instant::now() < until {
                return Ok(IDLE);
            }
            self.asked_until = None; // nobody came: back to the saved network
        }
        if self.wifi.is_connected().unwrap_or(false) {
            self.shared.wifi_up.store(true, Ordering::Relaxed);
            return Ok(IDLE);
        }
        self.join(&ssid, &pass)
    }

    fn needs_setup(&self) -> bool {
        self.cfg.creds.is_none()
            || self.cfg.panel_name.is_empty()
            || self.failures >= TRIES_BEFORE_SETUP
            || self.asked_until.is_some()
    }

    fn open_setup(&mut self) -> Result<()> {
        log::info!("wifi: opening setup network {:?} (http://{PORTAL_IP}/)", self.ap_name);
        let ap = AccessPointConfiguration {
            ssid: self.ap_name.as_str().try_into().unwrap_or_default(),
            auth_method: AuthMethod::None,
            channel: 6,
            ..Default::default()
        };
        let sta = self.cfg.creds.as_ref().map(|(s, p)| client_config(s, p)).unwrap_or_default();
        if self.started {
            let _ = self.wifi.stop();
        }
        self.wifi.set_configuration(&Configuration::Mixed(sta, ap))?;
        self.wifi.start()?;
        self.started = true;

        let networks = self.scan();
        let ssid = self.cfg.creds.as_ref().map(|c| c.0.clone()).unwrap_or_default();
        // Setup somebody asked for isn't about the last failure.
        let reason = if self.asked_until.is_some() { 0 } else { last_disconnect() };
        let portal_url = PORTAL_IP.to_string();
        let note = setup_note(&self.ap_name, &portal_url, &ssid, reason);
        portal::start_dns();
        self.portal =
            Some(portal::start(self.settings.clone(), networks, self.cfg.panel_name.clone(), ssid)?);
        self.shared.setup_active.store(true, Ordering::Relaxed);
        self.shared.edit_panel(|p| {
            p.setup = Some(SetupScene {
                color: Rgb { r: 0xff, g: 0xb8, b: 0x4d },
                ssid: self.ap_name.clone(),
                portal_url,
                note: Some(note),
            });
        });
        Ok(())
    }

    fn join(&mut self, ssid: &str, pass: &str) -> Result<Duration> {
        self.shared.wifi_up.store(false, Ordering::Relaxed);
        if !self.started {
            self.wifi.set_configuration(&Configuration::Client(client_config(ssid, pass)))?;
            self.wifi.start()?;
            self.started = true;
        }
        log::info!("wifi: connecting to {ssid:?} (attempt {})", self.failures + 1);
        if let Err(e) = self.wifi.connect().and_then(|()| self.wifi.wait_netif_up()) {
            let reason = last_disconnect();
            let why = join_failure(ssid, reason).unwrap_or_default();
            log::warn!("wifi: connect failed: {e} (reason {reason}). {why}");
            self.failures += 1;
            // A refused password won't fix itself: ask for it right away.
            if password_rejected(reason) && self.portal.is_none() {
                self.failures = self.failures.max(TRIES_BEFORE_SETUP);
                return Ok(Duration::ZERO);
            }
            return Ok(Duration::from_secs(u64::from(self.failures.min(6)) * 5));
        }
        self.failures = 0;
        if self.portal.is_some() {
            // The network came back while setup was open. A restart closes
            // setup and frees its memory.
            log::info!("wifi: joined {ssid:?}; restarting to leave setup");
            restart();
        }
        let ip = self.wifi.wifi().sta_netif().get_ip_info().map(|i| i.ip.to_string()).unwrap_or_default();
        log::info!("wifi: up, IP {ip}");
        self.shared.wifi_up.store(true, Ordering::Relaxed);
        if self.sntp.is_none() {
            self.sntp = EspSntp::new_default().ok();
        }
        let _ = self.nudge_tx.try_send(());
        Ok(IDLE)
    }

    /// Names of the networks in range, strongest first.
    fn scan(&mut self) -> Vec<String> {
        let mut aps = self.wifi.scan().unwrap_or_else(|e| {
            log::warn!("wifi: scan failed: {e}");
            Vec::new()
        });
        log::info!("wifi: {} access points in range (2.4 GHz)", aps.len());
        aps.sort_by_key(|a| core::cmp::Reverse(a.signal_strength));
        let mut names: Vec<String> = Vec::new();
        for ap in aps {
            let name = ap.ssid.to_string();
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
        names.truncate(20);
        names
    }
}

fn client_config(ssid: &str, pass: &str) -> ClientConfiguration {
    ClientConfiguration {
        ssid: ssid.try_into().unwrap_or_default(),
        password: pass.try_into().unwrap_or_default(),
        auth_method: if pass.is_empty() { AuthMethod::None } else { AuthMethod::WPA2Personal },
        ..Default::default()
    }
}
