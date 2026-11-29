"""Export footprint centres for the case model.

Usage: positions.py board.kicad_pcb out.json REF [REF ...]

Coordinates are mm relative to the board's centre, +x right and +y toward the
top edge as seen from the component side (KiCad's y points down; this flips
it), with the board outline size alongside. A footprint's centre is its
origin, which for the encoder and toggle is the shaft/bushing axis.
"""
import json, sys
import pcbnew

board, out, refs = sys.argv[1], sys.argv[2], sys.argv[3:]
b = pcbnew.LoadBoard(board)
outline = pcbnew.SHAPE_POLY_SET()
b.GetBoardPolygonOutlines(outline, True)
edge = outline.BBox()  # the outline itself, not padded by the edge line width
cx, cy = edge.GetCenter().x, edge.GetCenter().y
mm = lambda v: round(pcbnew.ToMM(v), 3)
data = {"board": {"width": mm(edge.GetWidth()), "height": mm(edge.GetHeight()),
                  "thickness": mm(b.GetDesignSettings().GetBoardThickness())},
        "parts": {}}
for ref in refs:
    fp = b.FindFootprintByReference(ref)
    if fp is None:
        sys.exit(f"positions.py: no footprint {ref}")
    p = fp.GetPosition()
    entry = {"x": mm(p.x - cx), "y": mm(cy - p.y), "value": fp.GetValue()}
    holes = [pad for pad in fp.Pads() if pad.GetAttribute() == pcbnew.PAD_ATTRIB_NPTH]
    if holes:
        entry["hole_diameter"] = mm(holes[0].GetDrillSize().x)
    data["parts"][ref] = entry
with open(out, "w") as f:
    json.dump(data, f, indent=2)
print(f"positions: {out} ({', '.join(refs)})")
