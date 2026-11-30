"""Parametric, 3D-printable case for a 64x64 2 mm-pitch HUB75 panel (Adafruit
5362), the controller board and the controls board.

    uv run case.py            # build, check, export to out/
    uv run case.py --renders  # also render PNGs to docs/ (needs Blender)
    uv run case.py --blanks   # printable dummy boards for a test assembly (blanks.py)

Coordinates (mm), standing orientation as seen from the front:
  +x right, +y up, +z toward the viewer. The LED face is near z = 0 and the
  case extends backwards to -z.

Parts:
  frame   - holds the panel by its edges (the user's proven OnShape frame,
            reference/main-enclosure.step), with a back plate.
  shell   - the back box: carries both boards, the USB-C opening in the bottom
            wall, the controls on the left wall, button pinholes and two
            keyholes in the back. Four M3 screws through its columns clamp
            shell + frame onto the panel's own M3 holes.
  foot x2 - feet the case stands upright in: a low base under the case and a
            back rest screwed to the shell. Nothing rises in front of the
            screen; only the 4 mm base reaches past the front face, at desk
            level.

Every check at the bottom must pass or the script exits non-zero.
"""
from __future__ import annotations

import json
import math
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

from build123d import (
    Align, Axis, Box, Compound, Cylinder, Location, Part, Plane, Pos, Rot,
    Solid, Vector, chamfer, export_step, export_stl, extrude, fillet,
    import_step, make_face, Polyline, Rectangle, RectangleRounded, Circle,
    SlotCenterToCenter,
)
from OCP.gp import gp_Trsf

HERE = Path(__file__).resolve().parent
HW = HERE.parent
OUT = HERE / "out"
DOCS = HERE / "docs"

# ---------------------------------------------------------------- parameters
# Panel (Adafruit 5362). Size from the datasheet; thickness and hole pattern
# from the user's working OnShape frame (reference/).
PANEL = 128.0            # LED panel width = height
PANEL_T = 14.0           # panel thickness, face to back (frame allows 14.6)
PANEL_HOLES = [(sx * 56.0, sy * 45.0) for sx in (-1, 1) for sy in (-1, 1)]  # M3, in the panel back
# Two plastic locating studs stick out of the panel's back. The user's frame
# had clearance holes for them; their positions are read from that reference
# file at build time (see reference_holes()), not typed in here, so the
# handedness can't be got wrong. Height unknown: the shell keeps a pocket.
STUD_RADIUS_REF = 1.75   # how the reference models the stud holes (r = 1.75 mm)
STUD_HOLE_D = 4.0        # frame back-plate hole (reference: 3.5)
STUD_POCKET_D, STUD_POCKET_DEPTH = 6.0, 6.5   # shell clearance where it would meet the panel back
REFERENCE_FRAME = Path(__file__).resolve().parent / "reference" / "main-enclosure.step"
REFERENCE_Z = -14.6      # the reference's front is at z = +14.6; ours at 0

# The panel's back-side parts (HUB75 headers, power connector, capacitors) are
# in unknown places; keep everything else out of this envelope behind it.
PANEL_BACK_PARTS_DEPTH = 10.0
PANEL_BACK_PARTS_SIZE = 104.0

FIT = 0.3                # clearance per side on mating/printed fits
WALL = 2.0               # frame walls
FRAME_DEPTH = 14.6       # frame wall height above its back plate (as in the user's frame)
PLATE = 2.0              # frame back plate
WINDOW = 104.0           # opening in the back plate (as in the user's frame)
OUTER = PANEL + 2 * FIT + 2 * WALL   # 132.6, shared by frame and shell
CORNER_R = 3.0

SHELL_WALL = 2.4
SHELL_BACK = 2.4
GAP_BEHIND_PANEL_PARTS = 3.0   # between the panel's back-side parts and the controller board

# Controller board (hardware/controller), components facing the back wall.
BOARD_STANDOFF = 14.0    # back wall -> component face: fits the HUB75 ribbon plug and J4 wires
BOARD_EDGE_GAP = 0.4     # board bottom edge to the bottom wall (USB-C sits at the edge)
BOARD_X = 10.0           # world x of the board centre
M25_INSERT_D, M25_INSERT_DEPTH = 3.6, 5.0     # M2.5 heat-set insert hole
M3_INSERT_D, M3_INSERT_DEPTH = 4.0, 5.5       # M3 heat-set insert hole

# Controls board (hardware/controls) on the left wall. Heights above its PCB
# from the parts' drawings; marked VERIFY where the drawing wasn't available.
TOGGLE_BODY_H = 8.3      # 2MS1T1B1M1QES body top (bushing base), from its 3D model
TOGGLE_BUSHING_D, TOGGLE_THREAD = 6.0, 5.5     # M6 x 0.75; VERIFY thread length
ENC_BODY_H = 6.5         # EC11E bushing base above PCB; VERIFY
ENC_BUSHING_D, ENC_THREAD = 7.0, 5.0           # M7 x 0.75, 5 mm thread
ENC_SHAFT_D, ENC_SHAFT_L = 6.0, 20.0           # 20 mm shaft from the bushing base
NUT_T = 2.0              # hex nut (+ thin washer) on the outside
CONTROLS_Y = 13.0        # world y of the controls board centre
CONTROLS_WALL_LOCAL = {"SW1": 1.0, "SW2": 2.0}  # wall thickness left under each nut

