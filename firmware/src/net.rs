//! HTTP client for fw-core requests, and NVS-backed settings.

use std::time::Instant;

use anyhow::Result;
use esp_idf_svc::{
    http::{
        client::{Configuration, EspHttpConnection, FollowRedirectsPolicy},
        Method,
    },
    nvs::{EspDefaultNvsPartition, EspNvs, NvsDefault},
};
use fw_core::sync::{Method as M, Request, Response};

/// Heap left alone when buffering a response.
const HEAP_RESERVE: usize = 8 * 1024;

/// One keep-alive HTTPS connection (TLS handshakes are the expensive
/// part on an ESP32), recreated after any error.
pub struct Http {
    conn: Option<EspHttpConnection>,
    follow_all: bool,
}

impl Http {
    pub fn new() -> Self {
        Self { conn: None, follow_all: false }
    }

    /// Follows cross-host redirects (GitHub release assets).
    pub fn with_redirects() -> Self {
        Self { conn: None, follow_all: true }
    }

    /// Drop the kept-alive connection (and its TLS buffers).
    pub fn close(&mut self) {
        self.conn = None;
    }

    fn connection(&mut self) -> Result<&mut EspHttpConnection> {
        if self.conn.is_none() {
            self.conn = Some(EspHttpConnection::new(&Configuration {
                timeout: Some(std::time::Duration::from_secs(15)),
                buffer_size: Some(4096),
                buffer_size_tx: Some(2048),
                crt_bundle_attach: Some(esp_idf_svc::sys::esp_crt_bundle_attach),
                keep_alive_enable: true,
                follow_redirects_policy: if self.follow_all {
                    FollowRedirectsPolicy::FollowAll
                } else {
                    FollowRedirectsPolicy::FollowNone
                },
                ..Default::default()
            })?);
        }
        Ok(self.conn.as_mut().expect("just created"))
    }

    /// Perform a fw-core request.
    pub fn execute(&mut self, req: &Request) -> Response {
        let r = self.try_execute(req, |_| Ok(()));
        if r.is_err() {
            self.conn = None;
        }
        r.map_err(|e| format!("{e:#}"))
    }

    /// Like `execute`, but streams the body to `sink` instead of
    /// buffering it (OTA image download). Returns the status.
    pub fn stream(
        &mut self,
        url: &str,
        mut sink: impl FnMut(&[u8]) -> Result<()>,
    ) -> Result<u16> {
        let req = Request {
            method: M::Get,
            url: url.to_string(),
            headers: vec![("User-Agent", "led-firmware".into())],
            body: None,
            timeout_ms: 600_000,
            max_body: 0,
        };
        let r = self.try_execute(&req, &mut sink).map(|(s, _)| s);
        if r.is_err() {
            self.conn = None;
        }
        r
    }

    fn try_execute(
        &mut self,
        req: &Request,
        mut sink: impl FnMut(&[u8]) -> Result<()>,
    ) -> Result<(u16, Vec<u8>)> {
        let started = Instant::now();
        let streaming = req.max_body == 0;
        let len = req.body.as_ref().map(|b| b.len().to_string());
        let mut headers: Vec<(&str, &str)> =
            req.headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
        if let Some(l) = &len {
            headers.push(("Content-Length", l));
        }
        let method = match req.method {
            M::Get => Method::Get,
            M::Post => Method::Post,
            M::Patch => Method::Patch,
        };
        let conn = self.connection()?;
        conn.initiate_request(method, &req.url, &headers)?;
        if let Some(body) = &req.body {
            conn.write_all(body.as_bytes())?;
        }
        conn.initiate_response()?;
        let status = conn.status();
        let mut body = Vec::new();
        let mut buf = [0u8; 2048];
        loop {
            let n = conn.read(&mut buf)?;
            if n == 0 {
                break;
            }
            if streaming {
                sink(&buf[..n])?;
            } else {
                if body.len() + n > req.max_body {
                    anyhow::bail!("response larger than {} bytes", req.max_body);
                }
                // Parsing needs about as much again. Refusing keeps the last
                // scene up; running out reboots into the same download.
                // SAFETY: plain heap query.
                let free = unsafe { esp_idf_svc::sys::heap_caps_get_free_size(esp_idf_svc::sys::MALLOC_CAP_8BIT) };
                if free < body.len() + HEAP_RESERVE || body.try_reserve(n).is_err() {
                    anyhow::bail!("response too large for the free memory ({free} bytes left)");
                }
                body.extend_from_slice(&buf[..n]);
            }
            if started.elapsed().as_millis() > u128::from(req.timeout_ms) {
                anyhow::bail!("request exceeded {} ms", req.timeout_ms);
            }
        }
        Ok((status, body))
    }
}

/// Settings persisted in NVS namespace `led`.
pub struct Settings {
    nvs: EspNvs<NvsDefault>,
}

#[derive(Clone, Debug, Default)]
pub struct Stored {
    pub ssid: Option<String>,
    pub password: String,
    pub panel: Option<String>,
}

impl Settings {
    pub fn open(part: EspDefaultNvsPartition) -> Result<Self> {
        Ok(Self { nvs: EspNvs::new(part, "led", true)? })
    }

    fn get(&self, key: &str) -> Option<String> {
        let mut buf = [0u8; 128];
        self.nvs.get_str(key, &mut buf).ok().flatten().map(str::to_string)
    }

    pub fn load(&self) -> Stored {
        Stored {
            ssid: self.get("ssid").filter(|s| !s.is_empty()),
            password: self.get("pass").unwrap_or_default(),
            panel: self.get("panel").filter(|s| !s.is_empty()),
        }
    }

    /// Keep a compiled-in panel name: release images carry none, so an
    /// update would otherwise forget it.
    pub fn save_panel(&self, name: &str) -> Result<()> {
        Ok(self.nvs.set_str("panel", name)?)
    }

    /// The last version an update installed, whether or not it stuck.
    pub fn attempted_update(&self) -> Option<String> {
        self.get("ota_tried")
    }

    pub fn set_attempted_update(&self, version: &str) -> Result<()> {
        Ok(self.nvs.set_str("ota_tried", version)?)
    }

    pub fn save(&self, c: &fw_core::provision::Credentials) -> Result<()> {
        self.nvs.set_str("ssid", &c.ssid)?;
        self.nvs.set_str("pass", &c.password)?;
        if let Some(p) = &c.panel {
            self.nvs.set_str("panel", p)?;
        }
        Ok(())
    }
}
