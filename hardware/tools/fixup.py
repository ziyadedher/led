"""Post-export fixups for tscircuit -> KiCad. Keep this list short and documented."""
import json, sys, pcbnew
from pathlib import Path
path = sys.argv[1]
b = pcbnew.LoadBoard(path)
edge = b.GetBoardEdgesBoundingBox()
for z in b.Zones():
    # tscircuit keepouts forbid footprints; the ESP32 module body must sit over its own antenna keepout.
    if z.GetIsRuleArea():
        z.SetDoNotAllowFootprints(False)
        z.SetLayerSet(pcbnew.LSET.AllCuMask())
    else:
        # Drop unconnected ground-pour fragments instead of leaving floating copper,
        # and join GND pads solidly: thermal spokes don't fit between fine-pitch pads.
        z.SetIslandRemovalMode(pcbnew.ISLAND_REMOVAL_MODE_ALWAYS)
        z.SetPadConnection(pcbnew.ZONE_CONNECTION_FULL)
for fp in b.GetFootprints():
    # Pin-label silk inside footprints (e.g. terminal "pin1") is below
    # fab minimums and overlaps pads: move it to the fab layer.
    for item in fp.GraphicalItems():
        item = item.Cast()
        if isinstance(item, pcbnew.PCB_TEXT) and item.GetTextHeight() < pcbnew.FromMM(0.8):
            item.SetLayer(pcbnew.F_Fab if item.GetLayer() == pcbnew.F_SilkS else pcbnew.B_Fab)
    ref = fp.Reference()
    # JLCPCB needs >= 0.8 mm silk text to be legible; tscircuit emits 0.4-0.7 mm.
    if ref.GetTextHeight() < pcbnew.FromMM(0.8):
        ref.SetTextSize(pcbnew.VECTOR2I(pcbnew.FromMM(0.8), pcbnew.FromMM(0.8)))
        ref.SetTextThickness(pcbnew.FromMM(0.15))
    # Pull reference text back inside the board edge if it got clipped.
    bb = ref.GetBoundingBox()
    if not edge.Contains(bb):
        ref.SetVisible(False)
# GND stitching: tie the top and bottom pours to the In1 plane on a 2 mm
# grid wherever a via fits inside a fill, so no pour fragment floats.
filler = pcbnew.ZONE_FILLER(b)
zones = [z for z in b.Zones() if not z.GetIsRuleArea()]
filler.Fill(zones)
gnd = b.FindNet("GND")
# (Zone.GetLayer() isn't reliable after the layer-count change; use the set.)
pour = {L: z for z in zones if z.GetNetname() == "GND"
        for L in z.GetLayerSet().CuStack() if L in (pcbnew.F_Cu, pcbnew.B_Cu)}
VIA_D, VIA_DRILL, STEP = pcbnew.FromMM(0.6), pcbnew.FromMM(0.3), pcbnew.FromMM(2.0)
keep = pcbnew.FromMM(0.6)  # via radius + clearance, as fill margin
added = 0
if len(pour) == 2:
    x = edge.GetLeft() + STEP
    while x < edge.GetRight():
        y = edge.GetTop() + STEP
        while y < edge.GetBottom():
            p = pcbnew.VECTOR2I(int(x), int(y))
            # Inside either fill with margin on every side (the via then
            # joins that fragment to the In1 plane).
            ok = any(
                all(pour[L].HitTestFilledArea(L, pcbnew.VECTOR2I(p.x + dx, p.y + dy))
                    for dx, dy in [(0, 0), (keep, 0), (-keep, 0), (0, keep), (0, -keep)])
                for L in pour
            )
            # Clear of every track, via and pad on any layer (the via passes
            # through In2.Cu, which carries signals).
            reach = VIA_D // 2 + pcbnew.FromMM(0.35)
            ok = ok and not any(t.HitTest(p, reach) for t in b.GetTracks()) \
                and not any(pad.HitTest(p, reach) for pad in b.GetPads())
            if ok:
                v = pcbnew.PCB_VIA(b)
                v.SetPosition(p)
                v.SetWidth(VIA_D)
                v.SetDrill(VIA_DRILL)
                v.SetNet(gnd)
                b.Add(v)
                added += 1
            y += STEP
        x += STEP
# Fragments the grid missed are GND pads walled in by fine-pitch neighbours
# (e.g. the LIS3DH's LGA pads). Fan one pad per fragment out: a short
# trace away from the part's centre to a small via (fanout.py's size, at
# JLCPCB's minimum for the layer count) into the plane or pour.
filler.Fill(zones)
from fanout import VIA_D as SMALL_D, VIA_DRILL as SMALL_DRILL  # per-layer-count fab minimums
reach = SMALL_D // 2 + pcbnew.FromMM(0.3)
def gnd_vias():
    return [t for t in b.GetTracks() if isinstance(t, pcbnew.PCB_VIA) and t.GetNetname() == "GND"]
