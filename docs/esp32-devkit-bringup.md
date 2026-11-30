# Bring-up on the DevKitC

How to get the ESP32-S3 firmware (`firmware/`) running on an
**ESP32-S3-DevKitC-1 N16R8** wired with jumpers to an **Adafruit 5362**
(64x64, 2 mm pitch, 1/32 scan, HUB75 with A-E). The pin map is the same as
the controller board's (`crates/fw-core/src/pins.rs`, mirroring
`hardware/controller/index.circuit.tsx`), so nothing changes in firmware when
the board arrives except `LED_BOARD=rev0.1`.

## Wiring

The panel's input is the 2x8 IDC header marked with the arrow pointing *into*
the panel (the other one is the daisy-chain output). Pin 1 is marked with a
triangle on the connector / silkscreen. Looking at the header with the key
notch up, odd pins are on one row and even pins on the other:

```
 R1   1 | 2   G1
 B1   3 | 4   GND
 R2   5 | 6   G2
 B2   7 | 8   E
 A    9 | 10  B
 C   11 | 12  D
 CLK 13 | 14  LAT
 OE  15 | 16  GND
```

| DevKitC pin | Signal | HUB75 IDC pin |
|-------------|--------|---------------|
| GPIO4  | R1  | 1 |
| GPIO5  | G1  | 2 |
| GPIO6  | B1  | 3 |
| GND    | GND | 4 |
| GPIO7  | R2  | 5 |
| GPIO15 | G2  | 6 |
| GPIO16 | B2  | 7 |
| GPIO48 | E   | 8 |
| GPIO17 | A   | 9 |
| GPIO18 | B   | 10 |
| GPIO8  | C   | 11 |
| GPIO9  | D   | 12 |
| GPIO11 | CLK | 13 |
| GPIO12 | LAT | 14 |
| GPIO13 | OE  | 15 |
| GND    | GND | 16 |

Both GNDs: use two separate jumpers to two DevKit GND pins. Keep the jumpers
short (< 15 cm) and, if you can, twist each signal with a ground wire; CLK is
the touchiest.

Optional controls (internal pull-ups are enabled, so wire each to GND):

| DevKitC pin | Control |
|-------------|---------|
| GPIO39 | encoder A |
| GPIO42 | encoder B |
| GPIO41 | encoder push switch (other side to GND) |
| GPIO14 | toggle switch (closed = display on) |
| GND    | encoder common (C) |

The status LED is the DevKit's onboard RGB LED (GPIO38 on DevKitC-1 v1.1).

### Notes

* **Logic levels.** The DevKit drives the panel's inputs with 3.3 V. Most HUB75
  panels accept that fine for bring-up (their 74HC245/74HCT245 inputs switch at
  ~1.5-2 V). The controller board adds 74AHCT245 level shifters to 5 V; if you
  see sparkles or a column shift that gets worse with longer wires, that's
  the first suspect (then slow the clock, below).
* **DevKitC-1 v1.0** boards have the RGB LED on GPIO48, which is the panel's E
  line here: the LED latches random colours (often stuck bright red). Build
  with `LED_BOARD=devkitc-v1.0` and wire **E from GPIO21** instead; the RGB LED
  then becomes the status LED. v1.1 boards (LED on GPIO38) don't need this.
* **8 MB DevKits without PSRAM** (e.g. DevKitC-1 N8, `espflash board-info`
  shows "Flash size: 8MB", no "Embedded PSRAM"): build and flash with
  `LED_FLASH=8mb`.
* GPIO47/48 are 3.3 V on the N16R8 (quad 3.3 V flash). On `...R16V` modules
  they would be 1.8 V; don't use those for this wiring.

## Power

* **Panel: its own 5 V supply, 4 A or more**, into the panel's screw-terminal
  power lead. A 64x64 P2 panel can pull 2.5-4 A at full white.
* **DevKit: USB** from your computer, on the port labelled **USB** (native
  USB: console, flashing, Improv). The "UART" port also flashes but the
  firmware's console isn't on it.
* **Never power the panel from the DevKit's 3V3 or 5V pins**, and never feed
  the panel's 5 V into the DevKit. The only connection between them is
  signal + GND.
* Set `LED_SUPPLY_MA` to the brick's rating (default 4000); the firmware caps
  brightness so its current estimate stays under it.
