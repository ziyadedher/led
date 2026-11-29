import type { MetadataRoute } from "next";

/** Installable home-screen remote ("Add to Home Screen"). */
export default function manifest(): MetadataRoute.Manifest {
  return {
    name: "ziyad's leds",
    short_name: "leds",
    description: "Remote control for a fleet of 64×64 LED panels.",
    start_url: "/",
    display: "standalone",
    background_color: "#fff4f7",
    theme_color: "#3b2141",
    icons: [{ src: "/icon.svg", sizes: "any", type: "image/svg+xml" }],
  };
}
