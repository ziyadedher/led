import type { Metadata, Viewport } from "next";
import { Doto, JetBrains_Mono, Schibsted_Grotesk } from "next/font/google";
import React from "react";

import "@/globals.css";
import { SKINS } from "@/utils/skins";

const jetbrainsMono = JetBrains_Mono({
  subsets: ["latin"],
  weight: ["400", "500", "600"],
  variable: "--font-jetbrains",
  display: "swap",
});

// Faces for the five skins (src/skins.css picks a display + body pair per
// skin). Workbench is the default, so only its faces preload; the rest
// download when a skin that uses them is chosen. JetBrains Mono: hex codes.
// Workbench (the default) is self-hosted by next/font. The other skins'
// faces come from one Google Fonts stylesheet at runtime (each face only
// downloads once a skin uses it): fetching a dozen families at build time
// made Turbopack's font loader flaky on Vercel.
const doto = Doto({ subsets: ["latin"], weight: ["700", "900"], variable: "--font-doto", display: "swap" });
const schibsted = Schibsted_Grotesk({ subsets: ["latin"], weight: ["400", "500", "600", "700", "800"], variable: "--font-schibsted", display: "swap" });

const FONT_VARS = [jetbrainsMono, doto, schibsted]
  .map((f) => f.variable)
  .join(" ");

// Applies the saved skin + colour scheme before first paint (no flash).
// Mirrors utils/appearance.ts; keep the storage key in sync.
const SKIN_FONTS =
  "https://fonts.googleapis.com/css2?family=M+PLUS+Rounded+1c:wght@500;700;800&family=Mochiy+Pop+One" +
  "&family=Unbounded:wght@500;600;700&family=Outfit:wght@400;500;600;700&family=Fredoka:wght@500;600" +
  "&family=Nunito:wght@500;700;800&family=Archivo+Black&family=Karla:wght@500;700;800&family=VT323" +
  "&family=Space+Mono:wght@400;700&display=swap";

const APPEARANCE_BOOT = `try{var a=JSON.parse(localStorage.getItem("led-appearance")||"{}"),d=document.documentElement;if(${JSON.stringify(SKINS.map((s) => s.id))}.indexOf(a.skin)>=0)d.dataset.skin=a.skin;if(["light","dark","system"].indexOf(a.scheme)>=0)d.dataset.scheme=a.scheme;}catch(e){}`;

export const metadata: Metadata = {
  title: "ziyad's leds",
  description: "Remote control for a fleet of 64×64 LED panels.",
  applicationName: "ziyad's leds",
  appleWebApp: {
    capable: true,
    title: "leds",
    statusBarStyle: "black-translucent",
  },
};

export const viewport: Viewport = {
  themeColor: [
    { media: "(prefers-color-scheme: light)", color: "#fff4f7" },
    { media: "(prefers-color-scheme: dark)", color: "#1f1526" },
  ],
  colorScheme: "light dark",
  // Draw under the notch / home indicator; the shell pads with
  // env(safe-area-inset-*) where it matters.
  viewportFit: "cover",
};

export default function RootLayout({
  children,
}: {
  children: React.ReactNode;
}) {
  return (
    <html lang="en" className={FONT_VARS} data-skin="bench" data-scheme="system" suppressHydrationWarning>
      <head>
        <script dangerouslySetInnerHTML={{ __html: APPEARANCE_BOOT }} />
        <link rel="preconnect" href="https://fonts.googleapis.com" />
        <link rel="preconnect" href="https://fonts.gstatic.com" crossOrigin="" />
        <link rel="stylesheet" href={SKIN_FONTS} />
      </head>
      <body className="font-sans antialiased">{children}</body>
    </html>
  );
}
