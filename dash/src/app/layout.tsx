import type { Metadata, Viewport } from "next";
import { Archivo, JetBrains_Mono } from "next/font/google";
import React from "react";

import "@/globals.css";

const jetbrainsMono = JetBrains_Mono({
  subsets: ["latin"],
  weight: ["400", "500", "600"],
  variable: "--font-jetbrains",
  display: "swap",
});

// One family, two voices: Archivo's width axis gives the wordmark and
// mode names a wide, engraved-label feel (font-display) while body copy
// stays at normal width. JetBrains Mono is kept for hex values only.
const archivo = Archivo({
  subsets: ["latin"],
  axes: ["wdth"],
  variable: "--font-body",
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
  themeColor: "#191b1d",
  colorScheme: "dark",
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
      className={`dark ${jetbrainsMono.variable} ${archivo.variable}`}
    >
      <body className="font-sans antialiased">{children}</body>
    </html>
  );
}
