//! Hardware-independent core of the ESP32-S3 panel firmware.
//!
//! Everything that isn't register poking lives here so it can be unit
//! tested on the host with plain `cargo test`: the HUB75 bit-plane
//! encoder, gamma / brightness / current-cap math, USB-C CC
//! classification, the rotary-encoder state machine, the Supabase sync
//! state machine and its wire formats, Realtime frame handling, OTA
//! manifest verification, and Wi-Fi provisioning parsing.
//!
//! Nothing here reads a clock, a random number generator or a
//! peripheral. Time comes in as integer milliseconds (monotonic) or as a
//! Unix timestamp (wall clock), so the same code runs bit-identically
//! on x86 and on the ESP32-S3 (`xtensa-esp32s3-espidf`).

pub mod controls;
pub mod gamma;
pub mod hub75;
pub mod live;
pub mod ota;
pub mod pins;
pub mod power;
pub mod provision;
pub mod realtime;
pub mod scene;
pub mod selftest;
pub mod status;
pub mod sync;
pub mod time;

/// Lockstep workspace version this firmware was built from.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What the firmware writes to `panels.driver_version`: `fw-<version>`,
/// so the dash can tell ESP32 panels from Pi drivers (bare version).
#[must_use]
pub fn driver_version() -> String {
    format!("fw-{VERSION}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn driver_version_is_prefixed() {
        let v = super::driver_version();
        assert!(v.starts_with("fw-"));
        assert!(crate::ota::Version::parse(&v).is_some());
    }
}
