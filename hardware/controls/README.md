# Panel controls board (rev 0.1)

The small board on the inside of the case's side wall. Everything on it
points out through the wall:

- **Knob:** an ALPS EC11 rotary encoder with a push switch (SW1). Clicks as
  it turns; press it for a button. The firmware turns it into brightness.
- **Toggle:** a sub-miniature SPDT toggle switch (SW2) with an M6 bushing.
- **C1:** decoupling on the 3.3 V that comes down the cable.

![Top](docs/render-top.png)
![Angled](docs/render-angle.png)

## Mounting

The encoder (M7) and toggle (M6) bushings pass through holes in the wall and
their nuts clamp the board to it; the two M3 holes take screws into bosses as
well. The case model takes hole positions from `out/positions.json`, which
the build writes: board size, the centres of SW1, SW2, J1 and the two
mounting holes, in mm from the board centre (+y toward the cable edge, seen
from the component side). `out/board.step` has the full 3D model with part
bodies, for checking heights against the wall.

## Wiring

One 6-way JST-SH cable (J1, SM06B-SRSS-TB, 1 mm pitch) runs to the
controller's J5, pin for pin:

| Pin | Signal |
| --- | --- |
| 1 | 3V3 |
| 2 | GND |
| 3 | ENC_A |
| 4 | ENC_B |
| 5 | ENC_SW (encoder push) |
| 6 | TOGGLE |

The switches only pull lines to GND; the pull-up resistors and debounce
capacitors are on the controller. Use a pre-crimped JST-SH 6-pin cable wired
pin 1 to pin 1, not a reversed one.

## Building

```sh
just hw-check controls
```

Same pipeline as the controller (see `hardware/tools/check.sh`), on 4 layers
so it can share a panel with the controller (`hardware/panel`, which is what
gets ordered). It takes about a minute.

## Before ordering

- SW1 and SW2 are through-hole parts: JLCPCB's THT assembly, or solder them
  by hand.
- Check the toggle (SW2) and connector (J1) rotations in JLCPCB's placement
  preview.
