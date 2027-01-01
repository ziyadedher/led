//! The firmware's pin map: the ONE place GPIO numbers live.
//!
//! [`REV0_1`] mirrors the `GPIO` constant at the top of
//! `hardware/controller/index.circuit.tsx` (branch `hw/controller-rev0.1`).
//! The board was laid out so its HUB75 map matches the
//! ESP32-S3-DevKitC-1 jumper prototype, so one map covers both; what
//! differs between the two is captured in [`Board`] (status LED type,
//! whether the USB-C CC lines are wired to the ADC).
//!
//! When the board's pin map changes, edit [`REV0_1`] and nothing else;
//! `cargo test -p fw-core` re-checks the map against the S3's
//! reserved pins.

/// HUB75 signals, as ESP32-S3 GPIO numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hub75Pins {
    pub r1: u8,
    pub g1: u8,
    pub b1: u8,
    pub r2: u8,
    pub g2: u8,
    pub b2: u8,
    pub a: u8,
    pub b: u8,
    pub c: u8,
    pub d: u8,
    pub e: u8,
    pub clk: u8,
    pub lat: u8,
    pub oe: u8,
}

impl Hub75Pins {
    /// GPIO for each LCD_CAM data line `D0..D15`, `None` for unused
    /// lines. The order is the bit layout of every DMA word, see
    /// [`crate::hub75::bits`]. CLK is not a data line: it is the i8080
    /// write strobe (LCD_PCLK).
    #[must_use]
    pub fn data_lines(&self) -> [Option<u8>; 16] {
        let mut out = [None; 16];
        out[0] = Some(self.r1);
        out[1] = Some(self.g1);
        out[2] = Some(self.b1);
        out[3] = Some(self.r2);
        out[4] = Some(self.g2);
        out[5] = Some(self.b2);
        out[6] = Some(self.a);
        out[7] = Some(self.b);
        out[8] = Some(self.c);
        out[9] = Some(self.d);
        out[10] = Some(self.e);
        out[11] = Some(self.lat);
        out[12] = Some(self.oe);
        out
    }

    /// `(signal name, gpio, HUB75 IDC pin)` for docs and the boot log.
    #[must_use]
    pub fn table(&self) -> [(&'static str, u8, u8); 14] {
        [
            ("R1", self.r1, 1),
            ("G1", self.g1, 2),
            ("B1", self.b1, 3),
            ("R2", self.r2, 5),
            ("G2", self.g2, 6),
            ("B2", self.b2, 7),
            ("E", self.e, 8),
            ("A", self.a, 9),
            ("B", self.b, 10),
            ("C", self.c, 11),
            ("D", self.d, 12),
            ("CLK", self.clk, 13),
            ("LAT", self.lat, 14),
            ("OE", self.oe, 15),
        ]
    }
}

/// Every GPIO the firmware touches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinMap {
    pub hub75: Hub75Pins,
    /// Rotary encoder quadrature A/B and its push switch (active low).
    pub enc_a: u8,
    pub enc_b: u8,
    pub enc_sw: u8,
    /// Display on/off toggle switch (active low = on).
    pub toggle: u8,
    pub status_led: u8,
    /// USB-C CC1/CC2 sense, ADC1 channels (ADC2 is unusable with Wi-Fi).
    pub cc1: u8,
    pub cc2: u8,
}

/// Controller board rev 0.1 (== the DevKitC jumper prototype for HUB75).
pub const REV0_1: PinMap = PinMap {
    hub75: Hub75Pins {
        r1: 4,
        g1: 5,
        b1: 6,
        r2: 7,
        g2: 15,
        b2: 16,
        a: 17,
        b: 18,
        c: 8,
        d: 9,
        e: 48,
        clk: 11,
        lat: 12,
        oe: 13,
    },
    toggle: 14,
    enc_a: 39,
    enc_b: 42,
    enc_sw: 41,
    cc1: 2,
    cc2: 10,
    status_led: 38,
};

/// How the status LED is driven.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusLedKind {
    /// Plain LED through a resistor (controller board: green LED1).
    Plain,
    /// WS2812 RGB LED (DevKitC-1 v1.1 has one on GPIO38).
    Ws2812,
}

/// A hardware target: pin map plus the few things that differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Board {
    pub name: &'static str,
    pub pins: PinMap,
    pub status_led: StatusLedKind,
    /// CC1/CC2 are wired to the ADC. On the DevKit they're not (its
    /// USB-C ports have their own Rd and nothing reaches a GPIO), so the
    /// power budget comes from configuration instead.
    pub has_cc_sense: bool,
    /// PSRAM it must have, for the self-test (`None`: DevKits vary).
    pub psram_mib: Option<usize>,
}

pub const BOARD_REV0_1: Board = Board {
    name: "controller-rev0.1",
    pins: REV0_1,
    status_led: StatusLedKind::Plain,
    has_cc_sense: true,
    psram_mib: Some(8),
};

pub const BOARD_DEVKITC: Board = Board {
    name: "devkitc-1",
    pins: REV0_1,
    status_led: StatusLedKind::Ws2812,
    has_cc_sense: false,
    psram_mib: None,
};

