#![warn(clippy::all)]
#![warn(clippy::pedantic)]
#![warn(clippy::cargo)]

use std::{path::PathBuf, sync::Arc};

use clap::Parser;
use parking_lot::RwLock;
use tokio::task::JoinSet;

use led_driver::{
    config,
    display::drive,
    live,
    sink::{MatrixSink, TerminalMatrixSink},
    state::{self, State},
    telemetry,
};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, Layer};

/// LED driver for the Raspberry Pi.
#[derive(Parser)]
#[clap(author, version, about, long_about = None)]
struct Args {
    /// The configuration file path for the LED driver.
    #[clap(long, value_parser, default_value = "/usr/local/etc/led/config.toml")]
    config: PathBuf,

    /// Render to the terminal (ANSI half-blocks) instead of the Pi
    /// matrix. Implied when the binary is built without `--features rpi`.
    /// Used by `just dev` for native iteration without flashing an SD.
    #[clap(long)]
    terminal: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    human_panic::setup_panic!();

    let args = Args::parse();

    let config = config::load(&args.config)?;

    let (metrics, otel_log_layer, _telemetry_guard) = telemetry::init(
        config.otel_endpoint.as_deref(),
        config.otel_authorization.as_deref(),
        &config.id,
    )?;

    let (non_blocking, _file_guard) = tracing_appender::non_blocking(
        tracing_appender::rolling::hourly(&config.log_dir, "led.log"),
    );
    // In terminal-sink mode the matrix renders to stdout, so writing
    // human-readable logs to stderr would smear them across the
    // canvas. Send the console layer to a sink (file_layer keeps a
    // record).
    let console_layer = if args.terminal {
        None
    } else {
        Some(
            tracing_subscriber::fmt::layer()
                .with_writer(std::io::stderr)
                .with_ansi(true)
                .with_filter(
                    tracing_subscriber::EnvFilter::try_from_default_env()
                        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
                ),
        )
    };
    let file_layer = tracing_subscriber::fmt::layer()
        .with_writer(non_blocking)
        .with_ansi(false)
        .with_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        );
    tracing_subscriber::registry()
        .with(console_layer)
        .with(file_layer)
        .with(otel_log_layer)
        .init();

    tracing::info!("Setting up configuration...");
    let sink = build_sink(args.terminal, config.color_order.as_deref(), &config.matrix)?;

    tracing::info!("Initializing state...");
    let state = Arc::new(RwLock::new(State::default()));

    tracing::info!("Spawning tasks...");
    let mut tasks = JoinSet::new();
    // Reactions / doodles: realtime task → render thread.
    let (live_tx, live_rx) = live::channel();
    // The render loop is blocking and never yields: give it its own OS
    // thread rather than an async worker (the Zero W's single core gets
    // a single worker, which it would otherwise monopolize).
    {
        let state = state.clone();
        let metrics = metrics.clone();
        tasks.spawn_blocking(move || drive(sink, &state, &metrics, &live_rx));
    }
    tasks.spawn(async move {
        state::sync(
            config.id,
            config.supabase_url,
            config.supabase_anon_key,
            state,
            metrics,
            live_tx,
        )
        .await
    });

    tracing::info!("Waiting for tasks...");
    while let Some(result) = tasks.join_next().await {
        result??;
    }

    Ok(())
}

/// Pick the output backend. `--terminal` always wins (native dev).
/// Otherwise the running board decides: Pi 5 → RP1 PIO, everything
/// else → BCM register mmap (`rpi-led-panel`). The relevant backend
/// must be compiled in (`rpi` / `rpi5` features); a board with no
/// matching backend fails loudly with an actionable message.
fn build_sink(
    terminal: bool,
    color_order: Option<&str>,
    tuning: &config::MatrixTuning,
) -> anyhow::Result<Box<dyn MatrixSink>> {
    if terminal {
        return Ok(Box::new(TerminalMatrixSink::new(64, 64, 30.0)));
    }
    let order =
        led_driver::color_order::from_config(color_order).map_err(|e| anyhow::anyhow!(e))?;
    match led_driver::model::detect() {
        led_driver::model::PiModel::Pi5 => build_rp1_sink(order),
        led_driver::model::PiModel::Bcm => build_bcm_sink(order, tuning),
    }
}

#[cfg(feature = "rpi")]
fn build_bcm_sink(
    order: led_driver::color_order::ColorOrder,
    tuning: &config::MatrixTuning,
) -> anyhow::Result<Box<dyn MatrixSink>> {
    use led_driver::sink::RpiMatrixSink;
    use rpi_led_panel::RGBMatrixConfig;
    let defaults = RGBMatrixConfig::default();
    let tuning = tuning.clamped();
    // Unset knobs keep rpi-led-panel's defaults, so existing configs
    // behave exactly as before.
    let matrix_config = RGBMatrixConfig {
        led_sequence: order.into(),
        pwm_bits: tuning.pwm_bits.unwrap_or(defaults.pwm_bits),
        pwm_lsb_nanoseconds: tuning
            .pwm_lsb_nanoseconds
            .unwrap_or(defaults.pwm_lsb_nanoseconds),
        dither_bits: tuning.dither_bits.unwrap_or(defaults.dither_bits),
        refresh_rate: tuning.refresh_rate.unwrap_or(defaults.refresh_rate),
        ..defaults
    };
    tracing::info!(
        pwm_bits = matrix_config.pwm_bits,
        pwm_lsb_ns = matrix_config.pwm_lsb_nanoseconds,
        dither_bits = matrix_config.dither_bits,
        refresh_rate = matrix_config.refresh_rate,
        "BCM matrix timing"
    );
    Ok(Box::new(RpiMatrixSink::new(matrix_config)?))
}

#[cfg(not(feature = "rpi"))]
fn build_bcm_sink(
    _order: led_driver::color_order::ColorOrder,
    _tuning: &config::MatrixTuning,
) -> anyhow::Result<Box<dyn MatrixSink>> {
    anyhow::bail!(
        "this board uses the BCM GPIO backend but the binary was built without the \
         `rpi` feature; rebuild with `--features rpi` or run with `--terminal`"
    )
}

#[cfg(feature = "rpi5")]
fn build_rp1_sink(
    order: led_driver::color_order::ColorOrder,
) -> anyhow::Result<Box<dyn MatrixSink>> {
    use led_driver::sink::Rp1PioSink;
    Ok(Box::new(Rp1PioSink::new(64, 64, order)?))
}

#[cfg(not(feature = "rpi5"))]
fn build_rp1_sink(
    _order: led_driver::color_order::ColorOrder,
) -> anyhow::Result<Box<dyn MatrixSink>> {
    anyhow::bail!(
        "detected a Raspberry Pi 5 (RP1 GPIO) but this binary was built without the \
         `rpi5` feature; rebuild with `--features rpi5`"
    )
}
