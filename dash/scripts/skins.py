#!/usr/bin/env python3
"""Generate dash/src/skins.css: the five looks the dash can wear.

Each skin is a full token set (colour, type, radius, depth) in a light and
a dark variant. The page picks one with <html data-skin="…"> and a colour
scheme with data-scheme="light|dark|system". Run after editing:

    python3 dash/scripts/skins.py

It refuses to write if any text pair drops below WCAG AA (4.5:1).
"""
from pathlib import Path

INK_ON = "accent-ink"

SKINS = {
    "pocket": {
        "name": "Pocket Glow", "blurb": "Candy pink toy remote",
        "fonts": ("--font-pop", "--font-rounded"), "display_weight": 400,
        "radius": (10, 16, 24, 32), "bw": "1.5px",
        "bezel": ("#3b2141", "#24122a"),
        "light": dict(bg="#fff4f7", surface="#ffffff", surface2="#ffe4ec", surface3="#ffd6e2", hairline="#f3cbd8", border="#f3cbd8", strong="#a87a8f",
                      text="#3b2141", muted="#6d4f74", faint="#7f6386", accent="#ff6f9f", deep="#c23466", ink="#3b2141",
                      live="#43d9a3", live_text="#0f7350", amber="#ffc83d", amber_text="#8a5a00", danger="#c9284a", sky="#5ab3ff", screen="#140c18",
                      key="0 3px 0 0 #e9b5c6", key_accent="0 3px 0 0 #c23466", float="0 12px 32px -12px rgb(59 33 65 / 0.35)"),
        "dark": dict(bg="#1f1526", surface="#2b1e33", surface2="#3a2843", surface3="#45304f", hairline="#4a3654", border="#4a3654", strong="#7a6185",
                     text="#fcf0f6", muted="#d5bfdb", faint="#ae97b4", accent="#ff83ad", deep="#ff5e97", ink="#3b2141",
                     live="#5be8b6", live_text="#5be8b6", amber="#ffd35c", amber_text="#ffd35c", danger="#ff7385", sky="#78c2ff", screen="#0c070f",
                     key="0 3px 0 0 #160e1b", key_accent="0 3px 0 0 #c43b6e", float="0 12px 32px -12px rgb(0 0 0 / 0.75)"),
    },
    "arcade": {
        "name": "Arcade", "blurb": "Neon cabinet, magenta bezel",
        "fonts": ("--font-bungee", "--font-rubik"), "display_weight": 400,
        "radius": (6, 8, 12, 16), "bw": "2px",
        "bezel": ("#e0217a", "#8f0f4b"),
        "light": dict(bg="#f3f0ff", surface="#ffffff", surface2="#e6e0ff", surface3="#d9d0ff", hairline="#d6cdf7", border="#cfc4f5", strong="#7d6fb8",
                      text="#1a1240", muted="#43386e", faint="#5c5288", accent="#00c2d6", deep="#00707f", ink="#0b0820",
                      live="#22d38b", live_text="#0a7a4c", amber="#ffcc00", amber_text="#7a5c00", danger="#c2185b", sky="#7b61ff", screen="#07061a",
                      key="0 4px 0 0 #7d6fb8", key_accent="0 4px 0 0 #00707f", float="0 14px 36px -14px rgb(26 18 64 / 0.4)"),
        "dark": dict(bg="#0d0b26", surface="#17143a", surface2="#221d52", surface3="#2c2666", hairline="#2f2a63", border="#3a3378", strong="#6b62b8",
                     text="#f2eeff", muted="#c9c0ff", faint="#a59bdc", accent="#22e6f5", deep="#22e6f5", ink="#07061a",
                     live="#3df5a8", live_text="#3df5a8", amber="#ffd93d", amber_text="#ffd93d", danger="#ff5c9a", sky="#a594ff", screen="#04030f",
                     key="0 4px 0 0 #05041a", key_accent="0 4px 0 0 #0a8f9c", float="0 14px 36px -14px rgb(0 0 0 / 0.8)"),
    },
    "sherbet": {
        "name": "Sherbet", "blurb": "Soft scoops of peach and mint",
        "fonts": ("--font-baloo", "--font-quicksand"), "display_weight": 800,
        "radius": (14, 22, 28, 36), "bw": "1.5px",
        "bezel": ("#8fd8c4", "#5fae99"),
        "light": dict(bg="#fff6ee", surface="#ffffff", surface2="#ffe9d6", surface3="#ffdcbf", hairline="#f5d2b8", border="#f5d2b8", strong="#b07f5e",
                      text="#4a2c1d", muted="#744d3b", faint="#86604c", accent="#ff9a62", deep="#a8471a", ink="#3d1f0f",
                      live="#5fd3a8", live_text="#1d7a57", amber="#ffd166", amber_text="#7d5a00", danger="#c23b3b", sky="#7cc4ff", screen="#1e1413",
                      key="0 8px 18px -10px rgb(168 71 26 / 0.45)", key_accent="0 8px 18px -8px rgb(255 120 60 / 0.6)", float="0 18px 40px -18px rgb(74 44 29 / 0.35)"),
        "dark": dict(bg="#1c2a29", surface="#243534", surface2="#2e4342", surface3="#38504e", hairline="#3a5250", border="#3f5856", strong="#6f8f8b",
                     text="#fdf3ea", muted="#e0cdbf", faint="#b9a596", accent="#ffab7a", deep="#ffab7a", ink="#3d1f0f",
                     live="#7ae6c0", live_text="#7ae6c0", amber="#ffd98a", amber_text="#ffd98a", danger="#ff8a7a", sky="#9fd3ff", screen="#120c0b",
                     key="0 8px 18px -10px rgb(0 0 0 / 0.6)", key_accent="0 8px 18px -8px rgb(255 140 90 / 0.45)", float="0 18px 40px -18px rgb(0 0 0 / 0.7)"),
    },
    "pixel": {
        "name": "Pixel Pea", "blurb": "Chunky pixels on a pea-green LCD",
        "fonts": ("--font-silkscreen", "--font-plexmono"), "display_weight": 400,
        "radius": (2, 4, 6, 10), "bw": "2px",
        "bezel": ("#c4c4b8", "#8d8d84"),
        "light": dict(bg="#e9efd0", surface="#f4f7e4", surface2="#dbe4b8", surface3="#cdd9a3", hairline="#b9c78c", border="#a9b87a", strong="#6d7a45",
                      text="#1f2a10", muted="#3c4a22", faint="#4a582c", accent="#8bc34a", deep="#3d6b17", ink="#1f2a10",
                      live="#3fbf6b", live_text="#1f6b38", amber="#e0b20f", amber_text="#6b5500", danger="#a82a20", sky="#4c9be0", screen="#10160a",
                      key="3px 3px 0 0 #1f2a10", key_accent="3px 3px 0 0 #1f2a10", float="5px 5px 0 0 rgb(31 42 16 / 0.9)"),
        "dark": dict(bg="#10160a", surface="#18210f", surface2="#222e16", surface3="#2c3b1d", hairline="#33442a", border="#3d4f28", strong="#6f8a4a",
                     text="#dff0b8", muted="#b8cf8a", faint="#93a96a", accent="#a3d65c", deep="#a3d65c", ink="#10160a",
                     live="#5be38a", live_text="#5be38a", amber="#f2cc3d", amber_text="#f2cc3d", danger="#ff7a6b", sky="#7bb8f0", screen="#060a03",
                     key="3px 3px 0 0 #000000", key_accent="3px 3px 0 0 #000000", float="5px 5px 0 0 rgb(0 0 0 / 0.9)"),
    },
    "sticker": {
        "name": "Sticker Book", "blurb": "Bold outlines and bright primaries",
        "fonts": ("--font-chewy", "--font-nunito"), "display_weight": 400,
        "radius": (8, 12, 16, 20), "bw": "2.5px",
        "bezel": ("#2f6bff", "#1d1d2b"),
        "light": dict(bg="#eef6ff", surface="#ffffff", surface2="#fff3b0", surface3="#ffe680", hairline="#c3d0e8", border="#1d1d2b", strong="#1d1d2b",
                      text="#1d1d2b", muted="#3f3f55", faint="#52526b", accent="#ff5a5a", deep="#b81f1f", ink="#1d1d2b",
                      live="#1fbf6b", live_text="#11703f", amber="#ffc400", amber_text="#6e5500", danger="#b81f1f", sky="#2f6bff", screen="#1d1d2b",
                      key="3px 3px 0 0 #1d1d2b", key_accent="3px 3px 0 0 #1d1d2b", float="6px 6px 0 0 #1d1d2b"),
        "dark": dict(bg="#1b2330", surface="#243044", surface2="#2f3d55", surface3="#3a4a66", hairline="#3f4d68", border="#e8edf7", strong="#e8edf7",
                     text="#f4f6fb", muted="#cdd5e6", faint="#a9b4cc", accent="#ff6b6b", deep="#ff8a8a", ink="#1d1d2b",
                     live="#3ddc84", live_text="#3ddc84", amber="#ffd23f", amber_text="#ffd23f", danger="#ff8a8a", sky="#6f9bff", screen="#0e121a",
                     key="3px 3px 0 0 #05070b", key_accent="3px 3px 0 0 #05070b", float="6px 6px 0 0 #05070b"),
    },
}