USB_OPENING = (15.0, 9.5, 3.0)   # w, h, corner r: room for chunky cable overmolds
USB_SPOTFACE = (19.0, 13.5, 1.2)  # outside recess, thins the wall around the opening

# Upright stand. The case stands vertical (no tilt) in two feet.
FOOT_W = 22.0
FOOT_X = 50.0            # |x| of the feet centres (the USB-C cable hangs between them)
FOOT_BASE_T = 4.0        # base thickness under the case (desk level)
FOOT_FRONT = 12.0        # how far the base reaches in front of the front face
FOOT_FRONT_LIP = 1.5     # lip in front of the frame's bottom border; stays below the LEDs
FOOT_BACK = 45.0         # base reach behind the shell's back face
FOOT_REST_H = 40.0       # back rest height above the case bottom
FOOT_REST_T = 4.0
FOOT_SCREW_Y = 25.0      # M3 through the rest into an insert in the shell back, above the case bottom

KEYHOLES = [(-40.0, 45.0), (40.0, 45.0)]   # big-hole centres; slots run up 7 mm
BED = (220.0, 220.0, 250.0)
CONTACT = 0.05           # modelling gap at designed contacts (see place_main)

# Derived z levels.
Z_FRONT = 0.0
Z_PANEL_BACK = Z_FRONT - FRAME_DEPTH
Z_PLATE_BACK = Z_PANEL_BACK - PLATE
Z_PANEL_PARTS = Z_PANEL_BACK - PANEL_BACK_PARTS_DEPTH
BOARD_T = 1.6
Z_BOARD_BACK = Z_PANEL_PARTS - GAP_BEHIND_PANEL_PARTS        # the board's panel-side face
Z_BOARD_COMP = Z_BOARD_BACK - BOARD_T                         # component face
Z_BACK_IN = Z_BOARD_COMP - BOARD_STANDOFF                     # back wall inner face
Z_BACK_OUT = Z_BACK_IN - SHELL_BACK
IN = OUTER / 2 - SHELL_WALL                                   # shell inner half-width
CONTROLS_D = TOGGLE_BODY_H                                    # left wall inner face -> controls PCB component face
X_CONTROLS_COMP = -IN + CONTROLS_D
Z_CONTROLS = (Z_PLATE_BACK + Z_BACK_IN) / 2


def load_positions(board: str) -> dict:
    p = HW / board / "out" / "positions.json"
    if not p.exists():
        sys.exit(f"{p} missing: run `just hw-check {board}` first")
    return json.loads(p.read_text())


CTRL = load_positions("controller")
CTLS = load_positions("controls")
BW, BH = CTRL["board"]["width"], CTRL["board"]["height"]
BOARD_Y = -IN + BOARD_EDGE_GAP + BH / 2


# Board-local (x, y up, z up from the component face) -> world.
def main_xy(x: float, y: float) -> tuple[float, float]:
    """Controller board seen from the back: its +x is world -x."""
    return BOARD_X - x, BOARD_Y + y


def controls_xyz(u: float, v: float, w: float = 0.0) -> tuple[float, float, float]:
    """Controls board on the left wall, components toward the wall: u -> +y, v -> -z, w -> -x."""
    return X_CONTROLS_COMP - w, CONTROLS_Y + u, Z_CONTROLS - v


def trsf(rows, t) -> Location:
    """Location from a 3x3 rotation (row-major) and a translation."""
    g = gp_Trsf()
    g.SetValues(rows[0][0], rows[0][1], rows[0][2], t[0],
                rows[1][0], rows[1][1], rows[1][2], t[1],
                rows[2][0], rows[2][1], rows[2][2], t[2])
    return Location(g)


# --------------------------------------------------------------------- frame
def make_frame() -> Part:
    h = FRAME_DEPTH + PLATE
    body = Pos(0, 0, Z_PLATE_BACK) * Box(OUTER, OUTER, h, align=(Align.CENTER, Align.CENTER, Align.MIN))
    body = fillet(body.edges().filter_by(Axis.Z), CORNER_R)
    pocket = Pos(0, 0, Z_PANEL_BACK) * Box(PANEL + 2 * FIT, PANEL + 2 * FIT, FRAME_DEPTH + 1,
                                           align=(Align.CENTER, Align.CENTER, Align.MIN))
    window = Pos(0, 0, Z_PLATE_BACK - 1) * Box(WINDOW, WINDOW, PLATE + 2, align=(Align.CENTER, Align.CENTER, Align.MIN))
    part = body - pocket - window
    for x, y in PANEL_HOLES:
        part -= Pos(x, y, Z_PLATE_BACK - 1) * Cylinder(1.7, PLATE + 2, align=(Align.CENTER, Align.CENTER, Align.MIN))
    for x, y in STUDS:   # clearance for the panel's locating studs
        part -= Pos(x, y, Z_PLATE_BACK - 1) * Cylinder(STUD_HOLE_D / 2, PLATE + 2, align=(Align.CENTER, Align.CENTER, Align.MIN))
    # Bed-facing (back) outer edge: chamfer, not fillet.
    back_edges = part.edges().group_by(Axis.Z)[0].filter_by(
        lambda e: max(abs(e.center().X), abs(e.center().Y)) > 60)
    return chamfer(back_edges, 0.6)


