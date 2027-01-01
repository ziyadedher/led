//! Build-time configuration. Secrets are never committed: the Supabase
//! URL / anon key come from the environment at build time (scripts/fw.sh
//! loads them from the sops/tofu state the same way the Pi tooling does)
//! and everything else has defaults. See firmware/README.md.

const ENV: &[&str] = &[
    "SUPABASE_URL",
    "SUPABASE_ANON_KEY",
    "LED_PANEL",
    "LED_BOARD",
    "LED_COLOR_ORDER",
    "LED_HUB75_CLK_DIV",
    "LED_GAMMA",
    "LED_SUPPLY_MA",
    "LED_PANEL_FULL_WHITE_MA",
    "LED_ENCODER_STEPS",
    "LED_VARIANT",
    "LED_WIFI_SSID",
    "LED_WIFI_PASSWORD",
    "LED_HUB75_DRIVE",
];

fn main() {
    embuild::espidf::sysenv::output();
    for var in ENV {
        println!("cargo:rerun-if-env-changed={var}");
    }
}
