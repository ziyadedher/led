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
    "LED_OTA_PUBKEY",
    "LED_OTA_MANIFEST_URL",
    "LED_WIFI_SSID",
    "LED_WIFI_PASSWORD",
    "LED_OFFLINE_HOLD",
    "LED_HUB75_INVERT_CLK",
    "LED_HUB75_INVERT_OE",
    "LED_FREEZE",
    "LED_HUB75_DRIVE",
    "LED_OFFLINE_BRIGHTNESS",
];

fn main() {
    embuild::espidf::sysenv::output();
    for var in ENV {
        println!("cargo:rerun-if-env-changed={var}");
    }
    // Fail early on an obviously broken key rather than shipping a
    // firmware whose OTA silently never works.
    if let Ok(k) = std::env::var("LED_OTA_PUBKEY") {
        let k = k.trim();
        assert!(
            k.is_empty() || (k.len() == 64 && k.bytes().all(|b| b.is_ascii_hexdigit())),
            "LED_OTA_PUBKEY must be 64 hex characters (an Ed25519 public key)"
        );
    }
}
