//! Driver configuration loaded from a TOML file at runtime.

use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Errors that can occur loading the driver config.
#[derive(Error, Debug)]
pub enum Error {
    /// Failed to read the configuration file from disk.
    #[error("config IO: {0}")]
    Io(#[from] std::io::Error),
    /// Failed to deserialize the configuration as TOML.
    #[error("config parse: {0}")]
    Parse(#[from] toml::de::Error),
}

/// Driver runtime configuration.
#[derive(Debug, serde::Deserialize)]
pub struct Config {
    /// Panel identifier within the Supabase data plane (the panel `name`).
    pub id: String,

    /// Directory for rolling log files.
    pub log_dir: PathBuf,

    /// Supabase PostgREST endpoint, e.g. `https://<project>.supabase.co/rest/v1`.
    pub supabase_url: String,

    /// Supabase API key (anon role) sent as the `apikey` header.
    pub supabase_anon_key: String,

    /// OTLP/HTTP endpoint for telemetry export, e.g. `http://infra:4318`.
    ///
    /// If absent or empty, telemetry export is disabled and the driver only
    /// logs locally.
    #[serde(default)]
    pub otel_endpoint: Option<String>,

    /// Optional `Authorization` header value sent on every OTLP request.
    /// Required by the HyperDX OTel collector at otel.ziyadedher.com.
    #[serde(default)]
    pub otel_authorization: Option<String>,

    /// LED channel order on the panel hardware. Passed through to
    /// `rpi-led-panel` as the `LedSequence`. Different SMD packages /
    /// bonnet revisions wire R/G/B in different orders; this is the
    /// per-Pi knob that fixes "everything renders with red and blue
    /// swapped".
    ///
    /// Accepted: `RGB` (default) | `RBG` | `GRB` | `GBR` | `BRG` | `BGR`.
    /// Case-insensitive. Unset = `RGB`.
    #[serde(default)]
    pub color_order: Option<String>,

    /// Optional BCM (`rpi-led-panel`) timing overrides, as a
    /// `[matrix]` table. Every key is optional; unset keys keep the
    /// library defaults, so omitting the table changes nothing.
    #[serde(default)]
    pub matrix: MatrixTuning,
}

/// BCM panel timing knobs. The biggest CPU lever on a Pi Zero W:
/// binary-coded modulation busy-waits roughly
/// `(2^pwm_bits - 1) * pwm_lsb_nanoseconds * 32 rows` per refresh —
/// ~8.5 ms at the default 11 bits, more than a 120 Hz frame — while
/// every source pixel is only 8-bit. `pwm_bits = 9` (~2.1 ms) or 8
/// (~1.1 ms) frees most of that core; validate flicker and low-end
/// banding on hardware before rolling out.
#[derive(Debug, Default, Clone, serde::Deserialize)]
pub struct MatrixTuning {
    /// PWM bit depth, 1..=11 (library default 11).
    pub pwm_bits: Option<usize>,
    /// Duration of the least-significant PWM bit (library default 130).
    pub pwm_lsb_nanoseconds: Option<u32>,
    /// Temporal dithering of the low bits, 0..=2 (library default 0).
    pub dither_bits: Option<usize>,
    /// Refresh-rate cap in Hz (library default 120).
    pub refresh_rate: Option<usize>,
}

/// Load configuration from a TOML file.
///
/// # Errors
/// Returns [`Error::Io`] if the file can't be read, or [`Error::Parse`] if it
/// isn't valid TOML / doesn't match the [`Config`] schema.
pub fn load(path: &Path) -> Result<Config, Error> {
    tracing::debug!(path = %path.display(), "Loading configuration");
    let raw = fs::read_to_string(path)?;
    Ok(toml::from_str(&raw)?)
}