def small_holes(shape) -> dict[float, list[tuple[float, float]]]:
    """Axis (x, y) of every small vertical cylinder (r < 2.5 mm) in a shape,
    grouped by radius."""
    from OCP.BRepAdaptor import BRepAdaptor_Surface
    from OCP.GeomAbs import GeomAbs_Cylinder
    ref = shape
    out: dict[float, list[tuple[float, float]]] = {}
    for fc in ref.faces():
        a = BRepAdaptor_Surface(fc.wrapped)
        if a.GetType() != GeomAbs_Cylinder:
            continue
        cyl = a.Cylinder()
        d = cyl.Axis().Direction()
        if cyl.Radius() >= 2.5 or abs(abs(d.Z()) - 1) > 1e-6:
            continue
        loc = cyl.Axis().Location()
        xy = (round(loc.X(), 3), round(loc.Y(), 3))
        out.setdefault(round(cyl.Radius(), 3), [])
        if xy not in out[round(cyl.Radius(), 3)]:
            out[round(cyl.Radius(), 3)].append(xy)
    return out


def reference_holes() -> dict[float, list[tuple[float, float]]]:
    """small_holes() of the user's reference frame (only x, y are used, and its
    z axis points the same way as ours: towards the panel's face)."""
    return small_holes(import_step(str(REFERENCE_FRAME)))


STUDS = reference_holes().get(STUD_RADIUS_REF, [])


# --------------------------------------------------------------------- shell
@dataclass
class Features:
    usb: tuple[float, float]           # world x, z of the USB-C opening centre
    buttons: list[tuple[float, float, float]]  # world x, y, z of each button top
    standoffs: list[tuple[float, float]]
    controls: dict                     # name -> world (x, y, z) of shaft axes and holes


def shell_features(main_parts: dict) -> Features:
    p = CTRL["parts"]
    usb_x, _ = main_xy(p["J1"]["x"], p["J1"]["y"])
    usb_z = Z_BOARD_COMP - main_parts["J1_height"] / 2
    buttons = []
    for ref in ("SW1", "SW2"):
        x, y = main_xy(p[ref]["x"], p[ref]["y"])
        buttons.append((x, y, Z_BOARD_COMP - main_parts[f"{ref}_height"]))
    standoffs = [main_xy(p[h]["x"], p[h]["y"]) for h in ("H1", "H2", "H3")]
    c = CTLS["parts"]
    controls = {k: controls_xyz(c[k]["x"], c[k]["y"]) for k in ("SW1", "SW2", "H1", "H2")}
    return Features((usb_x, usb_z), buttons, standoffs, controls)


