//! Provisioning front ends: the SoftAP portal (HTTP) and Improv Serial
//! on the USB console. Parsing/validation: fw_core::provision.

use std::net::{Ipv4Addr, UdpSocket};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use esp_idf_svc::http::server::{Configuration, EspHttpServer};
use esp_idf_svc::http::Method;
use esp_idf_svc::io::Write;
use esp_idf_svc::sys;
use fw_core::provision::{
    credentials_from_form, dns_reply, improv, join_failure, saved_page, portal_page, Credentials,
};

use crate::net::Settings;

/// Save credentials and reboot into them (simplest correct way to swap
/// the Wi-Fi configuration and restart every network task).
fn save_and_reboot(settings: &Mutex<Settings>, c: &Credentials) -> Result<()> {
    settings.lock().unwrap().save(c)?;
    log::info!("provisioning: saved credentials for {:?}; rebooting", c.ssid);
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(1500));
        // SAFETY: plain FFI.
        unsafe { sys::esp_restart() };
    });
    Ok(())
}

/// Reason code of the last failed join (0 = none), for the portal page.
pub static LAST_DISCONNECT: AtomicU16 = AtomicU16::new(0);

/// Phones currently on the setup network.
pub fn portal_clients() -> i32 {
    let mut list = sys::wifi_sta_list_t::default();
    // SAFETY: FFI with a valid out-pointer; fails harmlessly without an AP.
    if unsafe { sys::esp_wifi_ap_get_sta_list(&mut list) } == sys::ESP_OK {
        list.num
    } else {
        0
    }
}

/// Our address on the setup network.
pub const PORTAL_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 71, 1);

/// DNS for the setup network: every name resolves to the portal. Runs
/// until the reboot that ends setup.
pub fn start_dns() {
    let serve = || -> Result<()> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 53))?;
        let mut buf = [0u8; 512];
        loop {
            let Ok((n, from)) = socket.recv_from(&mut buf) else {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            };
            if let Some(reply) = dns_reply(&buf[..n], PORTAL_IP.octets()) {
                let _ = socket.send_to(&reply, from);
            }
        }
    };
    let spawned = std::thread::Builder::new().stack_size(4096).spawn(move || {
        if let Err(e) = serve() {
            log::warn!("portal: no DNS ({e}); open http://{PORTAL_IP}/ by hand");
        }
    });
    if let Err(e) = spawned {
        log::warn!("portal: DNS thread: {e}");
    }
}

/// Start the portal HTTP server. Keep the returned server alive.
pub fn start_portal(
    settings: Arc<Mutex<Settings>>,
    networks: Vec<String>,
    panel: String,
    ssid: String,
) -> Result<EspHttpServer<'static>> {
    let mut server = EspHttpServer::new(&Configuration {
        stack_size: 8192,
        uri_match_wildcard: true,
        ..Default::default()
    })?;
    let nets = networks.clone();
    let p = panel.clone();
    server.fn_handler("/", Method::Get, move |req| -> Result<()> {
        let failed = join_failure(&ssid, LAST_DISCONNECT.load(Ordering::Relaxed));
        let page = portal_page(&nets, &ssid, &p, failed.as_deref());
        req.into_response(200, None, &[("Content-Type", "text/html; charset=utf-8")])?
            .write_all(page.as_bytes())?;
        Ok(())
    })?;
    let s2 = settings.clone();
    server.fn_handler("/save", Method::Post, move |mut req| -> Result<()> {
        let mut body = vec![0u8; 512];
        let mut n = 0;
        while n < body.len() {
            let r = req.read(&mut body[n..])?;
            if r == 0 {
                break;
            }
            n += r;
        }
        let body = String::from_utf8_lossy(&body[..n]).into_owned();
        let (status, page) = match credentials_from_form(&body) {
            Ok(c) => match save_and_reboot(&s2, &c) {
                Ok(()) => (200, saved_page(&c.ssid)),
                Err(e) => (500, portal_page(&networks, "", &panel, Some(&format!("Couldn't save: {e}")))),
            },
            Err(e) => (400, portal_page(&networks, "", &panel, Some(&format!("Check the form: {e:?}")))),
        };
        req.into_response(status, None, &[("Content-Type", "text/html; charset=utf-8")])?
            .write_all(page.as_bytes())?;
        Ok(())
    })?;
    // Everything else, notably the OS connectivity checks: send it to the
    // form, which is what makes phones open the page by themselves.
    server.fn_handler("/*", Method::Get, |req| -> Result<()> {
        log::info!("portal: redirecting {}", req.uri());
        let to = format!("http://{PORTAL_IP}/");
        // iOS wants a body, or it treats the reply as a dead network.
        req.into_response(302, None, &[("Location", &to), ("Cache-Control", "no-store")])?
            .write_all(b"Panel setup")?;
        Ok(())
    })?;
    Ok(server)
}

