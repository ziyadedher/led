"""JLCPCB BOM from the board's own footprint fields (kikit reads the
schematic, where tscircuit doesn't carry supplier part numbers).

Usage: bom.py board.kicad_pcb out.csv [REF ...]   (REFs are left out: hand-soldered)
"""
import csv, re, sys
from collections import defaultdict
import pcbnew

board, out, skip = sys.argv[1], sys.argv[2], set(sys.argv[3:])
b = pcbnew.LoadBoard(board)
groups: dict[tuple[str, str, str], list[str]] = defaultdict(list)
missing = []
for fp in b.GetFootprints():
    ref = fp.GetReference()
    if ref in skip or not fp.Pads() or fp.GetAttributes() & pcbnew.FP_EXCLUDE_FROM_BOM:
        continue
    fields = {f.GetName(): f.GetText() for f in fp.GetFields()}
    lcsc = fields.get("Supplier Part Number", "").strip()
    if not lcsc:
        if ref.startswith("H"):
            continue  # mounting holes
        missing.append(ref)
    value = fields.get("MPN") or fields.get("Value", "")
    groups[(value, str(fp.GetFPID().GetLibItemName()), lcsc)].append(ref)
with open(out, "w", newline="") as f:
    w = csv.writer(f)
    w.writerow(["Comment", "Designator", "Footprint", "LCSC"])
    natural = lambda r: (re.sub(r"\d+", "", r), int(re.sub(r"\D+", "", r) or 0))
    for (value, footprint, lcsc), refs in sorted(groups.items(), key=lambda kv: min(map(natural, kv[1]))):
        w.writerow([value, ",".join(sorted(refs, key=natural)), footprint, lcsc])
print(f"BOM: {sum(map(len, groups.values()))} parts" + (f"; no LCSC part for {', '.join(sorted(missing))}" if missing else ""))
