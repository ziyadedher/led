# ESP32-S3 panel firmware

Firmware for an ESP32-S3 (DevKitC-1 N16R8 now, `hardware/controller` later)
driving a 64x64 HUB75 panel (Adafruit 5362: 2 mm pitch, 1/32 scan, A-E).
It replaces the Raspberry Pi driver (`crates/driver`) and talks to the same
Supabase tables the same way, so the dash doesn't know the difference
(except that `driver_version` reads `fw-<version>`).

First time with hardware? Read [Bring-up on the DevKitC](../docs/esp32-devkit-bringup.md).

## Layout

| Path | What |
|------|------|
| `crates/fw-core` | Everything that isn't register poking, host-tested: HUB75 bit-plane encoder + panel simulator, gamma / brightness / current limiter, USB-C CC classification, encoder state machine, Supabase sync state machine (sans-IO) and wire formats, Realtime protocol, live reactions, OTA manifest verification, provisioning parsers, pin map. |
| `crates/display-core` | Unchanged: every scene, shared with the Pi driver and the dash's WASM sim. |
| `firmware/src` | The ESP-IDF glue: threads, Wi-Fi, HTTP, websocket, NVS, ADC, GPIO, OTA. |
| `firmware/components/board_shim` | ~250 lines of C: LCD_CAM + GDMA setup for HUB75, and the WS2812 status LED via `led_strip`. |
| `crates/fw-core/src/pins.rs` | The pin map. The only place GPIO numbers live. |

## Why esp-idf-svc (std) and not bare-metal esp-hal

The hard real-time part (HUB75 refresh) runs in hardware with no CPU at all,
so the choice is about everything else. esp-idf-svc gives us, ready and
battle-tested: Wi-Fi with reconnects, mbedTLS with the CA bundle (Supabase,
GitHub), an HTTP client, a websocket client, NVS, SNTP, and OTA with
bootloader rollback. With `std`, `display-core` builds for the ESP32-S3
**unchanged** (it uses `Arc`, `Vec`, `f32` math), and the Pi driver's sync
design ports over directly. On esp-hal each of those would be a separate
young crate (esp-wifi + embassy-net + embedded-tls + a hand-rolled
websocket + our own OTA/rollback) and display-core would need `no_std`
surgery. The costs (bigger image, ~3.2 MB of a 6 MB slot; slower builds)
don't matter on a 16 MB part.

## HUB75 driver

LCD_CAM in i8080 mode clocks a 16-bit word per PCLK: R1 G1 B1 R2 G2 B2,
address A-E, LAT and OE are data bits, CLK is the write strobe. GDMA walks a
**circular** descriptor list forever, so refresh needs no CPU, no interrupts
and can't be disturbed by Wi-Fi, flash writes or slow scenes. With PSRAM,
frames are double buffered (2 x 35 KB in internal SRAM): the render thread
encodes into the back buffer and the flip re-links the chains at a frame
boundary, waiting for the *new* chain's EOF before reusing the old buffer.
Without PSRAM there's one buffer, encoded in place: it can tear, not flicker.

Each row is sent with the LEDs off, latched, given 2 us to settle on the new
address, then lit while nothing but CLK moves. That order is what the Pi 5
driver does; lighting a row while shifting the next one made a real panel
black out on busy patterns. Colour is 8-bit binary-coded modulation after
gamma, with the bright planes split over the frame: **~129 Hz at the default
16 MHz PCLK** (`LED_HUB75_CLK_DIV=10`). The details and the reasons are at the
top of `crates/fw-core/src/hub75.rs`. Current capping scales the
gamma-corrected values.