def lum(h):
    h = h.lstrip("#")
    r, g, b = (int(h[i:i + 2], 16) / 255 for i in (0, 2, 4))
    f = lambda c: c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4
    return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)


def contrast(a, b):
    x, y = sorted((lum(a), lum(b)), reverse=True)
    return (x + 0.05) / (y + 0.05)


def check(skin, scheme, c):
    problems = []
    pairs = [("text", g) for g in ("bg", "surface", "surface2")] + [("muted", g) for g in ("bg", "surface", "surface2")] + \
            [("faint", g) for g in ("bg", "surface")] + [("ink", "accent"), ("deep", "bg"), ("deep", "surface"),
            ("live_text", "bg"), ("amber_text", "bg"), ("danger", "bg"), ("danger", "surface"), ("ink", "live"), ("ink", "amber")]
    for fg, bg in pairs:
        r = contrast(c[fg], c[bg])
        if r < 4.5:
            problems.append(f"{skin}/{scheme}: {fg} on {bg} = {r:.2f}")
    return problems


def block(c, skin):
    return "\n".join([
        f"  --color-bg: {c['bg']};", f"  --color-surface: {c['surface']};", f"  --color-surface-2: {c['surface2']};",
        f"  --color-surface-3: {c['surface3']};", f"  --color-hairline: {c['hairline']};", f"  --color-border: {c['border']};",
        f"  --color-border-strong: {c['strong']};", f"  --color-text: {c['text']};", f"  --color-text-muted: {c['muted']};",
        f"  --color-text-dim: {c['muted']};", f"  --color-text-faint: {c['faint']};", f"  --color-accent: {c['accent']};",
        f"  --color-accent-deep: {c['deep']};", f"  --color-accent-glow: {c['accent']};", f"  --color-accent-ink: {c['ink']};",
        f"  --color-accent-fade: color-mix(in srgb, {c['accent']} 22%, transparent);",
        f"  --color-phosphor: {c['live']};", f"  --color-phosphor-text: {c['live_text']};",
        f"  --color-phosphor-fade: color-mix(in srgb, {c['live']} 30%, transparent);",
        f"  --color-amber: {c['amber']};", f"  --color-amber-text: {c['amber_text']};", f"  --color-danger: {c['danger']};",
        f"  --color-sky: {c['sky']};", f"  --color-screen: {c['screen']};",
        f"  --shadow-key: {c['key']};", f"  --shadow-key-accent: {c['key_accent']};", f"  --shadow-float: {c['float']};",
        f"  --shadow-bezel: 0 6px 0 0 {skin['bezel'][1]}, 0 18px 40px -16px rgb(0 0 0 / 0.35);",
    ])