def make_shell(f: Features) -> Part:
    depth = Z_PLATE_BACK - Z_BACK_OUT
    body = Pos(0, 0, Z_BACK_OUT) * Box(OUTER, OUTER, depth, align=(Align.CENTER, Align.CENTER, Align.MIN))
    body = fillet(body.edges().filter_by(Axis.Z), CORNER_R)
    cavity = Pos(0, 0, Z_BACK_IN) * Box(2 * IN, 2 * IN, depth, align=(Align.CENTER, Align.CENTER, Align.MIN))
    part = body - cavity
    # Bed-facing outer edge chamfer.
    part = chamfer(part.edges().group_by(Axis.Z)[0].filter_by(
        lambda e: max(abs(e.center().X), abs(e.center().Y)) > IN + 0.1), 0.8)
    col_h = Z_PLATE_BACK - Z_BACK_IN

    # Columns over the panel's M3 holes: screws from the back, through the
    # column floor and the frame plate into the panel.
    floor = 4.0
    for x, y in PANEL_HOLES:
        part += Pos(x, y, Z_BACK_IN) * Cylinder(4.0, col_h, align=(Align.CENTER, Align.CENTER, Align.MIN))
        part -= Pos(x, y, Z_BACK_OUT - 1) * Cylinder(1.7, depth + 2, align=(Align.CENTER, Align.CENTER, Align.MIN))
        part -= Pos(x, y, Z_BACK_OUT - 1) * Cylinder(3.25, depth - floor + 1, align=(Align.CENTER, Align.CENTER, Align.MIN))

    # Controller standoffs with M2.5 heat-set inserts.
    for x, y in f.standoffs:
        part += Pos(x, y, Z_BACK_IN) * Cylinder(3.0, BOARD_STANDOFF, align=(Align.CENTER, Align.CENTER, Align.MIN))
        part -= Pos(x, y, Z_BOARD_COMP - M25_INSERT_DEPTH) * Cylinder(
            M25_INSERT_D / 2, M25_INSERT_DEPTH + 0.1, align=(Align.CENTER, Align.CENTER, Align.MIN))

    # USB-C opening in the bottom wall, with an outside recess that thins the wall.
    ux, uz = f.usb
    w, h, r = USB_OPENING
    cut = Plane.XZ.offset(OUTER / 2 + 1) * RectangleRounded(w, h, r)
    part -= Pos(ux, 0, uz) * extrude(cut, SHELL_WALL + 3, dir=(0, 1, 0))
    sw, sh, sd = USB_SPOTFACE
    recess = Plane.XZ.offset(OUTER / 2 + 1) * RectangleRounded(sw, sh, r + 1)
    part -= Pos(ux, 0, uz) * extrude(recess, 1 + sd, dir=(0, 1, 0))

    # Button pinholes: a guide tube from the back wall to just short of each button.
    for x, y, ztop in f.buttons:
        tube_top = ztop - 1.5
        part += Pos(x, y, Z_BACK_IN) * Cylinder(2.25, tube_top - Z_BACK_IN, align=(Align.CENTER, Align.CENTER, Align.MIN))
        part -= Pos(x, y, Z_BACK_OUT - 1) * Cylinder(0.9, tube_top - Z_BACK_OUT + 2, align=(Align.CENTER, Align.CENTER, Align.MIN))

    # Controls on the left wall.
    xw_out, xw_in = -OUTER / 2, -IN
    left = Plane.YZ  # normal +x
    def through(y, z, d):
        return Pos(xw_out - 1, y, z) * (Rot(0, 90, 0) * Cylinder(d / 2, SHELL_WALL + 2, align=(Align.CENTER, Align.CENTER, Align.MIN)))
    def spotface(y, z, d, keep):
        depth_cut = SHELL_WALL - keep
        return Pos(xw_out - 1, y, z) * (Rot(0, 90, 0) * Cylinder(d / 2, 1 + depth_cut, align=(Align.CENTER, Align.CENTER, Align.MIN)))
    _, ey, ez = f.controls["SW1"]
    _, ty, tz = f.controls["SW2"]
    # Encoder: the bushing seats on an inner ring that fills the gap down to
    # its bushing base; the wall is thinned from outside so the nut has thread.
    ring_h = CONTROLS_D - ENC_BODY_H
    part += Pos(xw_in, ey, ez) * (Rot(0, 90, 0) * Cylinder(5.5, ring_h, align=(Align.CENTER, Align.CENTER, Align.MIN)))
    part -= through(ey, ez, ENC_BUSHING_D + 0.5)
    part -= Pos(xw_in - 0.01, ey, ez) * (Rot(0, 90, 0) * Cylinder((ENC_BUSHING_D + 0.5) / 2, ring_h + 0.1, align=(Align.CENTER, Align.CENTER, Align.MIN)))
    part -= spotface(ey, ez, 14.0, CONTROLS_WALL_LOCAL["SW1"])
    part -= through(ty, tz, TOGGLE_BUSHING_D + 0.5)
    part -= spotface(ty, tz, 12.0, CONTROLS_WALL_LOCAL["SW2"])
    # Pillars for the controls board's M3 screws (horizontal inserts).
    for k in ("H1", "H2"):
        _, py, pz = f.controls[k]
        pillar = Pos(xw_in, py - 3.0, Z_BACK_IN) * Box(CONTROLS_D, 6.0, pz + 3.5 - Z_BACK_IN, align=(Align.MIN, Align.MIN, Align.MIN))
        part += pillar
        part -= Pos(xw_in + CONTROLS_D - M3_INSERT_DEPTH, py, pz) * (Rot(0, 90, 0) * Cylinder(
            M3_INSERT_D / 2, M3_INSERT_DEPTH + 0.1, align=(Align.CENTER, Align.CENTER, Align.MIN)))

    # M3 heat-set inserts for the feet's screws, in bosses on the back wall.
    for x, y in foot_screw_points():
        part += Pos(x, y, Z_BACK_IN) * Cylinder(3.5, M3_INSERT_DEPTH + 0.5, align=(Align.CENTER, Align.CENTER, Align.MIN))
        part -= Pos(x, y, Z_BACK_OUT - 0.1) * Cylinder(M3_INSERT_D / 2, M3_INSERT_DEPTH + 0.1, align=(Align.CENTER, Align.CENTER, Align.MIN))

    # Keyholes for wall hanging.
    for x, y in KEYHOLES:
        part -= Pos(x, y, Z_BACK_OUT - 1) * Cylinder(4.25, SHELL_BACK + 2, align=(Align.CENTER, Align.CENTER, Align.MIN))
        part -= Pos(x, y + 3.5, Z_BACK_OUT - 1) * Box(4.4, 7.0, SHELL_BACK + 2, align=(Align.CENTER, Align.CENTER, Align.MIN))
        part -= Pos(x, y + 7.0, Z_BACK_OUT - 1) * Cylinder(2.2, SHELL_BACK + 2, align=(Align.CENTER, Align.CENTER, Align.MIN))
    # The panel's locating studs poke through the frame plate; keep the shell
    # clear of them for STUD_POCKET_DEPTH behind the plate (their height is unknown).
    for x, y in STUDS:
        part -= Pos(x, y, Z_PLATE_BACK - STUD_POCKET_DEPTH) * Cylinder(
            STUD_POCKET_D / 2, STUD_POCKET_DEPTH + 0.5, align=(Align.CENTER, Align.CENTER, Align.MIN))
    return part


