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

GRAIN = ("url(\"data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='160' height='160'>"
         "<filter id='n'><feTurbulence type='fractalNoise' baseFrequency='.9' numOctaves='2' stitchTiles='stitch'/>"
         "<feColorMatrix values='0 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 .55 0'/></filter>"
         "<rect width='100%' height='100%' filter='url(%23n)'/></svg>\")")

SKINS = {
    "bench": {
        "name": "Workbench", "blurb": "Warm graphite bench, LED orange",
        "fonts": ("--font-doto", "--font-schibsted"), "mono": "--font-jetbrains", "display_weight": 900,
        "radius": (10, 12, 16, 22), "bw": "1px",
        "bezel": ("#1d1b17", "#0d0c0a"),
        "light": dict(bg="#f1eee8", surface="#faf8f4", surface2="#e9e4db", surface3="#ded7cb", hairline="#ddd6ca", border="#d3cbbd", strong="#8b8275",
                      text="#211c16", muted="#4a4238", faint="#5e564b", accent="#ff8a2c", deep="#a84c0c", ink="#1c1006",
                      live="#22b573", live_text="#0f6b43", amber="#f0a020", amber_text="#7a4d00", danger="#c8243c", sky="#3b8fd9", screen="#0b0a09",
                      key="inset 0 1px 0 0 rgb(255 255 255 / 0.7), 0 10px 24px -14px rgb(60 40 20 / 0.35)",
                      key_accent="0 0 20px -4px rgb(255 138 44 / 0.55)", float="0 18px 44px -18px rgb(60 40 20 / 0.4)",
                      page="radial-gradient(70% 40% at 50% -5%, rgb(255 138 44 / 0.12), transparent 70%), radial-gradient(rgb(60 40 20 / 0.07) 1px, transparent 1.2px)"),
        "dark": dict(bg="#0b0a09", surface="#13120f", surface2="#1a1915", surface3="#23211c", hairline="#25231e", border="#302d27", strong="#4a453c",
                     text="#efebe4", muted="#c6c0b5", faint="#918a7f", accent="#ff8a2c", deep="#ff9d4d", ink="#1c1006",
                     live="#5dffa9", live_text="#5dffa9", amber="#ffbd59", amber_text="#ffbd59", danger="#ff5c70", sky="#6fb8ff", screen="#020202",
                     key="inset 0 1px 0 0 rgb(255 255 255 / 0.04), 0 12px 32px -16px rgb(0 0 0 / 0.8)",
                     key_accent="0 0 20px -2px rgb(255 138 44 / 0.35), 0 0 60px -20px rgb(255 138 44 / 0.35)",
                     float="0 20px 50px -20px rgb(0 0 0 / 0.95)",
                     page="radial-gradient(70% 40% at 50% -5%, rgb(255 138 44 / 0.14), transparent 70%), radial-gradient(rgb(255 240 220 / 0.035) 1px, transparent 1.2px)"),
        "extra": """
[data-skin="bench"] body { background-size: auto, 18px 18px; }
[data-skin="bench"] .font-display { letter-spacing: 0.02em; }
[data-skin="bench"] h1 .font-display,
[data-skin="bench"] h2.font-display { color: var(--color-accent); text-shadow: 0 0 14px color-mix(in srgb, var(--color-accent) 35%, transparent); }
[data-skin="bench"] .pg-bezel {
  background: linear-gradient(160deg, #1d1b17, #0d0c0a 55%, #151310);
  box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.06), 0 24px 60px -24px rgb(0 0 0 / 0.9), 0 0 0 1px rgb(0 0 0 / 0.6);
}
[data-skin="bench"] .pg-bezel::before, [data-skin="bench"] .pg-bezel::after { display: none; }
[data-skin="bench"] .pg-option[aria-checked="true"],
[data-skin="bench"] .pg-option[aria-pressed="true"],
[data-skin="bench"] .pg-option[aria-selected="true"] { box-shadow: 0 0 14px -4px var(--color-accent); }
""",
    },
    "pocket": {
        "name": "Pocket Glow", "blurb": "Candy pink toy remote",
        "fonts": ("--font-pop", "--font-rounded"), "display_weight": 400,
        "radius": (10, 16, 24, 32), "bw": "1.5px",
        "bezel": ("#3b2141", "#24122a"),
        "light": dict(bg="#fff4f7", surface="#ffffff", surface2="#ffe4ec", surface3="#ffd6e2", hairline="#f3cbd8", border="#f3cbd8", strong="#a87a8f",
                      text="#3b2141", muted="#6d4f74", faint="#7f6386", accent="#ff6f9f", deep="#c23466", ink="#3b2141",
                      live="#43d9a3", live_text="#0f7350", amber="#ffc83d", amber_text="#8a5a00", danger="#c9284a", sky="#5ab3ff", screen="#140c18",
                      key="0 3px 0 0 #e9b5c6", key_accent="0 3px 0 0 #c23466", float="0 12px 32px -12px rgb(59 33 65 / 0.35)",
                      page="radial-gradient(70% 40% at 50% -5%, rgb(255 111 159 / 0.12), transparent 70%), radial-gradient(50% 40% at 100% 100%, rgb(67 217 163 / 0.10), transparent 70%)"),
        "dark": dict(bg="#1f1526", surface="#2b1e33", surface2="#3a2843", surface3="#45304f", hairline="#4a3654", border="#4a3654", strong="#7a6185",
                     text="#fcf0f6", muted="#d5bfdb", faint="#ae97b4", accent="#ff83ad", deep="#ff5e97", ink="#3b2141",
                     live="#5be8b6", live_text="#5be8b6", amber="#ffd35c", amber_text="#ffd35c", danger="#ff7385", sky="#78c2ff", screen="#0c070f",
                     key="0 3px 0 0 #160e1b", key_accent="0 3px 0 0 #c43b6e", float="0 12px 32px -12px rgb(0 0 0 / 0.75)",
                     page="radial-gradient(70% 40% at 50% -5%, rgb(255 131 173 / 0.12), transparent 70%)"),
    },
    "aurora": {
        "name": "Aurora Glass", "blurb": "Frosted glass over drifting colour",
        "fonts": ("--font-unbounded", "--font-outfit"), "display_weight": 600,
        "radius": (12, 18, 24, 30), "bw": "1px",
        "bezel": ("#2a2560", "#17143d"),
        "light": dict(bg="#eef0ff", surface="rgb(255 255 255 / 0.62)", surface2="rgb(255 255 255 / 0.42)", surface3="rgb(255 255 255 / 0.3)",
                      hairline="rgb(80 70 160 / 0.16)", border="rgb(255 255 255 / 0.85)", strong="#8c86c4",
                      text="#1e1b4b", muted="#4a467a", faint="#5a568a", accent="#5b4bf0", deep="#4436c9", ink="#ffffff",
                      live="#2ec4a6", live_text="#0b7a66", amber="#ffb84d", amber_text="#8a5200", danger="#c42a62", sky="#4cc9f0", screen="#0c0a1f",
                      key="inset 0 1px 0 0 rgb(255 255 255 / 0.9), 0 8px 24px -12px rgb(60 40 140 / 0.35)",
                      key_accent="0 10px 26px -10px rgb(91 75 240 / 0.6)", float="0 20px 50px -20px rgb(40 30 110 / 0.45)",
                      page="radial-gradient(55% 55% at 5% 0%, #ffb3e6 0%, transparent 65%), radial-gradient(50% 55% at 95% 5%, #8fe3ff 0%, transparent 65%), radial-gradient(60% 60% at 70% 100%, #b9a8ff 0%, transparent 65%), radial-gradient(45% 45% at 15% 95%, #a8f5d8 0%, transparent 65%)",
                      solid=dict(surface="#f7f8ff", surface2="#f2f3ff")),
        "dark": dict(bg="#0b0a1f", surface="rgb(255 255 255 / 0.07)", surface2="rgb(255 255 255 / 0.11)", surface3="rgb(255 255 255 / 0.16)",
                     hairline="rgb(255 255 255 / 0.1)", border="rgb(255 255 255 / 0.16)", strong="#6f6aa8",
                     text="#f1f0ff", muted="#c6c3ee", faint="#9d99cc", accent="#8f84ff", deep="#b1a9ff", ink="#0b0a1f",
                     live="#48e5c2", live_text="#48e5c2", amber="#ffc76b", amber_text="#ffc76b", danger="#ff6b9a", sky="#6fd6ff", screen="#05040f",
                     key="inset 0 1px 0 0 rgb(255 255 255 / 0.12), 0 8px 24px -12px rgb(0 0 0 / 0.6)",
                     key_accent="0 10px 30px -10px rgb(143 132 255 / 0.55)", float="0 24px 60px -24px rgb(0 0 0 / 0.8)",
                     page="radial-gradient(55% 50% at 15% -5%, rgb(46 196 166 / 0.55), transparent 70%), radial-gradient(55% 55% at 90% 5%, rgb(109 93 252 / 0.65), transparent 70%), radial-gradient(65% 55% at 50% 110%, rgb(214 51 108 / 0.45), transparent 70%)",
                     solid=dict(surface="#1a1930", surface2="#202036")),
        "extra": """
[data-skin="aurora"] body { background-attachment: fixed; }
[data-skin="aurora"] .pg-key,
[data-skin="aurora"] .pg-option,
[data-skin="aurora"] .pg-float {
  -webkit-backdrop-filter: blur(16px) saturate(1.5);
  backdrop-filter: blur(16px) saturate(1.5);
}
[data-skin="aurora"] .pg-bezel {
  background: linear-gradient(145deg, #3b3480, #17143d);
  box-shadow: inset 0 1px 0 0 rgb(255 255 255 / 0.25), 0 24px 60px -24px rgb(30 20 90 / 0.7);
}
[data-skin="aurora"] .pg-bezel::before, [data-skin="aurora"] .pg-bezel::after { display: none; }
""",
    },
    "clay": {
        "name": "Clay", "blurb": "Puffy, squeezable, made of putty",
        "fonts": ("--font-fredoka", "--font-nunito"), "display_weight": 600,
        "radius": (16, 24, 32, 40), "bw": "0px",
        "bezel": ("#ff9b85", "#d9735e"),
        "light": dict(bg="#e9eef6", surface="#f3f6fb", surface2="#e1e8f2", surface3="#d6dfec", hairline="#d0dae8", border="#d0dae8", strong="#8a97ad",
                      text="#26324a", muted="#4b5873", faint="#56637e", accent="#ffb3a1", deep="#a8432c", ink="#3a1f18",
                      live="#7fd9b9", live_text="#1f7357", amber="#ffd479", amber_text="#7d5800", danger="#bf3149", sky="#8ec5ff", screen="#1a1d29",
                      key="inset 3px 3px 6px rgb(255 255 255 / 0.9), inset -4px -4px 8px rgb(120 135 170 / 0.25), 6px 8px 16px -6px rgb(120 135 170 / 0.45)",
                      key_accent="inset 3px 3px 6px rgb(255 255 255 / 0.55), inset -4px -4px 8px rgb(168 67 44 / 0.25), 6px 8px 16px -6px rgb(168 67 44 / 0.4)",
                      float="12px 16px 32px -12px rgb(120 135 170 / 0.5)",
                      page="none"),
        "dark": dict(bg="#222838", surface="#2b3245", surface2="#333b51", surface3="#3c455d", hairline="#3d465c", border="#3d465c", strong="#75809b",
                     text="#eef2fa", muted="#c8d0e2", faint="#a3adc4", accent="#ffb3a1", deep="#ffb3a1", ink="#3a1f18",
                     live="#7fd9b9", live_text="#7fd9b9", amber="#ffd479", amber_text="#ffd479", danger="#ff8a9b", sky="#9fcfff", screen="#12141c",
                     key="inset 2px 2px 5px rgb(255 255 255 / 0.08), inset -3px -3px 7px rgb(0 0 0 / 0.35), 6px 8px 16px -6px rgb(0 0 0 / 0.6)",
                     key_accent="inset 2px 2px 5px rgb(255 255 255 / 0.35), inset -3px -3px 7px rgb(168 67 44 / 0.35), 6px 8px 16px -6px rgb(0 0 0 / 0.6)",
                     float="12px 16px 32px -12px rgb(0 0 0 / 0.7)", page="none"),
        "extra": """
[data-skin="clay"] .pg-option { box-shadow: var(--shadow-key); }
[data-skin="clay"] .pg-option[aria-checked="true"],
[data-skin="clay"] .pg-option[aria-pressed="true"],
[data-skin="clay"] .pg-option[aria-selected="true"] { box-shadow: var(--shadow-key-accent); }
[data-skin="clay"] .pg-key:active:not(:disabled) {
  transform: scale(0.97);
  box-shadow: inset 4px 4px 10px rgb(120 135 170 / 0.35), inset -3px -3px 6px rgb(255 255 255 / 0.6);
}
[data-skin="clay"] .pg-bezel {
  box-shadow: inset 6px 6px 12px rgb(255 255 255 / 0.35), inset -8px -8px 16px rgb(150 60 40 / 0.35), 10px 14px 28px -10px rgb(150 60 40 / 0.5);
}
""",
    },
    "riso": {
        "name": "Riso", "blurb": "Fluoro inks printed slightly off",
        "fonts": ("--font-archivo-black", "--font-karla"), "display_weight": 400,
        "radius": (4, 6, 8, 12), "bw": "1.5px",
        "bezel": ("#0078bf", "#1d2f6f"),
        "light": dict(bg="#f2f0ea", surface="#fbfaf6", surface2="#ffe3f1", surface3="#ffd0e8", hairline="#c9c6d8", border="#1d2f6f", strong="#1d2f6f",
                      text="#1d2f6f", muted="#3d4f8f", faint="#4a5a96", accent="#ff48b0", deep="#b0106c", ink="#0f1940",
                      live="#00a95c", live_text="#00703d", amber="#ffe800", amber_text="#5e5400", danger="#d0213a", sky="#0078bf", screen="#121a3a",
                      key="3px 3px 0 0 #ff48b0", key_accent="3px 3px 0 0 #0078bf", float="6px 6px 0 0 rgb(0 120 191 / 0.55)",
                      page="none"),
        "dark": dict(bg="#161a2e", surface="#1e2340", surface2="#2a2650", surface3="#35305f", hairline="#39406a", border="#f2efe4", strong="#f2efe4",
                     text="#f6f3e8", muted="#d3d0e6", faint="#aeabc9", accent="#ff6bc0", deep="#ff8fd0", ink="#161a2e",
                     live="#2ee08a", live_text="#2ee08a", amber="#ffe94d", amber_text="#ffe94d", danger="#ff6b7d", sky="#4cb3ff", screen="#0a0d1c",
                     key="3px 3px 0 0 #ff48b0", key_accent="3px 3px 0 0 #ffe800", float="6px 6px 0 0 rgb(255 72 176 / 0.5)", page="none"),
        "extra": """
[data-skin="riso"] body::after {
  content: "";
  position: fixed;
  inset: 0;
  pointer-events: none;
  z-index: 100;
  background-image: """ + GRAIN + """;
  opacity: 0.22;
  mix-blend-mode: multiply;
}
[data-skin="riso"][data-scheme="dark"] body::after { mix-blend-mode: screen; opacity: 0.12; }
@media (prefers-color-scheme: dark) { [data-skin="riso"][data-scheme="system"] body::after { mix-blend-mode: screen; opacity: 0.12; } }
[data-skin="riso"] .font-display { letter-spacing: 0.01em; text-shadow: 2px 1px 0 color-mix(in srgb, var(--color-accent) 70%, transparent); }
[data-skin="riso"] .pg-bezel { box-shadow: 5px 5px 0 0 #ff48b0; }
[data-skin="riso"] .pg-bezel::before, [data-skin="riso"] .pg-bezel::after { display: none; }
""",
    },
    "crt": {
        "name": "Terminal", "blurb": "Phosphor green on a humming CRT",
        "fonts": ("--font-vt323", "--font-spacemono"), "display_weight": 400,
        "radius": (0, 2, 2, 6), "bw": "1.5px",
        "bezel": ("#c9c7b8", "#9a988a"),
        "light": dict(bg="#f4f8f1", surface="#fbfdf9", surface2="#e3f2df", surface3="#d2ead0", hairline="#b9d5b5", border="#2f6b3a", strong="#2f6b3a",
                      text="#0f3a1c", muted="#2a5536", faint="#3a6646", accent="#2f9e4f", deep="#1f6b34", ink="#06200f",
                      live="#2f9e4f", live_text="#1f6b34", amber="#e0a100", amber_text="#6b4d00", danger="#b3261e", sky="#2b7bb9", screen="#050a05",
                      key="none", key_accent="none", float="8px 8px 0 0 rgb(47 107 58 / 0.25)",
                      page="repeating-linear-gradient(180deg, transparent 0 28px, rgb(47 158 79 / 0.07) 28px 56px)"),
        "dark": dict(bg="#050a05", surface="#0a140b", surface2="#10200f", surface3="#163016", hairline="#1a3a1c", border="#2bd65a", strong="#2bd65a",
                     text="#8dff9a", muted="#5fdc71", faint="#47b858", accent="#8dff9a", deep="#8dff9a", ink="#031003",
                     live="#8dff9a", live_text="#8dff9a", amber="#ffcc66", amber_text="#ffcc66", danger="#ff6e6e", sky="#7fd4ff", screen="#020502",
                     key="0 0 14px -4px rgb(141 255 154 / 0.45)", key_accent="0 0 18px -2px rgb(141 255 154 / 0.6)", float="0 0 28px -6px rgb(141 255 154 / 0.4)",
                     page="radial-gradient(80% 70% at 50% 40%, rgb(141 255 154 / 0.06), transparent 75%)"),
        "extra": """
[data-skin="crt"] .font-display { font-size-adjust: 0.62; }
[data-skin="crt"] .pg-key:not(.pg-key--icon)::before { content: "["; opacity: 0.55; margin-right: -2px; }
[data-skin="crt"] .pg-key:not(.pg-key--icon)::after { content: "]"; opacity: 0.55; margin-left: -2px; }
[data-skin="crt"] .pg-option { border-radius: 0; }
[data-skin="crt"][data-scheme="dark"] body,
[data-skin="crt"][data-scheme="dark"] .pg-float { text-shadow: 0 0 6px rgb(141 255 154 / 0.45); }
[data-skin="crt"][data-scheme="dark"] body::after {
  content: "";
  position: fixed;
  inset: 0;
  pointer-events: none;
  z-index: 100;
  background: repeating-linear-gradient(180deg, rgb(0 0 0 / 0.22) 0 1px, transparent 1px 3px);
}
@media (prefers-color-scheme: dark) {
  [data-skin="crt"][data-scheme="system"] body,
  [data-skin="crt"][data-scheme="system"] .pg-float { text-shadow: 0 0 6px rgb(141 255 154 / 0.45); }
  [data-skin="crt"][data-scheme="system"] body::after {
    content: "";
    position: fixed;
    inset: 0;
    pointer-events: none;
    z-index: 100;
    background: repeating-linear-gradient(180deg, rgb(0 0 0 / 0.22) 0 1px, transparent 1px 3px);
  }
}
[data-skin="crt"] .pg-bezel {
  background: linear-gradient(160deg, #d8d6c8, #a9a797);
  box-shadow: inset 0 2px 0 0 rgb(255 255 255 / 0.6), 0 6px 0 0 #8a887b;
}
""",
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
    c = {**c, **c.get("solid", {})}
    problems = []
    pairs = [("text", g) for g in ("bg", "surface", "surface2")] + [("muted", g) for g in ("bg", "surface", "surface2")] + \
            [("faint", g) for g in ("bg", "surface")] + [("ink", "accent"), ("deep", "bg"), ("deep", "surface"),
            ("live_text", "bg"), ("amber_text", "bg"), ("danger", "bg"), ("danger", "surface")]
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
        f"  --page-bg: {c['page']};",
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
            f"  --font-mono: var({s.get('mono', body)}), ui-monospace, monospace;",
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
        if s.get("extra"):
            out.append(s["extra"].strip())
        out.append("")
    if problems:
        raise SystemExit("contrast failures:\n" + "\n".join(problems))
    Path(__file__).resolve().parent.parent.joinpath("src/skins.css").write_text("\n".join(out))
    print(f"wrote {len(SKINS)} skins")


if __name__ == "__main__":
    main()