/// Improv Serial over the USB-Serial-JTAG console.
pub fn run_improv(settings: Arc<Mutex<Settings>>, info: [String; 4], provisioned: Arc<std::sync::atomic::AtomicBool>) {
    let mut cfg = sys::usb_serial_jtag_driver_config_t {
        tx_buffer_size: 512,
        rx_buffer_size: 512,
    };
    // SAFETY: FFI with a valid config; installing the driver routes
    // console reads through it (writes keep working).
    unsafe {
        if sys::usb_serial_jtag_driver_install(&mut cfg) != sys::ESP_OK {
            log::warn!("improv: USB-Serial-JTAG driver unavailable");
            return;
        }
        sys::esp_vfs_usb_serial_jtag_use_driver();
    }
    let write = |bytes: &[u8]| {
        // SAFETY: FFI; bytes outlive the call.
        unsafe { sys::usb_serial_jtag_write_bytes(bytes.as_ptr().cast(), bytes.len(), 20) };
    };
    let mut parser = improv::Parser::default();
    let mut buf = [0u8; 64];
    loop {
        // SAFETY: FFI; buf is valid for its length.
        let n = unsafe {
            sys::usb_serial_jtag_read_bytes(buf.as_mut_ptr().cast(), buf.len() as u32, 100)
        };
        if n <= 0 {
            continue;
        }
        for p in parser.feed(&buf[..n as usize]) {
            match p {
                improv::Parsed::Invalid => write(&improv::error_state(improv::ERROR_INVALID_RPC)),
                improv::Parsed::Rpc(improv::Rpc::GetState) => {
                    let s = if provisioned.load(std::sync::atomic::Ordering::Relaxed) {
                        improv::STATE_PROVISIONED
                    } else {
                        improv::STATE_READY
                    };
                    write(&improv::current_state(s));
                }
                improv::Parsed::Rpc(improv::Rpc::GetInfo) => {
                    let strs: Vec<&str> = info.iter().map(String::as_str).collect();
                    write(&improv::rpc_result(improv::CMD_GET_INFO, &strs));
                }
                improv::Parsed::Rpc(improv::Rpc::Scan) => {
                    // Scanning needs the Wi-Fi driver (owned elsewhere);
                    // answer with an empty list so clients fall back to
                    // a typed SSID.
                    write(&improv::rpc_result(improv::CMD_SCAN, &[]));
                }
                improv::Parsed::Rpc(improv::Rpc::WifiSettings { ssid, password }) => {
                    write(&improv::current_state(improv::STATE_PROVISIONING));
                    match Credentials::new(&ssid, &password, None) {
                        Ok(c) if save_and_reboot(&settings, &c).is_ok() => {
                            write(&improv::current_state(improv::STATE_PROVISIONED));
                            write(&improv::rpc_result(improv::CMD_WIFI_SETTINGS, &[]));
                        }
                        _ => write(&improv::error_state(improv::ERROR_UNABLE_TO_CONNECT)),
                    }
                }
                improv::Parsed::Rpc(improv::Rpc::Unknown(_)) => {
                    write(&improv::error_state(improv::ERROR_UNKNOWN_RPC));
                }
            }
        }
    }
}
