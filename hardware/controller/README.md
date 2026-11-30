# Panel controller (rev 0.1)

A small board that sits in the case behind a 64×64 HUB75 panel and replaces
the Raspberry Pi: an ESP32-S3 drives the panel through 5 V level shifters,
over the panel's own ribbon cable. Everything is powered from one USB-C
cable. The knob and toggle are on a separate board on the case's side wall
(`hardware/controls`), reached by one cable; the case is in `hardware/case`.
Both boards are ordered together as one panel (`hardware/panel`).

- **MCU:** ESP32-S3-WROOM-1-N16R8 (16 MB flash, 8 MB PSRAM), native USB on
  the same USB-C port for flashing and logs, BOOT and RESET buttons (pressed
  with a paperclip through pinholes in the case's back).
- **HUB75:** two 74AHCT245 shifters (3.3 V in, 5 V out) to J2, a keyed 2×8
  box header (DC3-2.54-16P, C2977594) for the panel's 16-way ribbon cable.
  Standard HUB75 pinout, pin 1 at the key end. OE is pulled high on the
  3.3 V side so the panel stays dark while the ESP32 boots.
- **Power: USB-C only, up to 3 A.** VBUS → SMBJ5.0A TVS → SMD1812P300TF
  resettable fuse (3 A hold) → the 5 V rail, which feeds the panel's power
  lead through screw terminal J4 (up to ~2.5 A at full white) and the 3.3 V
  LDO (~0.3 A). The receptacle is rated 5 A. The 3 A path is 1.5 mm copper
  after the fuse (1.0 mm per VBUS pad).
- **Charger current:** 5.1 kΩ on CC1/CC2 ask for plain 5 V (no USB PD), and
  CC1/CC2 also go to ADC1 pins (IO2, IO10) so firmware can read what the
  charger offers: below 0.66 V default USB (500/900 mA), 0.66–1.23 V 1.5 A,
  above 1.23 V 3 A. **Full brightness needs a charger that advertises 3 A;
  firmware must cap panel brightness/current on weaker sources.**
- **Controls:** J5, a 6-way JST-SH connector (SM06B-SRSS-TB) for the
  controls board (3V3, GND, encoder A/B, encoder push, toggle), with the
  pull-up resistors and the encoder's debounce capacitors.
- **Status LED:** LED1, red (KT-0603R, C2286, a JLCPCB Basic part).
- **Test pads:** TP1–TP9, bare 1.5 mm pads on the bottom (panel-facing)
  side for bring-up probing: GND, 5V, VBUS, 3V3, GND in one row and the
  HUB75 CLK, LAT and OE (3.3 V side) and the ESP32's EN in the next, 4 mm
  apart. Lift the shell off the frame and they face you. Not assembled and
  no paste.
- **Board:** 70 × 60 mm, 4 layers (JLCPCB's standard stackup): signals on
  top, a solid GND plane under them on In1, a third signal layer on In2,
  signals and GND pour on the bottom. No copper on any layer near the
  ESP32's antenna. Three M2.5 holes. In the case it sits with its parts facing the
  back wall and USB-C poking out of the bottom wall.

The GPIO map is the `GPIO` constant at the top of `index.circuit.tsx`:

| Function | GPIO |
| --- | --- |
| HUB75 R1 G1 B1 R2 G2 B2 | IO4 IO5 IO6 IO7 IO15 IO16 |
| HUB75 A B C D E | IO17 IO18 IO8 IO9 IO48 |
| HUB75 CLK LAT OE | IO11 IO12 IO13 |
| USB-C CC1 / CC2 (ADC1) | IO2 / IO10 |
| Encoder A / B / push | IO39 / IO42 / IO41 |
| Toggle | IO14 |
| Status LED | IO38 |
| Free | IO1, IO3 (strapping pin), IO21, IO40, IO47 |

HUB75 E moved from IO10 to IO48, so a DevKitC prototype wired to the old map
needs that one jumper moved.

![Top](docs/render-top.png)
![Bottom](docs/render-bottom.png)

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

To order, don't use this board's `out/fab` on its own: `just hw-panel`
combines it with the controls board into one panel (`hardware/panel`), and
that panel's files are what go to JLCPCB.

Needs bun, KiCad 10 (`kicad-cli` and the `pcbnew` Python module) and kikit.
Freerouting is downloaded and checksum-verified into `~/.cache/led` on first
run.

## Before ordering

- **Through-hole parts** (J2 box header, J4 screw terminal) are in the BOM;
  JLCPCB assembles them for an extra fee, or leave them off the order and
  solder them by hand.
- **Part rotations:** check every part in JLCPCB's placement preview,
  especially polarised ones (diodes, LED, the ICs).
- **Charger:** use one that advertises 3 A at 5 V (any USB-C PD charger
  does); a 1.5 A or default-USB port runs the logic fine but firmware has to
  hold the panel well below full white.
- **Stock:** C2977594 (box header) and C702820 (fuse) are extended parts;
  check JLCPCB stock at order time.