def clear(pt, ignore):
    return not any(t.HitTest(pt, reach) for t in b.GetTracks()) and not any(
        p.HitTest(pt, reach) for p in b.GetPads() if p is not ignore)
polys = pour[pcbnew.F_Cu].GetFilledPolysList(pcbnew.F_Cu) if pcbnew.F_Cu in pour else None
done = set()
for pad in b.GetPads():
    if polys is None or pad.GetNetname() != "GND" or pad.GetAttribute() != pcbnew.PAD_ATTRIB_SMD:
        continue
    i = next((i for i in range(polys.OutlineCount()) if polys.Outline(i).PointInside(pad.GetPosition())), None)
    if i is None or i in done or any(polys.Outline(i).PointInside(v.GetPosition()) for v in gnd_vias()):
        continue
    c, f = pad.GetPosition(), pad.GetParent().GetPosition()
    dx, dy = c.x - f.x, c.y - f.y
    out = (1 if dx > 0 else -1, 0) if abs(dx) >= abs(dy) else (0, 1 if dy > 0 else -1)
    dirs = [out] + [d for d in [(1, 0), (-1, 0), (0, 1), (0, -1)] if d != out]
    placed = False
    for ux, uy in dirs:
        for tenth in range(8, 26, 2):
            mm = tenth / 10
            pt = pcbnew.VECTOR2I(c.x + ux * pcbnew.FromMM(mm), c.y + uy * pcbnew.FromMM(mm))
            # The via spot, and the trace to it (0.2 mm wide, 0.2 mm clearance), must be clear
            # of everything except this pad and other GND copper.
            trail = [pcbnew.VECTOR2I(c.x + ux * pcbnew.FromMM(k / 10), c.y + uy * pcbnew.FromMM(k / 10))
                    for k in range(3, tenth + 1)]
            t_reach = pcbnew.FromMM(0.3)
            def hits(q, r):
                return any(t.HitTest(q, r) and t.GetNetname() != "GND" for t in b.GetTracks()) or any(
                    p.HitTest(q, r) for p in b.GetPads() if p is not pad and p.GetNetname() != "GND")
            if hits(pt, reach) or any(t.HitTest(pt, reach) for t in gnd_vias()) or any(hits(q, t_reach) for q in trail):
                continue
            t = pcbnew.PCB_TRACK(b)
            t.SetStart(c); t.SetEnd(pt); t.SetWidth(pcbnew.FromMM(0.2))
            t.SetLayer(pcbnew.F_Cu); t.SetNet(gnd); b.Add(t)
            v = pcbnew.PCB_VIA(b)
            v.SetPosition(pt); v.SetWidth(SMALL_D); v.SetDrill(SMALL_DRILL); v.SetNet(gnd); b.Add(v)
            done.add(i); added += 1
            placed = True
            break
        if placed:
            break
    if not placed:
        # Otherwise a straight trace to an existing GND via within 3 mm.
        for v in sorted(gnd_vias(), key=lambda v: (v.GetPosition() - c).EuclideanNorm()):
            d = (v.GetPosition() - c).EuclideanNorm()
            if d > pcbnew.FromMM(3):
                break
            n = max(2, int(d / pcbnew.FromMM(0.1)))
            vp = v.GetPosition()
            trail = [pcbnew.VECTOR2I(int(c.x + (vp.x - c.x) * k / n), int(c.y + (vp.y - c.y) * k / n))
                     for k in range(3, n)]
            if any(hits(q, pcbnew.FromMM(0.3)) for q in trail):
                continue
            t = pcbnew.PCB_TRACK(b)
            t.SetStart(c); t.SetEnd(vp); t.SetWidth(pcbnew.FromMM(0.2))
            t.SetLayer(pcbnew.F_Cu); t.SetNet(gnd); b.Add(t)
            done.add(i); placed = True
            break
    if not placed:
        print(f"warning: no room to fan out {pad.GetParentFootprint().GetReference()}.{pad.GetNumber()} (GND)")
print("stitching vias:", added)

b.Save(path)

# Footprints are embedded in the board; there is no 'tscircuit' library to
# check them against, so those two checks are noise. (Severities live in
# the project file, which kicad-cli reads next to the board.)
pro = Path(path).with_suffix(".kicad_pro")
d = json.loads(pro.read_text())
sev = d.setdefault("board", {}).setdefault("design_settings", {}).setdefault("rule_severities", {})
sev["lib_footprint_issues"] = "ignore"
sev["lib_footprint_mismatch"] = "ignore"
pro.write_text(json.dumps(d, indent=2))
