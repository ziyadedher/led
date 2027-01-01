"""kikit layout plugin: the controller and the controls board side by side.

kikit's built-in layouts repeat one board; this places two different ones.
`arg` is the path to the second (controls) board. Refs on the second board
get +100 (SW1 -> SW101) and its nets a CTL- prefix, so designators stay
unique for JLCPCB's BOM/CPL and the two boards' nets stay separate (they
only meet through the cable).

It also places the tabs itself (use `tabs: {type: annotation}`): two per
top/bottom edge toward the rails and two on each face between the boards,
each at the free spot nearest its ideal position, so no tab or mouse-bite
lands under a connector, a part near an edge or the antenna keepout.
"""
import re

import pcbnew
from kikit.annotations import TabAnnotation
from kikit.panelize import Origin
from kikit.plugin import LayoutPlugin

MM = pcbnew.FromMM(1)
TAB_W = 4 * MM
KEEP = 2 * MM  # free copper/parts margin around a tab


def _bump(ref: str) -> str:
    m = re.fullmatch(r"([A-Za-z_]+)(\d+)", ref)
    return f"{m.group(1)}{int(m.group(2)) + 100}" if m else f"{ref}_2"


class TwoBoards(LayoutPlugin):
    def buildLayout(self, panel, inputFile, sourceArea):
        first = pcbnew.LoadBoard(inputFile).GetBoardEdgesBoundingBox()
        second = pcbnew.LoadBoard(self.userArg).GetBoardEdgesBoundingBox()
        panel.appendBoard(inputFile, pcbnew.VECTOR2I(0, 0), origin=Origin.Center, tolerance=5 * MM)
        x = first.GetWidth() // 2 + self.hspace + second.GetWidth() // 2
        panel.appendBoard(self.userArg, pcbnew.VECTOR2I(x, 0), origin=Origin.Center,
                          tolerance=5 * MM, inheritDrc=False,  # same rules as the first
                          netRenamer=lambda n, orig: f"CTL-{orig}" if orig else orig,
                          refRenamer=lambda n, orig: _bump(orig))
        self._place_tabs(panel)
        return panel.substrates

    def _place_tabs(self, panel):
        boxes = []
        for fp in panel.board.GetFootprints():
            if fp.GetReference().startswith("KiKit"):
                continue
            bb = fp.GetBoundingBox(False)  # without text
            boxes.append((bb.GetLeft(), bb.GetTop(), bb.GetRight(), bb.GetBottom()))
        for z in panel.board.Zones():  # keepouts (the ESP32 antenna)
            if z.GetIsRuleArea():
                bb = z.GetBoundingBox()
                boxes.append((bb.GetLeft(), bb.GetTop(), bb.GetRight(), bb.GetBottom()))

        def free(cx, cy, horizontal):
            hw = TAB_W // 2 + KEEP
            x0, x1 = (cx - hw, cx + hw) if horizontal else (cx - KEEP, cx + KEEP)
            y0, y1 = (cy - KEEP, cy + KEEP) if horizontal else (cy - hw, cy + hw)
            return not any(a < x1 and c > x0 and b < y1 and d > y0 for a, b, c, d in boxes)

        def pick(lo, hi, ideal, at, horizontal):
            cands = range(lo + TAB_W, hi - TAB_W, MM // 2)
            ok = [c for c in cands if (free(c, at, True) if horizontal else free(at, c, False))]
            if not ok:
                raise RuntimeError("no free spot for a panel tab")
            return min(ok, key=lambda c: abs(c - ideal))

        subs = panel.substrates
        for i, s in enumerate(subs):
            minx, miny, maxx, maxy = (int(v) for v in s.bounds())
            w = maxx - minx
            for y, d in ((miny, (0, 1)), (maxy, (0, -1))):  # toward the top/bottom rails
                for f in (0.25, 0.75):
                    x = pick(minx, maxx, minx + int(w * f), y, True)
                    s.annotations.append(TabAnnotation(None, (x, y), d, TAB_W))
            # Faces between the boards: the first board's right edge, the second's left.
            h = maxy - miny
            if i == 0:
                xs, d = maxx, (-1, 0)
            else:
                xs, d = minx, (1, 0)
            for f in (0.3, 0.7):
                y = pick(miny, maxy, miny + int(h * f), xs, False)
                s.annotations.append(TabAnnotation(None, (xs, y), d, TAB_W))
