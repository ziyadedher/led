# Panel controls board (rev 0.1)

The small board on the inside of the case's side wall. Everything on it
points out through the wall:

- **Knob:** an ALPS EC11 rotary encoder with a push switch (SW1). Clicks as
  it turns; press it for a button. The firmware turns it into brightness.
- **Toggle:** a sub-miniature SPDT toggle switch (SW2) with an M6 bushing.
- **Light sensor:** an ALS-PT19 phototransistor (Q1) behind a small window,
  for automatic brightness. R1 turns its current into a voltage the ESP32
  reads.
- **TP1:** two spare pads on cable pin 8 and GND. The controller no longer
  connects pin 8 (its last free GPIO went to USB-C current sensing), so
  these are unused.

![Top](docs/render-top.png)
![Angled](docs/render-angle.png)

## Mounting

The encoder (M7) and toggle (M6) bushings pass through holes in the wall and
their nuts clamp the board to it; the two M3 holes take screws into bosses as
well. The case model takes hole positions from `out/positions.json`, which
the build writes: board size, the centres of SW1, SW2, Q1, J1 and the two
mounting holes, in mm from the board centre (+y toward the cable edge, seen
from the component side). `out/board.step` has the full 3D model with part
bodies, for checking heights against the wall.

## Wiring

One 8-way JST-SH cable (J1, 1 mm pitch) runs to the controller's J5, pin for
pin: 3V3, GND, ENC_A, ENC_B, ENC_SW, TOGGLE, ALS, SPARE. The switches only
pull lines to GND; the pull-up resistors and debounce capacitors are on the
controller. Use a pre-crimped JST-SH 8-pin cable wired pin 1 to pin 1 (the
way Qwiic cables are), not a reversed one.

## Building

```sh
just hw-check controls
```

Same pipeline as the controller (see `hardware/tools/check.sh`), on 2
layers. It takes about a minute.

## Before ordering

- SW1 and SW2 are through-hole parts: use JLCPCB's THT assembly or solder
  them by hand.
- Check the toggle (SW2) and connector (J1) rotations in JLCPCB's placement
  preview.
