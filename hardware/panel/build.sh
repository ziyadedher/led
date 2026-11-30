#!/usr/bin/env bash
# The panel that actually gets ordered: one controller and one controls board
# side by side on a single 4-layer JLCPCB panel (mouse-bite corner tabs, top
# and bottom rails with tooling holes and fiducials). JLCPCB treats it as one
# design: one setup fee, one stencil, and parts both boards use (the 6-way
# JST-SH) loaded once.
#
# Needs both boards built first (`just hw-check controller`, `just hw-check
# controls`). Writes out/panel.kicad_pcb, out/drc.rpt and out/fab/ (gerbers,
# bom.csv, pos.csv). Exits non-zero on any DRC error or unconnected pad.
set -uo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
TOOLS="$HERE/../tools"
cd "$HERE" || exit 1
for b in controller controls; do
  [ -f "../$b/out/kicad/index.circuit.kicad_pcb" ] || { echo "build $b first: just hw-check $b"; exit 1; }
done
PY() { python3 "$@" 2>&1 | grep -v "memory leak"; }
rm -rf out && mkdir -p out
PYTHONPATH="$TOOLS" kikit panelize -p panel.json \
  ../controller/out/kicad/index.circuit.kicad_pcb out/panel.kicad_pcb 2>&1 | grep -v "memory leak" || true
[ -f out/panel.kicad_pcb ] || { echo "panelize failed"; exit 1; }
kicad-cli pcb drc --refill-zones --save-board -o out/drc.rpt out/panel.kicad_pcb >/dev/null 2>&1
grep -E "Found" out/drc.rpt
grep -E "^\[" out/drc.rpt | sed 's/\].*/]/' | sort | uniq -c | sort -rn

# Gerbers from kikit; BOM and CPL from the board's own part numbers (kikit's
# assembly files come from a schematic, and the panel has two).
kikit fab jlcpcb --no-drc --no-assembly out/panel.kicad_pcb out/fab >/dev/null 2>out/fab.log || { cat out/fab.log; exit 1; }
PY "$TOOLS/bom.py" out/panel.kicad_pcb out/fab/bom.csv
PY "$TOOLS/cpl.py" out/panel.kicad_pcb out/fab/pos.csv
echo "fab: $(ls out/fab | tr '\n' ' ')"

python3 - out/drc.rpt <<'PYEOF'
import re, sys
t = open(sys.argv[1]).read()
errors = len(re.findall(r"^\s+Rule: .*; error$|^\s+Local override; error$", t, re.M))
unconnected = int(re.search(r"Found (\d+) unconnected", t).group(1))
print(f"DRC: {errors} errors, {unconnected} unconnected")
sys.exit(1 if errors or unconnected else 0)
PYEOF
