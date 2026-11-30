# Order panel

What actually gets ordered: one controller (`hardware/controller`) and one
controls board (`hardware/controls`) side by side on a single 4-layer
panel, held by mouse-bite tabs and snapped apart after assembly.

![Panel](docs/panel-top.png)

JLCPCB treats the panel as **one design**:

- one PCB order instead of two
- one assembly setup fee and one stencil instead of two each
- parts both boards use (the 6-way JST-SH connector, the 10k and 100nF
  passives) loaded once, so their Extended-part fee is paid once

## Building

```sh
just hw-check controller
just hw-check controls
just hw-panel
```

`hw-panel` runs `build.sh`: kikit panelizes the two routed boards with
`panel.json` and the layout plugin `hardware/tools/panel_layout.py`, KiCad
runs DRC on the result, and `out/fab/` gets the files to upload:

- `gerbers.zip` (4 layers)
- `bom.csv` and `pos.csv` (placement), written by `tools/bom.py` and
  `tools/cpl.py` straight from the board's part numbers

It exits non-zero on any DRC error or unconnected pad.

**Panel details:**
- **Size:** about 123 × 76 mm.
- **Rails:** 5 mm on top and bottom, with three tooling holes and three
  fiducials.
- **Tabs:** 4 mm wide, two per edge toward the rails and two between the
  boards. The plugin places each tab where no part, connector or the
  antenna keepout is near the edge.
- **Designators:** the controls board's are +100 (SW1 → SW101, J1 → J101,
  C1 → C101), so every designator on the panel is unique.

## Ordering at JLCPCB

1. Upload `out/fab/gerbers.zip`. Settings:
   - 4 layers, 1.6 mm, green
   - board size as detected, quantity = how many sets you want
   - "Panel by JLCPCB": **no** (it's already a panel)
2. PCB Assembly: top side, Economic. Upload `bom.csv` and `pos.csv`.
3. Check every part's rotation in the placement preview, especially the
   LED, diodes, ICs and connectors.
4. The encoder, toggle, ribbon header and screw terminal are through-hole:
   tick through-hole assembly, or leave them off the order and hand-solder
   them.

## Cost

Estimates, not a live quote: the earlier per-board estimate from
2026-11-29 list prices, minus what this panel removes. It drops the
accelerometer, light sensor and Qwiic port, a second setup fee and stencil,
and the shared connector's second Extended fee.

- **5 sets:** about $200–210 all in, with DHL and ~35% US duty.
- **10 sets:** about $285–295 all in.
- **Hand-soldering:** leaving the through-hole parts off saves another
  ~$13–16 per order.

Remaining Extended parts (about $3 each per order, unless JLCPCB marks
them "preferred"):
- C151912 SMBJ5.0A
- C702820 PTC fuse
- C165948 USB-C
- C2977594 box header
- C474881 screw terminal
- C160405 SM06B-SRSS-TB
- C2913202 ESP32-S3 module
- C10910 SN74AHCT245
- C7519 USBLC6
- C202365 EC11 encoder
- C496169 toggle

The four through-hole parts in that list (box header, terminal, encoder and
toggle) may not pay the fee. Re-check stock, fees and duty in the cart
before ordering.
