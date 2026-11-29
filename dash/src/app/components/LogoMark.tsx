const HEART = ["01010", "11111", "11111", "01110", "00100"];

/**
 * The logo: a tiny LED panel showing a heart. Drawn as SVG on an exact
 * 5×5 grid so the heart sits dead centre at any size; colours come from
 * the active skin (bezel, screen, accent).
 */
export function LogoMark({ size = 34, className }: { size?: number; className?: string }) {
  const pitch = 9;
  const start = 32 - 2 * pitch;
  return (
    <svg
      aria-hidden
      viewBox="0 0 64 64"
      width={size}
      height={size}
      className={`shrink-0 ${className ?? ""}`}
    >
      <rect width="64" height="64" rx="16" fill="var(--color-bezel)" />
      <rect x="6" y="6" width="52" height="52" rx="11" fill="var(--color-screen)" />
      {HEART.flatMap((row, y) =>
        row.split("").map((c, x) => (
          <circle
            key={`${x}-${y}`}
            cx={start + x * pitch}
            cy={start + y * pitch}
            r={c === "1" ? 3.6 : 3.2}
            fill={c === "1" ? "var(--color-accent)" : "rgb(255 255 255 / 0.1)"}
          />
        )),
      )}
    </svg>
  );
}
