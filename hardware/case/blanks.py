"""Printable 1:1 dummy boards ("blanks") for a test assembly of the case.

Each blank is the real board outline and mounting holes at 1.6 mm, plus solid
blocks where the parts that matter for fit sit: the edge connectors, the
tall through-hole parts, and the controls' bushings and shafts. Print them,
screw them in with the real hardware, and the case can be checked (USB-C
opening, ribbon header room, knob shaft through the wall, nut thread) before
any boards are ordered.

    uv run case.py --blanks    # writes out/blank-controller.stl, out/blank-controls.stl

Everything is built up from the board's top face, so each blank prints flat,
board side down, with no supports. Through-hole pins below the board are
dropped.
"""
from __future__ import annotations

from build123d import Align, Axis, Box, Compound, Part, Pos, export_stl, extrude

BOARD_T = 1.6

# Parts kept on each blank, by the board STEP's model label (the LCSC number);
# the controls' encoder and toggle use the datasheet envelopes from case.py.
CONTROLLER_PARTS = {
    "C165948": "USB-C receptacle (J1)",
    "C2977594": "HUB75 box header (J2)",
    "C474881": "panel power terminal (J4)",
    "C160405": "controls cable connector (J5)",
}
CONTROLS_PARTS = {
    "C160405": "controls cable connector (J1)",
    "SW1 encoder (datasheet envelope)": "encoder body, bushing and shaft (SW1)",
    "SW2 toggle (datasheet envelope)": "toggle body, bushing and lever (SW2)",
}


def slab(board: Compound) -> Part:
    """The PCB's own outline and holes (its top face), extruded down to 1.6 mm."""
    pcb = next(ch for ch in board.children if "PCB" in (ch.label or ""))
    top = pcb.faces().sort_by(Axis.Z)[-1]
    return extrude(top, BOARD_T, dir=(0, 0, -1))


def above_board(shape) -> Part:
    """A part's shape above the board's top face (drops through-hole pins).
    Simple models become their bounding box; the controls' envelopes keep
    their cylinders (bushing, shaft)."""
    bb = shape.bounding_box()
    cut = Pos(0, 0, 0) * Box(1000, 1000, 1000, align=(Align.CENTER, Align.CENTER, Align.MIN))
    if "envelope" in (shape.label or ""):
        return shape & cut
    h = bb.max.Z
    return Pos(bb.center().X, bb.center().Y, 0) * Box(bb.size.X, bb.size.Y, h, align=(Align.CENTER, Align.CENTER, Align.MIN))


def make_blank(board: Compound, keep: dict[str, str]) -> tuple[Part, list[str]]:
    part = slab(board)
    found = []
    for ch in board.children:
        if ch.label in keep:
            part += above_board(ch)
            found.append(keep[ch.label])
    missing = sorted(set(keep.values()) - set(found))
    if missing:
        raise SystemExit(f"blank: parts not found in the board model: {', '.join(missing)}")
    return part, found


def build(load_board, controls_simplified, out) -> None:
    for name, keep, prep in (
        ("controller", CONTROLLER_PARTS, lambda b: b),
        ("controls", CONTROLS_PARTS, controls_simplified),
    ):
        board, _, _ = load_board(name)
        blank, found = make_blank(prep(board), keep)
        path = out / f"blank-{name}.stl"
        export_stl(blank, str(path))
        s = blank.bounding_box().size
        print(f"wrote {path.name}: {s.X:.1f} x {s.Y:.1f} x {s.Z:.1f} mm ({', '.join(found)})")
