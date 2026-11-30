//! Controls thread (core 0): polls the encoder/toggle at 1 kHz, reads
//! the USB-C CC lines at 20 Hz, drives the status LED.

use std::sync::atomic::Ordering;
use std::sync::mpsc::SyncSender;
use std::sync::Arc;
use std::time::Duration;

use esp_idf_svc::sys;
use fw_core::{
    controls::{Controls, Gesture, Sample},
    gamma::step_brightness,
    pins::{adc1_channel, Board, StatusLedKind},
    power::{budget_ma, BudgetConfig, CcDebouncer},
    scene::next_cycle_mode,
    status,
    sync::Patch,
};

use crate::shared::{now_ms, Shared};

extern "C" {
    fn status_ws2812_init(gpio: i32) -> sys::esp_err_t;
    fn status_ws2812_set(r: u8, g: u8, b: u8) -> sys::esp_err_t;
}

pub struct ControlsConfig {
    pub board: Board,
    pub budget: BudgetConfig,
    pub encoder_steps: u8,
    /// No Supabase: knob cycles local modes only.
    pub offline: bool,
}

fn input(gpio: u8) {
    let cfg = sys::gpio_config_t {
        pin_bit_mask: 1u64 << gpio,
        mode: sys::gpio_mode_t_GPIO_MODE_INPUT,
        pull_up_en: sys::gpio_pullup_t_GPIO_PULLUP_ENABLE,
        pull_down_en: sys::gpio_pulldown_t_GPIO_PULLDOWN_DISABLE,
        intr_type: sys::gpio_int_type_t_GPIO_INTR_DISABLE,
    };
    // SAFETY: valid config for an existing GPIO (checked by fw-core tests).
    unsafe { sys::gpio_config(&cfg) };
}

fn level(gpio: u8) -> bool {
    // SAFETY: plain register read.
    unsafe { sys::gpio_get_level(i32::from(gpio)) != 0 }
}

/// ADC1 oneshot + curve-fitting calibration for the CC pins.
struct CcSense {
    unit: sys::adc_oneshot_unit_handle_t,
    chans: [(sys::adc_channel_t, sys::adc_cali_handle_t); 2],
}

impl CcSense {
    fn new(cc1: u8, cc2: u8) -> Option<Self> {
        let mut unit = core::ptr::null_mut();
        let init = sys::adc_oneshot_unit_init_cfg_t {
            unit_id: sys::adc_unit_t_ADC_UNIT_1,
            ..Default::default()
        };
        // SAFETY: FFI with valid pointers.
        if unsafe { sys::adc_oneshot_new_unit(&init, &mut unit) } != sys::ESP_OK {
            return None;
        }
        let mut chans = [(0, core::ptr::null_mut()); 2];
        for (slot, gpio) in chans.iter_mut().zip([cc1, cc2]) {
            let ch = sys::adc_channel_t::from(adc1_channel(gpio)?);
            let cfg = sys::adc_oneshot_chan_cfg_t {
                atten: sys::adc_atten_t_ADC_ATTEN_DB_12,
                bitwidth: sys::adc_bitwidth_t_ADC_BITWIDTH_DEFAULT,
            };
            // SAFETY: FFI with valid pointers.
            unsafe { sys::adc_oneshot_config_channel(unit, ch, &cfg) };
            let cali_cfg = sys::adc_cali_curve_fitting_config_t {
                unit_id: sys::adc_unit_t_ADC_UNIT_1,
                chan: ch,
                atten: sys::adc_atten_t_ADC_ATTEN_DB_12,
                bitwidth: sys::adc_bitwidth_t_ADC_BITWIDTH_DEFAULT,
            };
            let mut cali = core::ptr::null_mut();
            // SAFETY: FFI with valid pointers.
            unsafe { sys::adc_cali_create_scheme_curve_fitting(&cali_cfg, &mut cali) };
            *slot = (ch, cali);
        }
        Some(Self { unit, chans })
    }

    fn read_mv(&self) -> (u32, u32) {
        let mut out = [0u32; 2];
        for (o, (ch, cali)) in out.iter_mut().zip(self.chans) {
            let mut raw = 0i32;
            let mut mv = 0i32;
            // SAFETY: FFI with valid handles.
            unsafe {
                sys::adc_oneshot_read(self.unit, ch, &mut raw);
                if cali.is_null() || sys::adc_cali_raw_to_voltage(cali, raw, &mut mv) != sys::ESP_OK {
                    // Uncalibrated fallback: 12-bit over ~3.1 V.
                    mv = raw * 3100 / 4095;
                }
            }
            *o = mv.max(0) as u32;
        }
        (out[0], out[1])
    }
}

enum Led {
    Plain(u8),
    Rgb,
}

impl Led {
    fn new(kind: StatusLedKind, gpio: u8) -> Self {
        match kind {
            StatusLedKind::Plain => {
                // SAFETY: plain GPIO setup.
                unsafe {
                    sys::gpio_reset_pin(i32::from(gpio));
                    sys::gpio_set_direction(i32::from(gpio), sys::gpio_mode_t_GPIO_MODE_OUTPUT);
                }
                Led::Plain(gpio)
            }
            StatusLedKind::Ws2812 => {
                // SAFETY: FFI into the shim.
                if unsafe { status_ws2812_init(i32::from(gpio)) } != sys::ESP_OK {
                    log::warn!("status LED (WS2812 on GPIO{gpio}) init failed");
                }
                Led::Rgb
            }
        }
    }