# ---------------------------------------------------------------------- feet
def case_to_world() -> Location:
    """Standing pose: upright, so case and world coordinates are the same."""
    return Location()


def make_foot(x_center: float) -> Part:
    """A shoe the case's bottom edge stands in: base under the case (reaching a
    little in front at desk level and well behind), a 1.5 mm lip along the
    frame's bottom border (below the LEDs), and a back rest that an M3 screw
    ties to the shell.

    Built as a side profile (z/y) extruded along x, so it prints on its side
    with no overhangs."""
    yb = -OUTER / 2                 # case bottom face
    zf, zb = Z_FRONT, Z_BACK_OUT    # case front / back faces
    c, t = FIT, FOOT_BASE_T
    ground = yb - c - t
    lip_top = yb + FOOT_FRONT_LIP
    rest_back = zb - c - FOOT_REST_T
    profile = [
        (zf + FOOT_FRONT, ground), (zf + FOOT_FRONT, yb - c),     # front toe, top of the base
        (zf + c + 2.0, yb - c), (zf + c + 2.0, lip_top),          # lip in front of the frame border
        (zf + c, lip_top), (zf + c, yb - c),                       # case front face
        (zb - c, yb - c), (zb - c, yb + FOOT_REST_H),              # under the case, up the back face
        (rest_back, yb + FOOT_REST_H), (rest_back, yb - c),        # back rest
        (zb - FOOT_BACK, yb - c), (zb - FOOT_BACK, ground),        # heel
    ]
    face = make_face(Polyline(*[(x_center - FOOT_W / 2, y, z) for z, y in profile], close=True))
    foot = extrude(face, FOOT_W, dir=(1, 0, 0))
    # M3 clearance through the rest, counterbored for the head from behind.
    hole_y = yb + FOOT_SCREW_Y
    foot -= Pos(x_center, hole_y, rest_back - 1) * Cylinder(1.7, FOOT_REST_T + 2, align=(Align.CENTER, Align.CENTER, Align.MIN))
    foot -= Pos(x_center, hole_y, rest_back - 1) * Cylinder(3.0, 1 + 1.8, align=(Align.CENTER, Align.CENTER, Align.MIN))
    return foot


def foot_screw_points() -> list[tuple[float, float]]:
    """World x, y of the feet's M3 screws into the shell back."""
    return [(sx * FOOT_X, -OUTER / 2 + FOOT_SCREW_Y) for sx in (-1, 1)]


# --------------------------------------------------------------------- boards
def load_board(board: str) -> tuple[Compound, float, dict]:
    """The board's STEP re-centred: board centre at x=y=0, component face at z=0."""
    s = import_step(HW / board / "out" / "board.step")
    pcb = next(ch for ch in s.children if "PCB" in (ch.label or ""))
    bb = pcb.bounding_box()
    shift = Location((-(bb.min.X + bb.max.X) / 2, -(bb.min.Y + bb.max.Y) / 2, -bb.max.Z))
    kids = [ch.moved(shift) for ch in s.children]
    for k, ch in zip(kids, s.children):
        k.label = ch.label
    return Compound(children=kids), bb.size.Z, {}


def part_height_at(board: Compound, x: float, y: float, r: float = 1.5) -> float:
    """Tallest component above the component face near (x, y)."""
    best = 0.0
    for ch in board.children:
        if "PCB" in (ch.label or ""):
            continue
        b = ch.bounding_box()
        if b.min.X - r <= x <= b.max.X + r and b.min.Y - r <= y <= b.max.Y + r:
            best = max(best, b.max.Z)
    return best


