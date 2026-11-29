import type { Metadata, Viewport } from "next";
import {
  Archivo_Black,
  Doto,
  Schibsted_Grotesk,
  Fredoka,
  JetBrains_Mono,
  Karla,
  M_PLUS_Rounded_1c,
  Mochiy_Pop_One,
  Nunito,
  Outfit,
  Space_Mono,
  Unbounded,
  VT323,
} from "next/font/google";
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
// Workbench (the default) preloads; every other skin's faces load on demand.
const doto = Doto({ subsets: ["latin"], weight: ["700", "900"], variable: "--font-doto", display: "swap" });
const schibsted = Schibsted_Grotesk({ subsets: ["latin"], weight: ["400", "500", "600", "700", "800"], variable: "--font-schibsted", display: "swap" });
const rounded = M_PLUS_Rounded_1c({ subsets: ["latin"], display: "swap", preload: false, weight: ["500", "700", "800"], variable: "--font-rounded" });
const pop = Mochiy_Pop_One({ subsets: ["latin"], display: "swap", preload: false, weight: "400", variable: "--font-pop" });
const unbounded = Unbounded({ subsets: ["latin"], display: "swap", preload: false, weight: ["500", "600", "700"], variable: "--font-unbounded" });
const outfit = Outfit({ subsets: ["latin"], display: "swap", preload: false, weight: ["400", "500", "600", "700"], variable: "--font-outfit" });
const fredoka = Fredoka({ subsets: ["latin"], display: "swap", preload: false, weight: ["500", "600"], variable: "--font-fredoka" });
const nunito = Nunito({ subsets: ["latin"], display: "swap", preload: false, weight: ["500", "700", "800"], variable: "--font-nunito" });
const archivoBlack = Archivo_Black({ subsets: ["latin"], display: "swap", preload: false, weight: "400", variable: "--font-archivo-black" });
const karla = Karla({ subsets: ["latin"], display: "swap", preload: false, weight: ["500", "700", "800"], variable: "--font-karla" });
const vt323 = VT323({ subsets: ["latin"], display: "swap", preload: false, weight: "400", variable: "--font-vt323" });
const spaceMono = Space_Mono({ subsets: ["latin"], display: "swap", preload: false, weight: ["400", "700"], variable: "--font-spacemono" });

const FONT_VARS = [jetbrainsMono, doto, schibsted, rounded, pop, unbounded, outfit, fredoka, nunito, archivoBlack, karla, vt323, spaceMono]
  .map((f) => f.variable)
  .join(" ");

// Applies the saved skin + colour scheme before first paint (no flash).
// Mirrors utils/appearance.ts; keep the storage key in sync.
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
      </head>
      <body className="font-sans antialiased">{children}</body>
    </html>
  );
}