/// DevKitC-1 v1.0: its RGB LED sits on GPIO48, which the main map uses
/// for HUB75 E (the LED latches random colours from the E line). On this
/// board E moves to GPIO21 and the status LED is the RGB LED on GPIO48.
/// (`IDC pin 8` / Bonnet header pin 18 then gets a jumper from GPIO21.)
pub const BOARD_DEVKITC_V1_0: Board = Board {
    name: "devkitc-1-v1.0",
    pins: PinMap {
        hub75: Hub75Pins { e: 21, ..REV0_1.hub75 },
        status_led: 48,
        ..REV0_1
    },
    status_led: StatusLedKind::Ws2812,
    has_cc_sense: false,
    psram_mib: None,
};

impl Board {
    /// Board by name (`LED_BOARD` at build time).
    #[must_use]
    pub fn by_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "devkitc" | "devkitc-1" | "devkit" => Some(BOARD_DEVKITC),
            "devkitc-v1.0" | "devkitc-1-v1.0" | "devkit-v1.0" => Some(BOARD_DEVKITC_V1_0),
            "rev0.1" | "controller-rev0.1" | "board" => Some(BOARD_REV0_1),
            _ => None,
        }
    }
}

impl PinMap {
    /// All pins with a label, for the reserved/duplicate checks.
    #[must_use]
    pub fn all(&self) -> Vec<(&'static str, u8)> {
        let mut v: Vec<(&'static str, u8)> =
            self.hub75.table().iter().map(|&(n, g, _)| (n, g)).collect();
        v.extend([
            ("enc_a", self.enc_a),
            ("enc_b", self.enc_b),
            ("enc_sw", self.enc_sw),
            ("toggle", self.toggle),
            ("status_led", self.status_led),
            ("cc1", self.cc1),
            ("cc2", self.cc2),
        ]);
        v
    }
}

/// ADC1 channel of a GPIO on the ESP32-S3 (GPIO1..=10 → CH0..=9).
#[must_use]
pub fn adc1_channel(gpio: u8) -> Option<u8> {
    (1..=10).contains(&gpio).then(|| gpio - 1)
}

/// Why a GPIO can't be used on an ESP32-S3-WROOM-1 N16R8.
#[must_use]
pub fn reserved_reason(gpio: u8) -> Option<&'static str> {
    match gpio {
        0 | 3 | 45 | 46 => Some("strapping pin"),
        19 | 20 => Some("native USB D-/D+"),
        22..=25 => Some("does not exist on the S3"),
        26..=32 => Some("SPI flash"),
        33..=37 => Some("octal PSRAM (R8 modules)"),
        43 | 44 => Some("UART0 console"),
        49.. => Some("does not exist on the S3"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn rev0_1_has_no_duplicate_or_reserved_pins() {
        let all = REV0_1.all();
        let mut seen = HashSet::new();
        for (name, gpio) in &all {
            assert!(seen.insert(*gpio), "{name}: GPIO{gpio} assigned twice");
            assert_eq!(reserved_reason(*gpio), None, "{name}: GPIO{gpio} is reserved");
        }
    }

    #[test]
    fn cc_sense_is_on_adc1() {
        for gpio in [REV0_1.cc1, REV0_1.cc2] {
            assert!(adc1_channel(gpio).is_some(), "GPIO{gpio} is not ADC1");
        }
        assert_eq!(adc1_channel(2), Some(1));
        assert_eq!(adc1_channel(10), Some(9));
        assert_eq!(adc1_channel(11), None);
    }

    #[test]
    fn data_lines_cover_every_hub75_signal_but_clk() {
        let lines: Vec<u8> = REV0_1.hub75.data_lines().iter().flatten().copied().collect();
        assert_eq!(lines.len(), 13);
        assert!(!lines.contains(&REV0_1.hub75.clk));
        // Matches the bit constants the encoder uses.
        let d = REV0_1.hub75.data_lines();
        assert_eq!(d[crate::hub75::bits::OE_N.trailing_zeros() as usize], Some(REV0_1.hub75.oe));
        assert_eq!(d[crate::hub75::bits::LAT.trailing_zeros() as usize], Some(REV0_1.hub75.lat));
        assert_eq!(d[crate::hub75::bits::ADDR_SHIFT as usize], Some(REV0_1.hub75.a));
    }

    #[test]
    fn hub75_idc_pins_are_the_standard_layout() {
        let idc: Vec<u8> = REV0_1.hub75.table().iter().map(|t| t.2).collect();
        // 4 and 16 are GND on a standard 2x8 HUB75 header.
        assert!(!idc.contains(&4) && !idc.contains(&16));
        let unique: HashSet<u8> = idc.iter().copied().collect();
        assert_eq!(unique.len(), 14);
    }

    #[test]
    fn boards_by_name() {
        assert_eq!(Board::by_name("DevKitC"), Some(BOARD_DEVKITC));
        assert_eq!(Board::by_name("rev0.1"), Some(BOARD_REV0_1));
        assert_eq!(Board::by_name("nope"), None);
        assert_eq!(Board::by_name("devkitc-v1.0"), Some(BOARD_DEVKITC_V1_0));
        let v10 = BOARD_DEVKITC_V1_0.pins;
        assert_eq!(v10.hub75.e, 21);
        assert_eq!(v10.status_led, 48);
        let all = v10.all();
        for (i, (n, g)) in all.iter().enumerate() {
            assert!(reserved_reason(*g).is_none(), "{n} on reserved GPIO{g}");
            assert!(all[i + 1..].iter().all(|(_, h)| h != g), "{n}: GPIO{g} used twice");
        }
        assert_eq!(BOARD_DEVKITC.pins, BOARD_REV0_1.pins);
    }
}
