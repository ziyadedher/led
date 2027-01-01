"""GND fanout: a short trace from every GND SMD pad to a via into the GND plane or pour.

Done before autorouting, while the board is empty, so every pad gets room;
the tracks and vias are locked so Freerouting routes around them.
"""
import os
import pcbnew

# JLCPCB minimum vias: 0.4/0.2 mm on 4 layers, 0.5/0.3 mm drill on 2.
if os.environ.get("LAYERS", "4") == "4":
    VIA_D, VIA_DRILL = pcbnew.FromMM(0.45), pcbnew.FromMM(0.2)
else:
    VIA_D, VIA_DRILL = pcbnew.FromMM(0.6), pcbnew.FromMM(0.3)
TRACE_W = pcbnew.FromMM(0.25)
CLEAR = pcbnew.FromMM(0.2)


def fanout(b: pcbnew.BOARD) -> tuple[int, list[str]]:
    gnd = b.FindNet("GND")
    keepouts = [z for z in b.Zones() if z.GetIsRuleArea()]
    added, failed = 0, []

    def blocked(pt, reach, pad):
        for p in b.GetPads():
            # (SWIG hands out a new proxy per call, so no `is`.) Paste-only pads have no copper.
            if p.m_Uuid == pad.m_Uuid or not (p.IsOnCopperLayer() or p.GetAttribute() == pcbnew.PAD_ATTRIB_NPTH):
                continue
            # Other GND pads may sit close to a GND via, but not under it.
            r = reach if p.GetNetname() != "GND" else VIA_D // 2
            if p.HitTest(pt, r):
                return True
        if any(t.HitTest(pt, reach) for t in b.GetTracks()):
            return True
        if any(z.HitTestFilledArea(pcbnew.F_Cu, pt) or z.Outline().Contains(pt) for z in keepouts):
            return True
        inside = b.GetBoardEdgesBoundingBox()
        inside.Inflate(-(VIA_D // 2 + pcbnew.FromMM(0.3)))  # JLCPCB wants copper 0.3 mm from the edge
        return not inside.Contains(pt)

    for pad in b.GetPads():
        if pad.GetNetname() != "GND" or pad.GetAttribute() != pcbnew.PAD_ATTRIB_SMD:
            continue
        if not pad.IsOnLayer(pcbnew.F_Cu):
            continue
        # Big pads (the module's exposed pad) join the pour directly.
        if min(pad.GetSize().x, pad.GetSize().y) > pcbnew.FromMM(2):
            continue
        c, f = pad.GetPosition(), pad.GetParentFootprint().GetPosition()
        dx, dy = c.x - f.x, c.y - f.y
        out = (1 if dx > 0 else -1, 0) if abs(dx) >= abs(dy) else (0, 1 if dy > 0 else -1)
        dirs = [out] + [d for d in [(0, 1), (0, -1), (1, 0), (-1, 0)] if d != out]
        # Start just past the pad's own extent.
        half = max(pad.GetSize().x, pad.GetSize().y) // 2
        placed = False
        for ux, uy in dirs:
            for step in range(0, 16):
                dist = half + VIA_D // 2 + CLEAR + pcbnew.FromMM(0.1) * step
                pt = pcbnew.VECTOR2I(c.x + ux * dist, c.y + uy * dist)
                if blocked(pt, VIA_D // 2 + CLEAR, pad):
                    continue
                n = max(2, dist // pcbnew.FromMM(0.1))
                trail = [pcbnew.VECTOR2I(c.x + ux * dist * k // n, c.y + uy * dist * k // n) for k in range(1, n)]
                if any(blocked(q, TRACE_W // 2 + CLEAR, pad) for q in trail if not pad.HitTest(q, 0)):
                    continue
                t = pcbnew.PCB_TRACK(b)
                t.SetStart(c); t.SetEnd(pt); t.SetWidth(TRACE_W)
                t.SetLayer(pcbnew.F_Cu); t.SetNet(gnd); t.SetLocked(True); b.Add(t)
                v = pcbnew.PCB_VIA(b)
                v.SetPosition(pt); v.SetWidth(VIA_D); v.SetDrill(VIA_DRILL)
                v.SetNet(gnd); v.SetLocked(True); b.Add(v)
                added += 1
                placed = True
                break
            if placed:
                break
        if not placed:
            failed.append(f"{pad.GetParentFootprint().GetReference()}.{pad.GetNumber()}")
    return added, failed
