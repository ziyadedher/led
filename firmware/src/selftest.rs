//! Power-on self-test, run by the offline image. What the results mean is
//! decided in fw_core::selftest; this does the measuring.

use anyhow::Result;
use display_core::text::Rgb;
use esp_idf_svc::{
    eventloop::EspSystemEventLoop,
    hal::modem::Modem,
    nvs::EspDefaultNvsPartition,
    sys,
    wifi::{BlockingWifi, ClientConfiguration, Configuration, EspWifi},
};
use fw_core::{
    pins::Board,
    scene::notice,
    selftest::{check_pins, check_psram, check_radio, PinIo, Report},
};

use crate::shared::Shared;

struct Gpio;

impl Gpio {
    fn configure(gpio: u8, mode: sys::gpio_mode_t) {
        let cfg = sys::gpio_config_t {
            pin_bit_mask: 1u64 << gpio,
            mode,
            pull_up_en: sys::gpio_pullup_t_GPIO_PULLUP_ENABLE,
            pull_down_en: sys::gpio_pulldown_t_GPIO_PULLDOWN_DISABLE,
            intr_type: sys::gpio_int_type_t_GPIO_INTR_DISABLE,
        };
        // SAFETY: valid config for an existing GPIO (checked by fw-core tests).
        unsafe { sys::gpio_config(&cfg) };
    }
}

impl PinIo for Gpio {
    fn release(&mut self, gpio: u8) {
        Self::configure(gpio, sys::gpio_mode_t_GPIO_MODE_INPUT);
    }

    fn drive(&mut self, gpio: u8, level: bool) {
        // SAFETY: plain register write; set before enabling the output.
        unsafe { sys::gpio_set_level(i32::from(gpio), u32::from(level)) };
        Self::configure(gpio, sys::gpio_mode_t_GPIO_MODE_INPUT_OUTPUT);
    }

    fn read(&mut self, gpio: u8) -> bool {
        // SAFETY: busy-wait for the pull-up (~45 k) to charge the line,
        // then a plain register read.
        unsafe {
            sys::esp_rom_delay_us(20);
            sys::gpio_get_level(i32::from(gpio)) != 0
        }
    }
}

/// Solder check of the panel lines. Run before anything drives them.
pub fn panel_lines(board: &Board, report: &mut Report) {
    let pins: Vec<(&str, u8)> = board.pins.hub75.table().iter().map(|&(n, g, _)| (n, g)).collect();
    let faults = check_pins(&pins, &mut Gpio);
    for &(_, gpio) in &pins {
        // SAFETY: plain FFI on existing GPIOs.
        unsafe { sys::gpio_reset_pin(i32::from(gpio)) };
    }
    report.add("panel lines", if faults.is_empty() { Ok("no shorts".into()) } else { Err(faults.join("; ")) });
}

/// Everything that doesn't touch the panel lines; shows the verdict.
pub fn rest(
    board: &Board,
    report: &mut Report,
    modem: Modem<'static>,
    sysloop: EspSystemEventLoop,
    nvs: EspDefaultNvsPartition,
    shared: &Shared,
) {
    // SAFETY: plain heap query.
    let kib = unsafe { sys::heap_caps_get_total_size(sys::MALLOC_CAP_SPIRAM) } / 1024;
    report.add("PSRAM", check_psram(kib, board.psram_mib, kib == 0 || psram_holds_data()));
    report.add(
        "Wi-Fi",
        scan(modem, sysloop, nvs)
            .map_err(|e| format!("radio didn't start: {e}"))
            .and_then(|(n, dbm)| check_radio(n, dbm)),
    );

    for line in report.lines() {
        log::info!("{line}");
    }
    let (title, color) = if report.passed() {
        ("SELF-TEST OK", Rgb { r: 0x40, g: 0xff, b: 0x60 })
    } else {
        ("TEST FAILED", Rgb { r: 0xff, g: 0x30, b: 0x20 })
    };
    let lines = [vec![title], report.failed()].concat();
    shared.set_local_mode("text", None);
    shared.edit_panel(|p| p.view.entries = notice(&lines, color).into());
}

/// Write and read back an address-dependent pattern over 1 MB, more than
/// the cache holds, so it really goes to the chip.
fn psram_holds_data() -> bool {
    const WORDS: usize = 256 * 1024;
    // SAFETY: allocation checked for null, used within its size, freed.
    unsafe {
        let p = sys::heap_caps_malloc(WORDS * 4, sys::MALLOC_CAP_SPIRAM).cast::<u32>();
        if p.is_null() {
            return false;
        }
        let pattern = |i: usize| (i as u32).wrapping_mul(0x9e37_79b9) ^ 0xa5a5_5a5a;
        for i in 0..WORDS {
            p.add(i).write_volatile(pattern(i));
        }
        let ok = (0..WORDS).all(|i| p.add(i).read_volatile() == pattern(i));
        sys::heap_caps_free(p.cast());
        ok
    }
}

fn scan(modem: Modem<'static>, sysloop: EspSystemEventLoop, nvs: EspDefaultNvsPartition) -> Result<(usize, i8)> {
    let mut wifi = BlockingWifi::wrap(EspWifi::new(modem, sysloop.clone(), Some(nvs))?, sysloop)?;
    wifi.set_configuration(&Configuration::Client(ClientConfiguration::default()))?;
    wifi.start()?;
    let aps = wifi.scan()?;
    wifi.stop()?;
    Ok((aps.len(), aps.iter().map(|a| a.signal_strength).max().unwrap_or(i8::MIN)))
}