    /// Called every ms; plain LEDs get 100 Hz software PWM.
    fn drive(&self, out: status::Output, t_ms: u64, changed: bool) {
        match self {
            Led::Plain(gpio) => {
                let on = u64::from(out.level) * 10 / 255 > t_ms % 10;
                // SAFETY: GPIO configured as output.
                unsafe { sys::gpio_set_level(i32::from(*gpio), u32::from(on)) };
            }
            Led::Rgb => {
                if changed {
                    let [r, g, b] = out.scaled().map(|c| c / 4); // it's bright
                    // SAFETY: FFI into the shim.
                    unsafe { status_ws2812_set(r, g, b) };
                }
            }
        }
    }
}

pub fn run(shared: Arc<Shared>, patch_tx: SyncSender<Patch>, cfg: ControlsConfig) {
    let pins = cfg.board.pins;
    for g in [pins.enc_a, pins.enc_b, pins.enc_sw, pins.toggle] {
        input(g);
    }
    let sample = || Sample {
        enc_a: level(pins.enc_a),
        enc_b: level(pins.enc_b),
        enc_sw: level(pins.enc_sw),
        toggle: level(pins.toggle),
    };
    let mut controls = Controls::new(sample(), cfg.encoder_steps);
    let cc = if cfg.board.has_cc_sense { CcSense::new(pins.cc1, pins.cc2) } else { None };
    let mut debounce = CcDebouncer::new(4);
    let mut last_cc = None;
    let led = Led::new(cfg.board.status_led, pins.status_led);
    let mut last_led = None;
    let mut gestures = Vec::new();
    let mut offline_mode = 0usize;
    // Offline image with no knob wired: walk the patterns and scenes on
    // its own (every 8 s) until the knob is first touched.
    let mut demo_at = match option_env!("LED_OFFLINE_HOLD") {
        Some(p) if !p.is_empty() => None,
        _ => Some(now_ms() + 8_000),
    };
    let mut cc_at = 0u64;

    loop {
        let now = now_ms();
        gestures.clear();
        controls.sample(sample(), now, &mut gestures);
        for g in gestures.drain(..) {
            log::info!("control: {g:?}");
            if let Gesture::SetupPress = g {
                shared.want_setup.store(true, Ordering::Relaxed);
                continue;
            }
            if cfg.offline {
                if !matches!(g, Gesture::Toggle(_)) {
                    demo_at = None;
                }
                offline_gesture(&shared, g, &mut offline_mode);
                continue;
            }
            let (mode, brightness, _is_off, paused) = shared.snapshot_mode_and_brightness();
            let patch = match g {
                Gesture::Turn(n) => Patch { brightness: Some(step_brightness(brightness, n)), ..Patch::default() },
                Gesture::ShortPress => {
                    let next = next_cycle_mode(&mode);
                    let raw = shared.configs.lock().unwrap().get(next).cloned().unwrap_or_else(|| "{}".into());
                    Patch { mode: Some((next.to_string(), raw)), ..Patch::default() }
                }
                Gesture::LongPress => Patch { is_paused: Some(!paused), ..Patch::default() },
                Gesture::Toggle(on) => Patch { is_off: Some(!on), ..Patch::default() },
                Gesture::SetupPress => unreachable!(),
            };
            shared.local_change(&patch, now);
            if patch_tx.try_send(patch).is_err() {
                log::warn!("control write dropped: sync backlog");
            }
        }

        if now.saturating_sub(cc_at) >= 50 {
            cc_at = now;
            if let Some(cc) = &cc {
                let (a, b) = cc.read_mv();
                let stable = debounce.feed(a, b);
                if stable != last_cc {
                    let ma = budget_ma(&cfg.budget, stable);
                    log::info!(
                        "USB-C: CC1 {a} mV, CC2 {b} mV -> {} ({ma} mA budget)",
                        stable.map_or("?", |s| s.label())
                    );
                    shared.budget_ma.store(ma, Ordering::Relaxed);
                    last_cc = stable;
                }
            }
        }

        // The offline bring-up image never connects, so "connecting" would
        // blink forever; show a dim steady cyan instead.
        if let (true, Some(at)) = (cfg.offline, demo_at) {
            if now >= at {
                offline_gesture(&shared, Gesture::ShortPress, &mut offline_mode);
                log::info!("demo: next pattern/scene ({offline_mode})");
                demo_at = Some(now + 8_000);
            }
        }

        let out = if cfg.offline {
            status::Output { level: 40, rgb: [0, 200, 255] }
        } else {
            status::output(shared.status(), now)
        };
        led.drive(out, now, last_led != Some(out));
        last_led = Some(out);

        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Bring-up without a network: the knob walks through the test
/// patterns and every scene, turning adjusts brightness locally.
fn offline_gesture(shared: &Shared, g: Gesture, idx: &mut usize) {
    const TESTS: [&str; 3] = [
        "{\"pattern\":\"ColorBars\"}",
        "{\"pattern\":\"Gradient\"}",
        "{\"pattern\":\"Checkerboard\"}",
    ];
    match g {
        Gesture::ShortPress => {
            *idx += 1;
            let modes = fw_core::scene::MODES;
            let n = TESTS.len() + modes.len();
            let i = *idx % n;
            if i < TESTS.len() {
                shared.set_local_mode("test", Some(TESTS[i]));
            } else {
                shared.set_local_mode(modes[i - TESTS.len()], None);
            }
        }
        Gesture::Turn(n) => {
            let mut p = shared.panel.lock().unwrap();
            p.brightness = step_brightness(p.brightness, n);
            p.version = p.version.wrapping_add(1);
        }
        Gesture::Toggle(on) => {
            let mut p = shared.panel.lock().unwrap();
            p.is_off = !on;
            p.version = p.version.wrapping_add(1);
        }
        Gesture::LongPress => {
            let mut p = shared.panel.lock().unwrap();
            p.view.is_paused = !p.view.is_paused;
            p.version = p.version.wrapping_add(1);
        }
        Gesture::SetupPress => {}
    }
}
