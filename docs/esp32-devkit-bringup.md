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

1. **Self-test and test pattern, no network.**
   `LED_OFFLINE=1 just fw-flash` (add `port=/dev/ttyACM0` if espflash asks).
   - The monitor logs `self-test: ok` or `FAIL` for the panel lines (shorts
     to each other, power or ground), PSRAM and Wi-Fi, then a verdict. The
     panel shows `SELF-TEST OK` in green, or `TEST FAILED` in red with what
     failed; a failure stays up until the knob is used. It can't see an
     unsoldered panel line: that's what the bars below are for.
   - The panel shows **colour bars** for 3 s:
     8 vertical bars black, red, green, blue, yellow, cyan, magenta, white,
     with a white pixel in each corner.
   - Check: bars in that order left to right (if mirrored, the panel is
     upside down or the input/output headers are swapped); red is red (else set
     `LED_COLOR_ORDER`, e.g. `BGR`); all four corner pixels lit (top-left is
     (0,0)); no doubled rows (a doubled/split image means an address line is
     loose: A-E); no sparkle (else `LED_HUB75_CLK_DIV=16`, 10 MHz PCLK,
     ~81 Hz).
   - The status LED is dim steady cyan (offline image). Without a knob it
     cycles test patterns and scenes every 8 s.
   - Press the encoder (if wired): gradient, then checkerboard. The gradient
     should ramp smoothly from black; visible steps in the dark end mean a
     dead colour-bit line.
2. **Scenes.** Keep pressing: every display-core scene in turn (text, clock,
   life, plasma, fire, ...). Turn the knob: brightness. Flip the toggle: off/on.
   Each press also logs `control: ...`; the `scene ...` line shows frame times.
3. **Wi-Fi + Supabase.** Pick a panel name (an existing `panels.name` to take
   over a panel, or a new one to create it), then
   `just fw-flash panel=<name>` (Supabase URL/key come from sops/tofu, as for
   the Pi). On first boot there are no Wi-Fi credentials, so the panel shows
   a **QR code** (scan it with a phone camera to join
   `LED-Setup-XXXX`; the setup page then opens by itself), with the same
   details, or why the last join failed, scrolling underneath. Join that network with a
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

## What bring-up found (DevKitC-1 v1.0 + Bonnet + Adafruit 5362)

Verified with a webcam at fixed exposure: checkerboard, gradient and colour
bars are steady, no crashes.

* **Sequencing.** Shifting the next row while the current one is lit (the
  MatrixPanel-DMA layout) made this panel blank out many times a second on a
  1-pixel checkerboard. The firmware now does what the Pi 5 driver does:
  shift with OE off, latch, blank while the address changes, then light with
  nothing but CLK moving (`crates/fw-core/src/hub75.rs` has the layout).
* **"Flicker" that was really a crash loop.** At full brightness the
  checkerboard (all six colour lines toggling every clock) reset the ESP32
  within a second: `IllegalInstruction` in the idle hook, TG1WDT. That is a
  corrupted flash fetch from switching noise, not a firmware bug. HUB75 GPIOs
  now use drive strength 1 (`LED_HUB75_DRIVE`, 0-3) instead of 3. If you see
  a panic on a flash address right after `HUB75 running`, suspect this first.
* **Panel chips.** DCHY-P2-6464-1515-VP: ICN2037BP column drivers, RUC7258D
  row drivers behind a 74HC138, 74HC245 input buffers. No register init.
* **Grounds.** Use several of the Bonnet's GND pins, not one jumper; one
  ground gave garbled pixels.
* **RAM.** Without PSRAM the two frame buffers (2 x 36 KiB) plus the shared
  dwell buffers (8 KiB) fit, with ~110 KiB heap left.

## Things I couldn't verify without hardware
* **Shift direction / scan order.** Assumed: first word shifted = leftmost
  column, A-E select rows 0-31 with row y + 32 on R2/G2/B2 (the common case,
  and MatrixPanel-DMA's default for 64x64 1/32).
* **Current model.** 2500 mA at full white is an estimate; measure it.
* **Improv over USB-Serial-JTAG** and the WS2812 status LED are written to the
  IDF APIs but untested on a board.

## Online build on a board without PSRAM

Wi-Fi, two TLS connections and the panel share about 320 KB on the N8
DevKit, so `sdkconfig.defaults.n8` trims Wi-Fi buffers and the firmware
detects missing PSRAM at boot:

- One HUB75 frame buffer instead of two (saves 51 KB). Fast motion can
  tear; it can't flicker.
- Physarum, reaction-diffusion and fluid (140-245 KB each) show "this
  scene needs more memory". Large gifs may also not fit.
- Every other scene stays under 24 KB, in blocks under 12 KB
  (`crates/fw-core/tests/memory.rs` enforces it). Cycling all of them
  online left at least 47 KB free.

The 30 s stats log prints each thread's unused stack and the free heap. The controller board (8 MB PSRAM) has none of these limits.
