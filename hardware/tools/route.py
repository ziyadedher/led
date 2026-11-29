"""Route the exported (unrouted) KiCad board with Freerouting, using KiCad's own design rules."""
import os, subprocess, sys, pcbnew
from fanout import fanout
from pathlib import Path
pcb, fr = Path(sys.argv[1]), sys.argv[2]
b = pcbnew.LoadBoard(str(pcb))
# Strip any partial copper tscircuit left so Freerouting owns all routing.
for t in list(b.GetTracks()):
    b.Delete(t)  # Delete, not Remove: Remove leaves SWIG proxies that crash later calls
# LAYERS=4 (the default): JLCPCB's standard stackup (JLC04161H-7628). F.Cu
# signals over a solid GND plane on In1.Cu, In2.Cu a third routing layer,
# B.Cu signals plus GND pour. In1 is marked as a power layer so Freerouting
# treats it as a plane (GND pads drop vias into it) rather than routing on it.
# LAYERS=2: plain two-layer board with GND pours on both sides.
if os.environ.get("LAYERS", "4") == "4":
    b.SetCopperLayerCount(4)
    edge = b.GetBoardEdgesBoundingBox()
    gnd = b.FindNet("GND")
    b.SetLayerType(pcbnew.In1_Cu, pcbnew.LT_POWER)
    z = pcbnew.ZONE(b)
    z.SetLayer(pcbnew.In1_Cu)
    z.SetNet(gnd)
    z.SetLocalClearance(pcbnew.FromMM(0.25))
    z.SetIslandRemovalMode(pcbnew.ISLAND_REMOVAL_MODE_ALWAYS)
    o = z.Outline()
    o.NewOutline()
    for x, y in [(edge.GetLeft(), edge.GetTop()), (edge.GetRight(), edge.GetTop()),
                 (edge.GetRight(), edge.GetBottom()), (edge.GetLeft(), edge.GetBottom())]:
        o.Append(x, y)
    b.Add(z)
# Keepouts (the ESP32 antenna) apply to every copper layer, not just the outer two.
for z in b.Zones():
    if z.GetIsRuleArea():
        z.SetLayerSet(pcbnew.LSET.AllCuMask())
ds = b.GetDesignSettings()
nc = ds.m_NetSettings.GetDefaultNetclass()
nc.SetClearance(pcbnew.FromMM(0.2)); nc.SetTrackWidth(pcbnew.FromMM(0.25))
nc.SetViaDiameter(pcbnew.FromMM(0.6)); nc.SetViaDrill(pcbnew.FromMM(0.3))
ds.m_HoleToHoleMin = pcbnew.FromMM(0.25); ds.m_HoleClearance = pcbnew.FromMM(0.25)
# Freerouting necks down to ~0.125 mm at fine-pitch pads; JLCPCB's minimum is
# 0.09 mm on 4 layers and 0.127 mm on 2.
ds.m_TrackMinWidth = pcbnew.FromMM(0.1 if os.environ.get("LAYERS", "4") == "4" else 0.127)
# Power nets get fat traces.
power = pcbnew.NETCLASS("Power")
power.SetClearance(pcbnew.FromMM(0.2)); power.SetTrackWidth(pcbnew.FromMM(0.8))
power.SetViaDiameter(pcbnew.FromMM(0.8)); power.SetViaDrill(pcbnew.FromMM(0.4))
ds.m_NetSettings.SetNetclass("Power", power)
for pat in ["V5_IN", "V5_SYS", "V3_3", "VBUS", "VBUS_F"]:
    ds.m_NetSettings.SetNetclassPatternAssignment(pat, "Power")
b.SynchronizeNetsAndNetClasses(True)
work = pcb.parent
n, failed = fanout(b)
print(f"GND fanout: {n} vias" + (f"; no room for {', '.join(failed)}" if failed else ""))
pcbnew.ExportSpecctraDSN(b, str(work / "board.dsn"))
subprocess.run([fr, "-de", str(work / "board.dsn"), "-do", str(work / "board.ses"), "-mp", "50"], check=True,
               stdout=subprocess.DEVNULL)
assert pcbnew.ImportSpecctraSES(b, str(work / "board.ses"))
b.Save(str(pcb))
print("tracks:", len(b.GetTracks()))