* Later, on the controller board, everything runs from USB-C and the budget
  comes from the charger's CC advertisement (use a 3 A USB-C charger for full
  brightness).

## Toolchain (once)

```sh
cargo install espup ldproxy espflash
espup install            # Xtensa Rust toolchain "esp" (+ ~/export-esp.sh)
```

The first firmware build downloads ESP-IDF v5.5.1 into `~/.espressif`
(~4 GB, a few minutes).

## First-boot checklist

1. **Test pattern, no network.**
   `LED_OFFLINE=1 just fw-flash` (add `port=/dev/ttyACM0` if espflash asks).
   - The monitor logs the pin table and `HUB75 running: PCLK 16 MHz, ... ~230 Hz refresh`.
   - The panel shows **colour bars** for 3 s (then keeps them in offline mode):
     8 vertical bars black, red, green, blue, yellow, cyan, magenta, white,
     with a white pixel in each corner.
   - Check: bars in that order left to right (if mirrored, the panel is
     upside down or the input/output headers are swapped); red is red (else set
     `LED_COLOR_ORDER`, e.g. `BGR`); all four corner pixels lit (top-left is
     (0,0)); no doubled rows (a doubled/split image means an address line is
     loose: A-E); no sparkle (else `LED_HUB75_CLK_DIV=16`, 10 MHz PCLK, still
     ~144 Hz).
   - The status LED blinks amber the whole time (this image has no network).
   - Press the encoder (if wired): gradient, then checkerboard. The gradient
     should ramp smoothly from black; visible steps in the dark end mean a
     dead colour-bit line.
2. **Scenes.** Keep pressing: every display-core scene in turn (text, clock,
   life, plasma, fire, ...). Turn the knob: brightness. Flip the toggle: off/on.
   The 30 s `display:` log line shows render time and the refresh frame count.
3. **Wi-Fi + Supabase.** Pick a panel name (an existing `panels.name` to take
   over a panel, or a new one to create it), then
   `just fw-flash panel=<name>` (Supabase URL/key come from sops/tofu, as for
   the Pi). On first boot there are no Wi-Fi credentials, so the panel shows
   **WIFI SETUP / LED-Setup-XXXX / 192.168.71.1**. Join that network with a
   phone, open `http://192.168.71.1/`, choose your Wi-Fi, enter the password
   (and the panel name, prefilled), Connect. The panel reboots.
   - Status LED: amber blinking (connecting), amber double blink (Wi-Fi up,
     not synced), dim green (synced), red blip (sync failing), blue blink
     (setup portal).
   - The monitor shows `wifi: up`, `sync: panel id ...`, `realtime: joined`,
     `sync: ... mode=...`.
   - In the dash the panel shows as online with version `fw-1.3.0`. Change its
     mode, brightness, pause, off, send a text, send a reaction: each should
     appear within a second. Turn the knob and watch the dash's brightness
     follow; press it and the dash's mode follows.
4. **Re-provision** any time: hold the knob 8 s, or re-flash after
   `espflash erase-parts nvs --partition-table firmware/partitions.csv`.

## Things I couldn't verify without hardware

* **LCD_CAM/GDMA on real silicon.** The register sequence is ported from
  ESP32-HUB75-MatrixPanel-DMA's S3 backend, and the frame layout is proven by
  the simulator tests, but the shim has never driven a panel. If the panel
  stays black: check the `HUB75 running` log, then the 30 s line's refresh
  frame count (0 = GDMA never started/EOF never fired).
* **Panel driver chip.** Some 64x64 panels use FM6126A/ICN2038S drivers that
  need a register init sequence before they show anything; this firmware
  doesn't send one. If the Adafruit 5362 stays dark with a running refresh,
  that's the likely cause (MatrixPanel-DMA's `FM6126A` driver option has the
  sequence).
* **Shift direction / scan order.** Assumed: first word shifted = leftmost
  column, A-E select rows 0-31 with row y + 32 on R2/G2/B2 (the common case,
  and MatrixPanel-DMA's default for 64x64 1/32).
* **Current model.** 2500 mA at full white is an estimate; measure it.
* **Improv over USB-Serial-JTAG** and the WS2812 status LED are written to the
  IDF APIs but untested on a board.