def controls_simplified(ctls: Compound) -> Compound:
    """Replace the encoder/toggle models (coarse EasyEDA boxes) with datasheet
    envelopes, and drop the unassembled test-pad header."""
    keep = [ch for ch in ctls.children if ch.label not in ("C202365", "C496169", "pinrow2_p2_54_nopinlabels")]
    p = CTLS["parts"]
    ex, ey = p["SW1"]["x"], p["SW1"]["y"]
    tx, ty = p["SW2"]["x"], p["SW2"]["y"]
    enc = (Pos(ex, ey, 0) * Box(12.0, 12.4, ENC_BODY_H, align=(Align.CENTER, Align.CENTER, Align.MIN))
           + Pos(ex, ey, ENC_BODY_H) * Cylinder(ENC_BUSHING_D / 2, ENC_THREAD, align=(Align.CENTER, Align.CENTER, Align.MIN))
           + Pos(ex, ey, ENC_BODY_H) * Cylinder(ENC_SHAFT_D / 2, ENC_SHAFT_L, align=(Align.CENTER, Align.CENTER, Align.MIN)))
    tog = (Pos(tx, ty, 0) * Box(5.1, 8.2, TOGGLE_BODY_H, align=(Align.CENTER, Align.CENTER, Align.MIN))
           + Pos(tx, ty, TOGGLE_BODY_H) * Cylinder(TOGGLE_BUSHING_D / 2, TOGGLE_THREAD, align=(Align.CENTER, Align.CENTER, Align.MIN))
           + Pos(tx, ty, TOGGLE_BODY_H) * Cylinder(1.3, 15.0, align=(Align.CENTER, Align.CENTER, Align.MIN)))
    enc.label, tog.label = "SW1 encoder (datasheet envelope)", "SW2 toggle (datasheet envelope)"
    return Compound(children=keep + [enc, tog])


def _moved(board: Compound, loc: Location) -> Compound:
    """Move each child (Compound.moved leaves .children where they were)."""
    kids = []
    for ch in board.children:
        k = ch.moved(loc)
        k.label = ch.label
        kids.append(k)
    return Compound(children=kids)


def place_main(board: Compound) -> Compound:
    # CONTACT: the board rests on its standoffs; modelled 0.05 mm off them so
    # the fit check can tell resting from overlapping.
    loc = trsf(((-1, 0, 0), (0, 1, 0), (0, 0, -1)), (BOARD_X, BOARD_Y, Z_BOARD_COMP + CONTACT))
    return _moved(board, loc)


def place_controls(board: Compound) -> Compound:
    _, cy, cz = controls_xyz(0, 0)
    loc = trsf(((0, 0, -1), (1, 0, 0), (0, -1, 0)), (X_CONTROLS_COMP + CONTACT, cy, cz))
    return _moved(board, loc)


def ribbon_plug_envelope() -> Part:
    """IDC plug + cable bend above the HUB75 box header (not in the board model)."""
    p = CTRL["parts"]["J2"]
    x, y = main_xy(p["x"], p["y"])
    return Pos(x, y, Z_BOARD_COMP) * Box(33.0, 9.5, 12.5, align=(Align.CENTER, Align.CENTER, Align.MAX))


def panel_standin() -> Part:
    body = Pos(0, 0, Z_PANEL_BACK) * Box(PANEL, PANEL, PANEL_T, align=(Align.CENTER, Align.CENTER, Align.MIN))
    parts = Pos(0, 0, Z_PANEL_BACK) * Box(PANEL_BACK_PARTS_SIZE, PANEL_BACK_PARTS_SIZE, PANEL_BACK_PARTS_DEPTH,
                                          align=(Align.CENTER, Align.CENTER, Align.MAX))
    return body + parts


# --------------------------------------------------------------------- checks
FAILS: list[str] = []


def check(ok: bool, msg: str):
    print(("  ok   " if ok else "  FAIL ") + msg)
    if not ok:
        FAILS.append(msg)


def overlap(a, b) -> float:
    ba, bb = a.bounding_box(), b.bounding_box()
    if (ba.max.X < bb.min.X or bb.max.X < ba.min.X or ba.max.Y < bb.min.Y or bb.max.Y < ba.min.Y
            or ba.max.Z < bb.min.Z or bb.max.Z < ba.min.Z):
        return 0.0
    for _ in range(2):
        try:
            return (a & b).volume
        except Exception:
            a, b = a.fix(), b.fix()
    return float("nan")


def solids_of(c: Compound) -> list:
    out = []
    for ch in c.children:
        for s in ch.solids():
            s.label = ch.label
            out.append(s)
    return out


def fit_pass(boards: list, case_parts: dict, near: float = 3.0) -> tuple[float, float, str]:
    """For every board solid near a case part: distance first (cheap); only
    touching pairs get a boolean to measure overlap. Returns (worst overlap
    mm3, min positive clearance mm, where)."""
    worst, best, where = 0.0, 1e9, ""
    for bname, board in boards:
        for s in solids_of(board):
            sb = s.bounding_box()
            for pname, part in case_parts.items():
                pb = part.bounding_box()
                if (sb.min.X - near > pb.max.X or pb.min.X - near > sb.max.X or sb.min.Y - near > pb.max.Y
                        or pb.min.Y - near > sb.max.Y or sb.min.Z - near > pb.max.Z or pb.min.Z - near > sb.max.Z):
                    continue
                d = s.distance_to(part)
                if d > 1e-6:
                    # Designed contacts are modelled CONTACT apart; report the
                    # tightest gap that isn't one.
                    if CONTACT + 1e-3 < d < best:
                        best, where = d, f"{bname} {s.label} <-> {pname}"
                    continue
                v = overlap(s, part)
                if v != v or v > 0.01:
                    check(False, f"{bname} {s.label} intersects {pname} ({v:.3f} mm3)")
                    worst = max(worst, v if v == v else 1e9)
    return worst, best, where