def main():
    out = ["/* Generated by dash/scripts/skins.py: edit that file, not this one. */", ""]
    problems = []
    for key, s in SKINS.items():
        problems += check(key, "light", s["light"]) + check(key, "dark", s["dark"])
        sm, md, lg, xl = s["radius"]
        display, body = s["fonts"]
        shared = "\n".join([
            f"  --font-sans: var({body}), ui-rounded, system-ui, sans-serif;",
            f"  --font-mono: var({body}), ui-monospace, monospace;",
            f"  --font-display: var({display}), var({body}), system-ui, sans-serif;",
            f"  --display-weight: {s['display_weight']};",
            f"  --radius-sm: {sm}px;", f"  --radius-md: {md}px;", f"  --radius-lg: {lg}px;", f"  --radius-xl: {xl}px;",
            f"  --radius-control: {md}px;", f"  --radius-card: {lg}px;", f"  --pg-bw: {s['bw']};",
            f"  --color-bezel: {s['bezel'][0]};", f"  --color-bezel-edge: {s['bezel'][1]};",
        ])
        sel = f'[data-skin="{key}"]'
        out.append(f"/* {s['name']}: {s['blurb']} */")
        out.append(f"{sel} {{\n{shared}\n{block(s['light'], s)}\n  color-scheme: light;\n}}")
        dark = f"{block(s['dark'], s)}\n  color-scheme: dark;"
        out.append(f'{sel}[data-scheme="dark"] {{\n{dark}\n}}')
        out.append(f'@media (prefers-color-scheme: dark) {{\n  {sel}[data-scheme="system"] {{\n' +
                   "\n".join("  " + l for l in dark.splitlines()) + "\n  }\n}")
        out.append("")
    if problems:
        raise SystemExit("contrast failures:\n" + "\n".join(problems))
    Path(__file__).resolve().parent.parent.joinpath("src/skins.css").write_text("\n".join(out))
    print(f"wrote {len(SKINS)} skins")


if __name__ == "__main__":
    main()