Prior art and credit: the LCD_CAM register setup, the "colour + control bits in
one DMA word" layout, the LSB/MSB transition-bit trick and the double-buffer
flip protocol follow [ESP32-HUB75-MatrixPanel-DMA](https://github.com/mrcodetastic/ESP32-HUB75-MatrixPanel-DMA)
(MIT), whose S3 backend in turn credits Adafruit Protomatter / Phil Burgess.
[esp-hub75](https://github.com/liebman/esp-hub75) (Rust, esp-hal) was the
reference for doing it from Rust. `fw-core`'s encoder is checked against a
straight-from-the-spec reference encoder and a panel simulator (see Tests).

## Threads

| Thread | Core | What |
|--------|------|------|
| display | 1 | render (display-core) -> current limiter -> encode -> flip, ~60 fps, skips frames that wouldn't change |
| controls | 0 | encoder/toggle polled at 1 kHz, CC sense at 20 Hz, status LED |
| sync | 0 | Supabase PostgREST via `fw_core::sync::SyncMachine` |
| realtime | 0 | Supabase Realtime websocket: nudges sync, forwards reactions/doodles |
| ota | 0 | update check (2 min after boot, then hourly) |
| improv | 0 | Improv Serial on the USB console |
| main | 0 | Wi-Fi supervisor: station, setup AP + portal, SNTP |

Wi-Fi and lwIP are pinned to core 0 in `sdkconfig.defaults`.

## Supabase sync

Same contract as the Pi driver (`crates/driver/src/state.rs`):

* resolves `panels.id` from the panel name (`select=id`), creating the row if missing;
* writes `driver_version = "fw-<version>"` once, `last_seen` every 30 s;
* pulls on every Realtime `postgres_changes` nudge plus a 150 s safety net:
  a `last_updated,config_updated_at` probe (~100 bytes), then either the small
  columns (`id,name,scroll,is_paused,is_off,flash,last_updated,mode,brightness,timezone,config_updated_at`)
  keeping the held `mode_config`, or the full row; then the entries (`select=data`).
  A 400 on the probe (migration `20261128000001` not applied) falls back to full
  pulls, re-checked hourly;
* ignores Realtime echoes of its own heartbeats;
* every write sends `Prefer: return=minimal` (204, no body: the Pi driver
  needed `select=id` for that);
* `mode_config` is parsed straight from the response into the scene type,
  never a JSON tree (a 3.5 MB gif would be ~16 MB as `serde_json::Value`);
  rows over 5 MB are refused.

Realtime reactions (`overlay`) and doodles play exactly as on the Pi.

## Local controls

| Control | Action | Written to Supabase as |
|---------|--------|------------------------|
| Turn knob | brightness up/down (finer steps near the bottom) | `{brightness, last_updated}` |
| Short press | next mode in `fw_core::scene::CYCLE` (config-light modes; the last config seen for that mode this boot is restored, else `{}`) | `{mode, mode_config, last_updated}` |
| Long press (1 s) | pause / resume | `{is_paused, last_updated}` |
| Hold 8 s | open the Wi-Fi setup portal | - |
| Toggle switch | display on/off (edges only: at boot the dash's state wins) | `{is_off, last_updated}` |

These are the dash's own write shapes, so the dash updates live. A local
change is shown immediately and wins over pulled state for up to 8 s or until
the server agrees, so a pull racing a knob turn can't make it jump back.
Writes wait for SNTP so `last_updated` is never stamped 1970.

## Power: USB-C budget and current model

The board reads CC1/CC2 (5.1 k Rd, ADC1) and classifies the source per the
Type-C spec: < 0.2 V nothing, 0.2-0.66 V Default (counted as 500 mA),
0.66-1.23 V 1.5 A, > 1.23 V 3 A (debounced ~200 ms). On the DevKit the CC
lines don't reach a GPIO, so the budget is `LED_SUPPLY_MA` (default 4000:
the panel's own brick).

Per frame, `I = 60 mA + 2500 mA x load x dim` where `load` is the
gamma-corrected sum of all channels / (3 x 4096), and `dim` the OE fraction.
The limiter picks the largest `dim` that keeps `I + logic (250 mA) + margin
(100 mA)` within budget: instant attack, ~2 s release. Examples: 3 A
charger runs full white uncapped; 1.5 A caps full white to ~43%; Default USB
gives the panel ~90 mA (a sparse clock face still runs at full brightness).
The 2500 mA full-white figure is the controller design's estimate for the
Adafruit 5362 with this OE timing; **measure it** (USB meter, full-white test
pattern) and set `LED_PANEL_FULL_WHITE_MA`.

## Configuration

Build-time environment (never committed; `scripts/fw.sh` fills the Supabase
ones from `dash/.env.local`, else sops/tofu):

| Variable | Default | Meaning |
|----------|---------|---------|
| `SUPABASE_URL`, `SUPABASE_ANON_KEY` | - | Unset = offline bring-up image |
| `LED_PANEL` | - | `panels.name` to sync as (NVS / portal overrides) |
| `LED_BOARD` | `devkitc` | `devkitc`, `devkitc-v1.0` (E on GPIO21) or `rev0.1` |
| `LED_FLASH` | `16mb` | `8mb` for a DevKitC N8 (no PSRAM); read by `scripts/fw.sh` |
| `LED_COLOR_ORDER` | `RGB` | Panel channel order (`RBG`, `GRB`, `BGR`, ...) |
| `LED_HUB75_CLK_DIV` | `10` | PCLK = 160 MHz / div (10 = 16 MHz; try 16 if jumper wires glitch) |
| `LED_HUB75_DRIVE` | `1` | GPIO drive strength 0-3; 3 is noisy enough to crash a jumper-wired DevKit |
| `LED_GAMMA` | `2.2` | |
| `LED_SUPPLY_MA` | `4000` | Budget when CC can't tell |
| `LED_PANEL_FULL_WHITE_MA` | `2500` | Current model, see above |
| `LED_ENCODER_STEPS` | `4` | Quadrature transitions per detent |
| `LED_VARIANT` | board + flash size | Which release updates the image; set by `scripts/fw.sh`, unset = no updates |
| `LED_WIFI_SSID`, `LED_WIFI_PASSWORD` | - | Dev convenience only |

Release images bake in the Supabase URL and anon key (the same anon key the
dash ships to every browser) but no panel name.

## Wi-Fi provisioning

Credentials and the panel name live in NVS (namespace `led`).

* **Setup network.** With no credentials, no panel name, a refused password,
  three failed connects, or an 8 s knob hold, the panel opens the open network
  `LED-Setup-XXXX` and shows a QR code that joins it, with the reason
  scrolling underneath. The phone opens the setup page by itself (or go to
  `http://192.168.71.1/`): pick the network, type the password. The panel
  saves and reboots. Setup also ends by itself when the saved network returns.
* **Improv Serial** on the USB console (the DevKit's "USB" port), so ESP Web
  Tools or later the dash (Web Serial) can provision right after flashing.
  Deviation from the spec: the device reports success once the credentials
  are saved and then reboots, rather than after a test connection; bad
  credentials land back in setup.

## Updates

1. Bump the version, merge, then `just release` on main. It pushes a `v*` tag;
   GitHub Actions (`.github/workflows/release.yml`) builds every variant
   (board + flash size) and publishes them as a GitHub release with build
   provenance. Nothing is built or kept on your computer.
2. Panels check `releases/latest` 2 minutes after boot, then hourly. If their
   variant's manifest names a newer version, they stream the image into the
   inactive slot and check its size and SHA-256 before switching. Sync and
   live updates pause meanwhile: a third TLS connection doesn't fit without
   PSRAM.
3. The new image marks itself valid after 100 rendered frames and a successful
   Supabase pull (frames alone without Wi-Fi credentials). Otherwise, after 5
   minutes, or on a crash before that, the bootloader goes back to the old
   image, which then skips that version.

An update takes about 3 minutes on the N8 DevKit; the panel keeps drawing but
shows as offline in the dash. Both paths have run on that board: a good
update, and a deliberately crashing one that rolled back.

There's no signing key: panels trust HTTPS and this repository, so protect the
GitHub account. To check a file by hand:
`gh attestation verify led-firmware-rev0.1-16mb.bin --repo ziyadedher/led`.

Images built with `just fw-flash` update too, once a newer version is
released. The panel name is kept in NVS, because release images carry none.

`just fw-flash` writes the bootloader built from our `sdkconfig` (rollback
enabled), not espflash's bundled one.

## Tests

```sh
just fw-test        # host tests + clippy + xtensa type-check
just fw-build       # full firmware build (needs espup's `esp` toolchain)
just fw-soak PANEL  # show every scene on a real panel: speed, memory, restarts
```

`fw-core` has ~90 unit and property tests, including:

* the optimised encoder vs a from-the-spec reference encoder (proptest over
  random frames, gamma and dim), plus a golden hash of the DMA layout;
* encode -> simulated panel decode round trip: every pixel's light output is
  proportional to its gamma-corrected value, and no data line moves while LEDs
  are lit;
* BCM plane weights, blanking around latch/address changes, refresh rate;
* the sync machine driven end to end with PostgREST/Realtime fixtures shaped
  like the real schema and dash writes (`tests/fixtures`): boot, small vs full
  pulls, the missing-column fallback and hourly re-check, panel creation,
  backoff, control writes, SNTP gating;
* CC thresholds, debouncing, the current model never exceeding the budget;
* quadrature decoding under bounce and noise, press gestures;
* update manifests (wrong board, size, URL), version ordering, streaming hash
  checks, rollback decisions; Improv framing under log noise and byte-at-a-time delivery.

Nothing touches the real Supabase. CI (`.github/workflows/firmware.yml`) runs
the host tests and clippy, type-checks display-core + fw-core for
`xtensa-esp32s3-espidf`, and builds the full firmware image.

Not done: an emulator smoke test. Wokwi has no HUB75 panel part and needs an
account token, and QEMU's ESP32-S3 model has no LCD_CAM, so neither would
exercise the part most likely to be wrong; the panel simulator in `fw-core`
covers the encoding instead.
