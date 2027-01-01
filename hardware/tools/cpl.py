"""JLCPCB placement (CPL) file from the board itself, for every footprint that
has a supplier part number.

kikit's CPL only includes parts it finds in the schematic; the panel has no
single schematic, so this uses kikit's own position/rotation maths on the
board directly.

Usage: cpl.py board.kicad_pcb out.csv [REF ...]   (REFs are left out)
"""
import sys

import pcbnew
from kikit.fab.common import (FootprintOrientationHandling, defaultFootprintX, defaultFootprintY,
                              excludeFromPos, footprintOrientation, layerToSide, posDataToFile)

board, out, skip = sys.argv[1], sys.argv[2], set(sys.argv[3:])
b = pcbnew.LoadBoard(board)
offset = b.GetDesignSettings().GetAuxOrigin()
none = (0, 0, 0)
rows = []
for fp in b.GetFootprints():
    fields = {f.GetName(): f.GetText() for f in fp.GetFields()}
    if fp.GetReference() in skip or excludeFromPos(fp) or not fields.get("Supplier Part Number", "").strip():
        continue
    rows.append((fp.GetReference(), defaultFootprintX(fp, offset, none), defaultFootprintY(fp, offset, none),
                 layerToSide(fp.GetLayer()), footprintOrientation(fp, none, FootprintOrientationHandling.KiCad)))
posDataToFile(rows, out)
print(f"CPL: {len(rows)} parts")