# --------------------------------------------------------------------- main
def main():
    OUT.mkdir(exist_ok=True)
    if "--blanks" in sys.argv:
        import blanks
        blanks.build(load_board, controls_simplified, OUT)
        return
    print("loading boards")
    main_raw, main_t, _ = load_board("controller")
    ctls_raw, ctls_t, _ = load_board("controls")
    p = CTRL["parts"]
    heights = {"J1_height": part_height_at(main_raw, p["J1"]["x"], p["J1"]["y"], 0.5)}
    for ref in ("SW1", "SW2"):
        heights[f"{ref}_height"] = part_height_at(main_raw, p[ref]["x"], p[ref]["y"], 0.3)
    print(f"  controller: USB-C {heights['J1_height']:.2f} mm tall, buttons {heights['SW1_height']:.2f} mm")

    f = shell_features(heights)
    print("building parts")
    frame = make_frame()
    shell = make_shell(f)
    feet = [make_foot(-FOOT_X), make_foot(FOOT_X)]
    main_board = place_main(main_raw)
    ctls_board = place_controls(controls_simplified(ctls_raw))
    panel = panel_standin()
    plug = ribbon_plug_envelope()

    print("checks")
    case_parts = {"frame": frame, "shell": shell, "foot L": feet[0], "foot R": feet[1]}
    # Shared hole positions vs. where the boards' parts really are.
    real_enc = next(ch for ch in place_controls(ctls_raw).children if ch.label == "C202365").bounding_box().center()
    ex, ey, ez = f.controls["SW1"]
    check(abs(real_enc.Y - ey) < 0.3 and abs(real_enc.Z - ez) < 0.3,
          f"encoder hole on the encoder axis (model centre off by {math.hypot(real_enc.Y - ey, real_enc.Z - ez):.2f} mm)")
    real_usb = next(ch for ch in main_board.children
                    if ch.bounding_box().center().Y < BOARD_Y - BH / 2 + 8
                    and abs(ch.bounding_box().center().X - f.usb[0]) < 2).bounding_box()
    check(real_usb.min.X >= f.usb[0] - USB_OPENING[0] / 2 and real_usb.max.X <= f.usb[0] + USB_OPENING[0] / 2
          and real_usb.min.Z >= f.usb[1] - USB_OPENING[1] / 2 and real_usb.max.Z <= f.usb[1] + USB_OPENING[1] / 2,
          "USB-C receptacle inside the wall opening")
    # Thread left for the controls' nuts.
    enc_free = ENC_THREAD - (CONTROLS_D - ENC_BODY_H) - CONTROLS_WALL_LOCAL["SW1"]
    tog_free = TOGGLE_THREAD - CONTROLS_WALL_LOCAL["SW2"]
    check(enc_free >= NUT_T, f"encoder thread past the wall {enc_free:.1f} mm >= nut {NUT_T} mm")
    check(tog_free >= NUT_T, f"toggle thread past the wall {tog_free:.1f} mm >= nut {NUT_T} mm")
    check(Z_BOARD_BACK + 1.6 <= Z_PANEL_PARTS - 0.5,
          "controller's through-hole leads clear the panel's back-side parts by 0.5 mm")

    # The panel's locating studs: holes exist in the reference, and both our
    # parts leave them clear (a stud stand-in through the plate and 6 mm back).
    check(len(STUDS) == 2, f"found the panel's 2 locating-stud holes in the reference ({len(STUDS)})")
    for x, y in STUDS:
        stud = Pos(x, y, Z_PLATE_BACK - STUD_POCKET_DEPTH) * Cylinder(
            1.75, Z_PANEL_BACK - Z_PLATE_BACK + STUD_POCKET_DEPTH, align=(Align.CENTER, Align.CENTER, Align.MIN))
        for name, part in (("frame", frame), ("shell", shell)):
            v = overlap(stud, part)
            check(v < 1e-6, f"stud at ({x:+.1f}, {y:+.1f}) clear of the {name} ({v:.3f} mm3)")
    # Frame vs. the user's reference: every small hole in the reference is
    # also in ours, at the same place.
    ours = [xy for pts in small_holes(frame).values() for xy in pts]
    for r, pts in sorted(reference_holes().items()):
        for x, y in pts:
            if min(abs(x), abs(y)) > PANEL / 2 - 2:
                continue  # the reference pocket's corner radii, not holes
            check(any(math.hypot(x - a, y - b) < 0.05 for a, b in ours),
                  f"reference hole r={r} at ({x:+.1f}, {y:+.1f}) present in the frame")
    fbb = frame.bounding_box()
    check(abs(fbb.size.X - OUTER) < 0.01 and abs(fbb.size.Z - (FRAME_DEPTH + PLATE)) < 0.01,
          f"frame outline {fbb.size.X:.1f} x {fbb.size.Z:.1f} mm (reference 132 x 16.6 + {2 * FIT} fit)")

    boards = [("controller", main_board), ("controls", ctls_board),
              ("ribbon plug", Compound(children=[plug])), ("panel", Compound(children=[panel]))]
    worst, clr, where = fit_pass(boards[:3], {**case_parts, "panel": panel})
    w2, _, _ = fit_pass([("controller", main_board)], {"controls board": ctls_board})
    worst = max(worst, w2)
    for a, b in (("frame", "shell"), ("shell", "foot L"), ("shell", "foot R"), ("frame", "foot L"), ("frame", "foot R")):
        v = overlap(case_parts[a], case_parts[b])
        if v > 0.01:
            check(False, f"{a} intersects {b} ({v:.3f} mm3)")
        worst = max(worst, v)
    check(worst <= 0.01, f"no interference between boards, panel and case parts (worst {worst:.3f} mm3)")
    print(f"  tightest gap between boards, case and panel (designed contacts aside): {clr:.2f} mm ({where})")

    # Print bed: each part in its print orientation.
    def fits(part, name):
        s = part.bounding_box().size
        dims = sorted([s.X, s.Y, s.Z])
        ok = dims[1] <= min(BED[:2]) and dims[2] <= max(BED[:2]) and dims[0] <= BED[2]
        check(ok, f"{name} fits the bed ({s.X:.1f} x {s.Y:.1f} x {s.Z:.1f} mm)")
    fits(frame, "frame"); fits(shell, "shell"); fits(feet[0], "foot")

    # Standing stability: upright, the centre of mass must sit over the feet's
    # footprint with margin towards both the front and the back.
    pose = case_to_world()
    masses = [(frame, 1.0), (shell, 1.0), (panel, 1.6)]
    com = Vector(0, 0, 0); tot = 0.0
    for part, density in masses:
        m = part.volume * density
        com += part.moved(pose).center() * m
        tot += m
    com = com / tot
    footprint = feet[0].moved(pose).bounding_box()
    front_m, back_m = footprint.max.Z - com.Z, com.Z - footprint.min.Z
    check(front_m >= 15 and back_m >= 15,
          f"standing upright: centre of mass {front_m:.1f} mm from the front edge, {back_m:.1f} mm from the back edge (>= 15)")
    # Nothing of the stand in front of the screen: whatever is forward of the
    # front face must stay below the LED area and at most 15 mm out.
    for name, ft in (("foot L", feet[0]), ("foot R", feet[1])):
        ahead = ft & (Pos(0, 0, Z_FRONT) * Box(400, 400, 100, align=(Align.CENTER, Align.CENTER, Align.MIN)))
        bb = ahead.bounding_box() if ahead.volume > 0 else None
        ok = bb is None or (bb.max.Y <= -PANEL / 2 - 0.5 and bb.max.Z - Z_FRONT <= 15.0 and bb.size.Y <= 6.0 + FOOT_FRONT_LIP)
        check(ok, f"{name} keeps clear of the screen" + (f" (in front: up to y={bb.max.Y:.1f}, {bb.max.Z:.1f} mm out, {bb.size.Y:.1f} mm tall)" if bb else ""))

    if FAILS:
        print(f"{len(FAILS)} check(s) failed")
        sys.exit(1)

    print("exporting")
    # Print orientations: frame plate-down and shell back-down (both already
    # lowest in z), feet on their side.
    for name, part in (("frame", frame), ("shell", shell), ("foot", Rot(0, 90, 0) * feet[0])):
        export_stl(part, str(OUT / f"{name}.stl"))
    asm = Compound(children=[
        _label(panel, "panel (stand-in)"), _label(frame, "frame"), _label(shell, "shell"),
        _label(feet[0], "foot L"), _label(feet[1], "foot R"),
        _label(main_board, "controller board"), _label(ctls_board, "controls board"),
    ], label="LED panel case")
    export_step(asm, str(OUT / "assembly.step"))
    # Render inputs.
    meshes = {"panel": panel, "frame": frame, "shell": shell, "foot_l": feet[0], "foot_r": feet[1],
              "controller": main_board, "controls": ctls_board}
    (OUT / "render").mkdir(exist_ok=True)
    for name, part in meshes.items():
        export_stl(part, str(OUT / "render" / f"{name}.stl"), tolerance=0.05, angular_tolerance=0.3)
    (OUT / "render" / "pose.json").write_text(json.dumps({"tilt": 0.0}))
    print(f"wrote {OUT}/frame.stl, shell.stl, foot.stl (print 2), assembly.step")

    if "--renders" in sys.argv:
        DOCS.mkdir(exist_ok=True)
        subprocess.run(["blender", "-b", "--factory-startup", "-P", str(HERE / "render.py"), "--",
                        str(OUT / "render"), str(DOCS)], check=True)


def _label(shape, name):
    shape.label = name
    return shape


if __name__ == "__main__":
    main()
