import type { Metadata, Viewport } from "next";
import { Doto, Schibsted_Grotesk, JetBrains_Mono } from "next/font/google";
import React from "react";

import "@/globals.css";

const jetbrainsMono = JetBrains_Mono({
  subsets: ["latin"],
  weight: ["400", "500", "600"],
  variable: "--font-jetbrains",
  display: "swap",
});

const bodySans = Schibsted_Grotesk({
  subsets: ["latin"],
  weight: ["400", "500", "600", "700"],
  variable: "--font-body",
  display: "swap",
});

// Dot-matrix display face: the panel's own idiom, used for the
// wordmark, mode names and big numerals only (never body copy).
const doto = Doto({
  subsets: ["latin"],
  weight: ["700", "900"],
  variable: "--font-doto",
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
  themeColor: "#0b0a09",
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
      className={`dark ${jetbrainsMono.variable} ${bodySans.variable} ${doto.variable}`}
    >
      <body className="font-sans antialiased">{children}</body>
    </html>
  );
}
