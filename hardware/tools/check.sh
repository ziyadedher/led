#!/usr/bin/env bash
# Build one board: tscircuit (design + placement) -> KiCad export -> GND
# fanout + Freerouting -> stitching/fixups -> KiCad DRC -> JLCPCB fab files
# (gerbers, BOM, placement) and a STEP model in <board>/out.
#
# Usage: tools/check.sh <board dir>
# The board dir holds index.circuit.tsx, its own tscircuit package.json and a
# board.conf setting LAYERS (2 or 4), HAND (designators left out of SMT
# assembly) and POSITIONS (designators whose centres are exported to
# out/positions.json for the case model).
#
# Exit status is non-zero if DRC finds errors or unconnected pads.
set -uo pipefail
TOOLS="$(cd "$(dirname "$0")" && pwd)"
cd "$1" || exit 1
LAYERS=4 HAND="" POSITIONS=""
# shellcheck source=/dev/null
source ./board.conf
export LAYERS
mkdir -p out
FR=$("$TOOLS/freerouting.sh")
PY() { python3 "$@" 2>&1 | grep -v "memory leak"; }
T() { timeout 900 bunx tsci "$@" 2>&1 | grep -v -E "npm notice|render method|unique \"key\""; }

T check placement | grep -E "^Errors|^- pcb" | head -20
T export -f kicad_zip -o out/kicad.zip index.circuit.tsx >/dev/null
rm -rf out/kicad && unzip -o -q out/kicad.zip -d out/kicad
B=out/kicad/index.circuit.kicad_pcb

LAYERS=$LAYERS PY "$TOOLS/route.py" "$B" "$FR" | grep -v "^20"
# After routing: the SES import resets footprint text and rule areas.
PY "$TOOLS/fixup.py" "$B"
kicad-cli pcb drc --refill-zones --save-board -o out/drc.rpt "$B" >/dev/null 2>&1
grep -E "Found" out/drc.rpt
grep -E "^\[" out/drc.rpt | sed 's/\].*/]/' | sort | uniq -c | sort -rn

rm -rf out/fab
# Gerbers from kikit; BOM and CPL from the board's own part numbers (kikit's
# assembly files come from the schematic, which lacks supplier part numbers,
# and its --ignore crashes pcbnew's plotter on some designators).
# kikit occasionally segfaults inside pcbnew's SWIG plotter; one retry clears it.
fab() { kikit fab jlcpcb --no-drc --no-assembly "$B" out/fab >/dev/null 2>out/fab.log; }
fab || { echo "kikit failed, retrying once"; rm -rf out/fab; fab; } || { cat out/fab.log; exit 1; }
# shellcheck disable=SC2086
PY "$TOOLS/bom.py" "$B" out/fab/bom.csv $HAND
# shellcheck disable=SC2086
PY "$TOOLS/cpl.py" "$B" out/fab/pos.csv $HAND
echo "fab: $(ls out/fab | tr '\n' ' ')"
kicad-cli pcb export step --subst-models -f -o out/board.step "$B" >/dev/null 2>&1 \
  && echo "step: out/board.step" || echo "warning: STEP export failed"
if [ -n "$POSITIONS" ]; then
  # shellcheck disable=SC2086
  PY "$TOOLS/positions.py" "$B" out/positions.json $POSITIONS
fi

python3 - out/drc.rpt <<'EOF'
import re, sys
t = open(sys.argv[1]).read()
errors = len(re.findall(r"^\s+Rule: .*; error$|^\s+Local override; error$", t, re.M))
unconnected = int(re.search(r"Found (\d+) unconnected", t).group(1))
print(f"DRC: {errors} errors, {unconnected} unconnected")
sys.exit(1 if errors or unconnected else 0)
EOF
