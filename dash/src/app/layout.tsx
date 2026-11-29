import type { Metadata, Viewport } from "next";
import {
  Baloo_2,
  Bungee,
  Chewy,
  IBM_Plex_Mono,
  JetBrains_Mono,
  M_PLUS_Rounded_1c,
  Mochiy_Pop_One,
  Nunito,
  Quicksand,
  Rubik,
  Silkscreen,
} from "next/font/google";
import React from "react";

import "@/globals.css";

const jetbrainsMono = JetBrains_Mono({
  subsets: ["latin"],
  weight: ["400", "500", "600"],
  variable: "--font-jetbrains",
  display: "swap",
});

// Faces for the five skins (src/skins.css picks a display + body pair per
// skin). Pocket Glow is the default, so only its faces preload; the rest
// download when a skin that uses them is chosen. JetBrains Mono: hex codes.
const rounded = M_PLUS_Rounded_1c({ subsets: ["latin"], weight: ["500", "700", "800"], variable: "--font-rounded", display: "swap" });
const pop = Mochiy_Pop_One({ subsets: ["latin"], weight: "400", variable: "--font-pop", display: "swap" });
const bungee = Bungee({ subsets: ["latin"], display: "swap", preload: false, weight: "400", variable: "--font-bungee" });
const rubik = Rubik({ subsets: ["latin"], display: "swap", preload: false, weight: ["500", "700", "800"], variable: "--font-rubik" });
const baloo = Baloo_2({ subsets: ["latin"], display: "swap", preload: false, weight: ["600", "800"], variable: "--font-baloo" });
const quicksand = Quicksand({ subsets: ["latin"], display: "swap", preload: false, weight: ["500", "700"], variable: "--font-quicksand" });
const silkscreen = Silkscreen({ subsets: ["latin"], display: "swap", preload: false, weight: "400", variable: "--font-silkscreen" });
const plexMono = IBM_Plex_Mono({ subsets: ["latin"], display: "swap", preload: false, weight: ["500", "700"], variable: "--font-plexmono" });
const chewy = Chewy({ subsets: ["latin"], display: "swap", preload: false, weight: "400", variable: "--font-chewy" });
const nunito = Nunito({ subsets: ["latin"], display: "swap", preload: false, weight: ["500", "700", "800"], variable: "--font-nunito" });

const FONT_VARS = [jetbrainsMono, rounded, pop, bungee, rubik, baloo, quicksand, silkscreen, plexMono, chewy, nunito]
  .map((f) => f.variable)
  .join(" ");

// Applies the saved skin + colour scheme before first paint (no flash).
// Mirrors utils/appearance.ts; keep the storage key in sync.
const APPEARANCE_BOOT = `try{var a=JSON.parse(localStorage.getItem("led-appearance")||"{}"),d=document.documentElement;if(a.skin)d.dataset.skin=a.skin;if(a.scheme)d.dataset.scheme=a.scheme;}catch(e){}`;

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
    <html lang="en" className={FONT_VARS} data-skin="pocket" data-scheme="system" suppressHydrationWarning>
      <head>
        <script dangerouslySetInnerHTML={{ __html: APPEARANCE_BOOT }} />
      </head>
      <body className="font-sans antialiased">{children}</body>
    </html>
  );
}
