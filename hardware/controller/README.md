# Panel controller (rev 0.1)

A small board that plugs straight onto a 64×64 HUB75 panel's input header
and replaces the Raspberry Pi: an ESP32-S3 drives the panel through 5 V
level shifters. The knob, toggle and light sensor are on a separate board
on the case's side wall (`hardware/controls`), reached by one cable.

- **MCU:** ESP32-S3-WROOM-1-N16R8 (16 MB flash, 8 MB PSRAM), native USB-C
  for flashing and logs, BOOT and RESET buttons.
- **HUB75:** two 74AHCT245 shifters (3.3 V in, 5 V out) to a 2×8 female
  socket on the bottom side. OE is pulled high on the 3.3 V side so the
  panel stays dark while the ESP32 boots.
- **Power:** 5 V screw terminal in (J3), passed straight through to a second
  terminal for the panel's power cable (J4), TVS-protected. USB-C powers
  the logic only. Each source reaches the 3.3 V LDO through a Schottky, so
  neither back-feeds the other. Firmware can read whether panel power is
  present on IO39.
- **Controls:** J5, an 8-way JST-SH connector for the controls board (3V3,
  GND, encoder A/B, encoder push, toggle, light sensor, a spare line), with
  the pull-up resistors and the encoder's debounce capacitors here. Also a
  LIS3DH accelerometer, which only needs to be rigid with the panel, and a
  Qwiic/STEMMA QT connector (J7) for anything else.
- **Board:** 60 × 45 mm, 4 layers (JLCPCB's standard stackup): signals on
  top, a solid GND plane under them on In1, a third signal layer on In2,
  signals and GND pour on the bottom. No copper on any layer under the
  ESP32's antenna. Three M2.5 holes.

The GPIO map is the `GPIO` constant at the top of `index.circuit.tsx`. It
matches the ESP32-S3-DevKitC prototype wiring, so one firmware pin profile
covers both.

## Building

```sh
just hw-check controller
```

This runs `hardware/tools/check.sh` (shared with the controls board) with
the settings in `board.conf`:

1. tscircuit places the parts and exports KiCad files.
2. `route.py` sets up the stackup and net classes, gives every GND pad a
   short trace and via into the plane (`fanout.py`), and autoroutes the rest
   with a pinned Freerouting.
3. `fixup.py` stitches the top and bottom GND pours to the plane, tidies
   silkscreen, and re-applies the antenna keepout.
4. KiCad runs DRC; kikit writes gerbers and the placement file, and
   `bom.py` writes the BOM from the board's part numbers, all to `out/fab/`.
   It also writes `out/board.step` (3D model) and `out/positions.json` (the
   connector and mounting-hole positions, for the case).

It exits non-zero on any DRC error or unrouted net. Expect about 10
minutes, almost all of it autorouting.

Needs bun, KiCad 10 (`kicad-cli` and the `pcbnew` Python module) and kikit.
Freerouting is downloaded and checksum-verified into `~/.cache/led` on first
run.

## Before ordering

- **J2 (HUB75 socket)** sits on the bottom side and is left out of
  assembly; solder it by hand. The screw terminals and JST connectors are in
  the BOM; JLCPCB assembles through-hole parts for an extra fee, or leave
  them off the order and solder them too.
- **Part rotations:** check every part in JLCPCB's placement preview,
  especially polarised ones (diodes, LED, the ICs).
- **USB-only power:** USB 4.75 V minus the fuse and Schottky leaves the
  AMS1117 near its dropout. Fine for flashing; run the panel from J3.
