import type { OverlayKind } from "@/utils/live";

/**
 * 8×8 pixel-art glyphs for the reactions, drawn as crisp SVG squares so
 * the buttons look like tiny LED panels rather than generic emoji.
 * Each letter maps to a color in PALETTE; '.' is unlit.
 */
const PALETTE: Record<string, string> = {
  r: "#ff3d6a",
  p: "#ff8fb8",
  w: "#fff6e8",
  y: "#ffd23f",
  o: "#ff8a2c",
  k: "#2a1500",
  g: "#7ce04a",
  c: "#4de0e0",
  b: "#4da3ff",
  m: "#d65cff",
  a: "#ffbd59",
};

export const GLYPHS: Record<OverlayKind | "doodle", string[]> = {
  hearts: [
    "........",
    ".rr.rr..",
    "rwrrrrr.",
    "rrrrrrr.",
    ".rrrrr..",
    "..rrr...",
    "...r....",
    "........",
  ],
  confetti: [
    "y.....c.",
    "..m.....",
    ".....y..",
    ".g......",
    "....c..m",
    "..y.....",
    "m.....g.",
    "...b....",
  ],
  fireworks: [
    "...y....",
    ".o.y.o..",
    "..yyy...",
    "yyywyyy.",
    "..yyy...",
    ".o.y.o..",
    "...y....",
    "........",
  ],
  sparkle: [
    "...w....",
    "...a....",
    "..awa...",
    "wawwwaw.",
    "..awa...",
    "...a..w.",
    "...w....",
    "......w.",
  ],
  smile: [
    "..yyyy..",
    ".yyyyyy.",
    "yykyykyy",
    "yykyykyy",
    "ykyyyyky",
    "yykkkkyy",
    ".yyyyyy.",
    "..yyyy..",
  ],
  ripple: [
    "..cccc..",
    ".c....c.",
    "c..bb..c",
    "c.b..b.c",
    "c.b..b.c",
    "c..bb..c",
    ".c....c.",
    "..cccc..",
  ],
  ping: [
    "aaa..aaa",
    "a......a",
    "a......a",
    "...oo...",
    "...oo...",
    "a......a",
    "a......a",
    "aaa..aaa",
  ],
  toast: [
    "........",
    "wwwwwwww",
    "w......w",
    "w.o.o.ow",
    "w......w",
    "wwwwwwww",
    "..ww....",
    "..w.....",
  ],
  doodle: [
    "........",
    ".m......",
    "m.m...b.",
    "...m.b.b",
    "....m...",
    "......o.",
    ".....o..",
    "....o...",
  ],
};

export function PixelGlyph({
  kind,
  className,
}: {
  kind: OverlayKind | "doodle";
  className?: string;
}) {
  const rows = GLYPHS[kind];
  return (
    <svg
      viewBox="0 0 8 8"
      aria-hidden
      shapeRendering="crispEdges"
      className={className}
    >
      {rows.flatMap((row, y) =>
        row.split("").map((ch, x) =>
          ch === "." ? null : (
            <rect
              key={`${x}-${y}`}
              x={x + 0.08}
              y={y + 0.08}
              width={0.84}
              height={0.84}
              rx={0.18}
              fill={PALETTE[ch]}
            />
          ),
        ),
      )}
    </svg>
  );
}
