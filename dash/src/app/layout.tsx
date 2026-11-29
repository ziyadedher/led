import type { Metadata, Viewport } from "next";
import { JetBrains_Mono, M_PLUS_Rounded_1c, Mochiy_Pop_One } from "next/font/google";
import React from "react";

import "@/globals.css";

const jetbrainsMono = JetBrains_Mono({
  subsets: ["latin"],
  weight: ["400", "500", "600"],
  variable: "--font-jetbrains",
  display: "swap",
});

// Pocket Glow type: a rounded body face and one bubbly display face for
// the wordmark, mode names and readouts. JetBrains Mono: hex codes only.
const rounded = M_PLUS_Rounded_1c({
  subsets: ["latin"],
  weight: ["500", "700", "800"],
  variable: "--font-body",
  display: "swap",
});

const pop = Mochiy_Pop_One({
  subsets: ["latin"],
  weight: "400",
  variable: "--font-pop",
  display: "swap",
});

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
    <html
      lang="en"
      className={`${jetbrainsMono.variable} ${rounded.variable} ${pop.variable}`}
    >
      <body className="font-sans antialiased">{children}</body>
    </html>
  );
}
