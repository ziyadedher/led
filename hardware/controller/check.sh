#!/usr/bin/env bash
# tscircuit (design + placement) -> KiCad export -> fixups -> Freerouting
# -> KiCad DRC -> JLCPCB fab files (gerbers, BOM, CPL) in out/fab.
# Exit status is non-zero if DRC finds errors or unconnected pads.
set -uo pipefail
cd "$(dirname "$0")"; mkdir -p out
FR=$(scripts/freerouting.sh)
T(){ timeout 900 bunx tsci "$@" 2>&1 | grep -v -E "npm notice|render method"; }
T check placement | grep -E "^Errors|^- pcb" | head -20
T export -f kicad_zip -o out/kicad.zip index.circuit.tsx >/dev/null
rm -rf out/kicad && unzip -o -q out/kicad.zip -d out/kicad
B=out/kicad/index.circuit.kicad_pcb
python3 route.py $B $FR 2>&1 | grep -v "^20"
# After routing: the SES import resets footprint text and rule areas.
python3 fixup.py $B
kicad-cli pcb drc --refill-zones --save-board -o out/drc.rpt $B >/dev/null 2>&1
grep -E "Found" out/drc.rpt
grep -E "^\[" out/drc.rpt | sed 's/\].*/]/' | sort | uniq -c | sort -rn
# Hand-soldered: U6 (AS5600L, not stocked at JLCPCB) and J2 (the HUB75
# socket goes on the bottom side, after assembly).
HAND="U6 J2"
kikit fab jlcpcb --no-drc --assembly --schematic out/kicad/index.circuit.kicad_sch \
  --ignore "${HAND// /,}" "$B" out/fab >/dev/null 2>out/fab.log || { cat out/fab.log; exit 1; }
# kikit's BOM comes from the schematic, which lacks supplier part numbers.
python3 bom.py "$B" out/fab/bom.csv $HAND 2>&1 | grep -v "memory leak"
echo "fab: $(ls out/fab | tr '\n' ' ')"
python3 - out/drc.rpt <<'PY'
import re, sys
t = open(sys.argv[1]).read()
errors = len(re.findall(r"^\s+Rule: .*; error$|^\s+Local override; error$", t, re.M))
unconnected = int(re.search(r"Found (\d+) unconnected", t).group(1))
print(f"DRC: {errors} errors, {unconnected} unconnected")
sys.exit(1 if errors or unconnected else 0)
PY
