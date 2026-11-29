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

impl MatrixTuning {
    /// Accepted range for each knob. Out-of-range values aren't
    /// caught by `rpi-led-panel`: `pwm_bits` outside 1..=11 yields
    /// empty bit-plane ranges (a silently black panel, or an underflow
    /// panic in debug), and a huge LSB time or zero refresh rate makes
    /// the refresh thread busy-wait the Zero W's only core.
    pub const PWM_BITS: std::ops::RangeInclusive<usize> = 1..=11;
    pub const PWM_LSB_NANOSECONDS: std::ops::RangeInclusive<u32> = 50..=3000;
    pub const DITHER_BITS: std::ops::RangeInclusive<usize> = 0..=2;
    pub const REFRESH_RATE: std::ops::RangeInclusive<usize> = 1..=1000;

    /// Clamp every set knob into its accepted range, logging a warning
    /// with the value actually used for anything that was out of range.
    #[must_use]
    pub fn clamped(&self) -> Self {
        fn clamp<T: Copy + Ord + std::fmt::Display>(
            name: &str,
            value: Option<T>,
            range: &std::ops::RangeInclusive<T>,
        ) -> Option<T> {
            let v = value?;
            let used = v.clamp(*range.start(), *range.end());
            if used != v {
                tracing::warn!(
                    "[matrix] {name} = {v} is outside {}..={}; using {used}",
                    range.start(),
                    range.end()
                );
            }
            Some(used)
        }
        Self {
            pwm_bits: clamp("pwm_bits", self.pwm_bits, &Self::PWM_BITS),
            pwm_lsb_nanoseconds: clamp(
                "pwm_lsb_nanoseconds",
                self.pwm_lsb_nanoseconds,
                &Self::PWM_LSB_NANOSECONDS,
            ),
            dither_bits: clamp("dither_bits", self.dither_bits, &Self::DITHER_BITS),
            refresh_rate: clamp("refresh_rate", self.refresh_rate, &Self::REFRESH_RATE),
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_tuning_clamps_out_of_range_values() {
        let t = MatrixTuning {
            pwm_bits: Some(12),
            pwm_lsb_nanoseconds: Some(1_000_000),
            dither_bits: Some(1),
            refresh_rate: Some(0),
        }
        .clamped();
        assert_eq!(t.pwm_bits, Some(11));
        assert_eq!(t.pwm_lsb_nanoseconds, Some(3000));
        assert_eq!(t.dither_bits, Some(1));
        assert_eq!(t.refresh_rate, Some(1));
        assert_eq!(
            MatrixTuning {
                pwm_bits: Some(0),
                ..Default::default()
            }
            .clamped()
            .pwm_bits,
            Some(1)
        );
        // Unset knobs stay unset (library defaults apply).
        assert!(MatrixTuning::default()
            .clamped()
            .pwm_lsb_nanoseconds
            .is_none());
    }
}
