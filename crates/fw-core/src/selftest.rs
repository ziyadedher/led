//! Power-on self-test for a freshly assembled board: the decisions. The
//! firmware supplies the pin access and measurements.

/// Pin access for [`check_pins`].
pub trait PinIo {
    /// Input with the internal pull-up.
    fn release(&mut self, gpio: u8);
    /// Output at `level`, still readable.
    fn drive(&mut self, gpio: u8, level: bool);
    fn read(&mut self, gpio: u8) -> bool;
}

/// Look for solder faults on `pins` (label, GPIO), which must only connect
/// to high-impedance inputs: a pin that can't be driven is shorted to
/// power or ground; one that follows another is shorted to it. An open
/// joint can't be seen from this side: the panel's colour bars show those.
/// Leaves every pin released. Returns one line per fault.
pub fn check_pins(pins: &[(&str, u8)], io: &mut impl PinIo) -> Vec<String> {
    let mut faults = Vec::new();
    for &(_, gpio) in pins {
        io.release(gpio);
    }
    let held_low: Vec<bool> = pins.iter().map(|&(_, gpio)| !io.read(gpio)).collect();
    for (i, &(name, gpio)) in pins.iter().enumerate() {
        io.drive(gpio, true);
        let high = io.read(gpio);
        io.drive(gpio, false);
        let low = !io.read(gpio);
        match (high, low) {
            (true, true) => {
                // Pairs are found once, from the lower index.
                for (j, &(other, g)) in pins.iter().enumerate().skip(i + 1) {
                    if !held_low[j] && !io.read(g) {
                        faults.push(format!("{name} (GPIO{gpio}) is shorted to {other} (GPIO{g})"));
                    }
                }
                if held_low[i] {
                    faults.push(format!("{name} (GPIO{gpio}) is pulled low by something"));
                }
            }
            (false, _) => faults.push(format!("{name} (GPIO{gpio}) is shorted to ground")),
            (_, false) => faults.push(format!("{name} (GPIO{gpio}) is shorted to power")),
        }
        io.release(gpio);
    }
    faults
}

/// Whether the antenna and radio work, from a scan: (access points seen,
/// strongest signal in dBm).
pub fn check_radio(found: usize, strongest_dbm: i8) -> Result<String, String> {
    match found {
        0 => Err("no Wi-Fi networks in range: check the antenna end of the module".into()),
        n if strongest_dbm < -85 => Err(format!("{n} networks, strongest only {strongest_dbm} dBm: weak antenna?")),
        n => Ok(format!("{n} networks, strongest {strongest_dbm} dBm")),
    }
}

/// PSRAM against what the board should have (`None`: any amount is fine).
pub fn check_psram(found_kib: usize, expected_mib: Option<usize>, pattern_ok: bool) -> Result<String, String> {
    let found = if found_kib == 0 { "none".into() } else { format!("{} MB", found_kib.div_ceil(1024)) };
    match expected_mib {
        // The heap reports slightly less than the chip's size.
        Some(want) if found_kib < want * 1024 * 9 / 10 => Err(format!("{found}, expected {want} MB")),
        _ if !pattern_ok => Err(format!("{found}, but it doesn't hold data")),
        _ => Ok(found),
    }
}

/// All results, in order.
#[derive(Default)]
pub struct Report(Vec<(&'static str, Result<String, String>)>);

impl Report {
    pub fn add(&mut self, name: &'static str, result: Result<String, String>) {
        self.0.push((name, result));
    }

    #[must_use]
    pub fn passed(&self) -> bool {
        self.0.iter().all(|(_, r)| r.is_ok())
    }

    /// Log lines, the verdict last.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .0
            .iter()
            .map(|(name, r)| match r {
                Ok(s) => format!("self-test: ok    {name}: {s}"),
                Err(s) => format!("self-test: FAIL  {name}: {s}"),
            })
            .collect();
        out.push(format!("self-test: {}", if self.passed() { "PASSED" } else { "FAILED" }));
        out
    }

    /// Names of the failed checks, for the panel.
    #[must_use]
    pub fn failed(&self) -> Vec<&'static str> {
        self.0.iter().filter(|(_, r)| r.is_err()).map(|(n, _)| *n).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A board with faults. Pins joined by a short share a net.
    #[derive(Default)]
    struct Board {
        driven: HashMap<u8, bool>,
        shorts: Vec<(u8, u8)>,
        /// Hard short to a rail.
        rail: HashMap<u8, bool>,
        /// Weak external pull-down that beats the internal pull-up.
        pulled_low: Vec<u8>,
    }

    impl PinIo for Board {
        fn release(&mut self, gpio: u8) {
            self.driven.remove(&gpio);
        }
        fn drive(&mut self, gpio: u8, level: bool) {
            self.driven.insert(gpio, level);
        }
        fn read(&mut self, gpio: u8) -> bool {
            let mut net = vec![gpio];
            let mut i = 0;
            while i < net.len() {
                for &(a, b) in &self.shorts {
                    for (x, y) in [(a, b), (b, a)] {
                        if x == net[i] && !net.contains(&y) {
                            net.push(y);
                        }
                    }
                }
                i += 1;
            }
            let find = |m: &HashMap<u8, bool>| net.iter().find_map(|g| m.get(g).copied());
            find(&self.rail)
                .or_else(|| find(&self.driven))
                .unwrap_or(!net.iter().any(|g| self.pulled_low.contains(g)))
        }
    }

    const PINS: [(&str, u8); 4] = [("R1", 4), ("G1", 5), ("CLK", 11), ("OE", 13)];

    #[test]
    fn a_good_board_has_no_faults_and_is_left_released() {
        let mut b = Board::default();
        assert!(check_pins(&PINS, &mut b).is_empty());
        assert!(b.driven.is_empty());
    }

    #[test]
    fn faults_are_named() {
        let mut b = Board { shorts: vec![(5, 11)], ..Board::default() };
        assert_eq!(check_pins(&PINS, &mut b), ["G1 (GPIO5) is shorted to CLK (GPIO11)"]);
        let mut b = Board { rail: [(4, false)].into(), ..Board::default() };
        assert_eq!(check_pins(&PINS, &mut b), ["R1 (GPIO4) is shorted to ground"]);
        let mut b = Board { rail: [(13, true)].into(), ..Board::default() };
        assert_eq!(check_pins(&PINS, &mut b), ["OE (GPIO13) is shorted to power"]);
        let mut b = Board { pulled_low: vec![11], ..Board::default() };
        assert_eq!(check_pins(&PINS, &mut b), ["CLK (GPIO11) is pulled low by something"]);
    }

    #[test]
    fn measurements_are_judged() {
        assert!(check_radio(0, 0).is_err());
        assert!(check_radio(3, -90).is_err());
        assert!(check_radio(21, -40).is_ok());
        assert!(check_psram(8189, Some(8), true).is_ok());
        assert!(check_psram(0, Some(8), true).is_err());
        assert!(check_psram(0, None, true).is_ok());
        assert!(check_psram(8189, Some(8), false).is_err());
    }

    #[test]
    fn one_failure_fails_the_report() {
        let mut r = Report::default();
        r.add("PSRAM", Ok("8 MB".into()));
        assert!(r.passed());
        r.add("Wi-Fi", Err("none".into()));
        assert!(!r.passed());
        assert_eq!(r.failed(), ["Wi-Fi"]);
        assert_eq!(r.lines().last().unwrap(), "self-test: FAILED");
    }
}
