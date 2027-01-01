//! Improv Serial: Wi-Fi setup over the USB console (e.g. from a browser
//! right after flashing). Framing and parsing: fw_core::provision::improv.

use std::sync::{Arc, Mutex};

use esp_idf_svc::sys;
use fw_core::provision::{improv, Credentials};

use crate::net::Settings;
use crate::portal::save_and_reboot;

/// Improv Serial over the USB-Serial-JTAG console.
/// `info`: firmware name, version, chip, panel name.
pub fn run(settings: Arc<Mutex<Settings>>, info: [String; 4], provisioned: bool) {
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
                    let s = if provisioned {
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
