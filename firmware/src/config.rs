//! Build-time configuration (see build.rs for the variable list).

use fw_core::{
    hub75::ColorOrder,
    pins::{Board, BOARD_DEVKITC},
    power::CurrentModel,
};

pub struct BuildConfig {
    pub supabase_url: &'static str,
    pub anon_key: &'static str,
    /// Default panel name (NVS / provisioning overrides it).
    pub panel: &'static str,
    pub board: Board,
    pub color_order: ColorOrder,
    /// PCLK = 160 MHz / div.
    pub clk_div: u8,
    /// HUB75 GPIO drive strength, 0 (~5 mA) ..= 3 (~40 mA).
    pub drive: u8,
    pub gamma: f32,
    /// Supply budget when CC can't tell (DevKit: the panel's brick).
    pub supply_ma: u32,
    pub model: CurrentModel,
    pub encoder_steps: u8,
    pub ota_pubkey: Option<&'static str>,
    pub manifest_url: &'static str,
    /// Optional compiled-in Wi-Fi for development (NVS wins).
    pub wifi: Option<(&'static str, &'static str)>,
}

fn num<T: std::str::FromStr>(v: Option<&str>, default: T) -> T {
    v.and_then(|s| s.trim().parse().ok()).unwrap_or(default)
}

fn nonempty(v: Option<&'static str>) -> Option<&'static str> {
    v.map(str::trim).filter(|s| !s.is_empty())
}

pub fn build() -> BuildConfig {
    let board = option_env!("LED_BOARD")
        .and_then(Board::by_name)
        .unwrap_or(BOARD_DEVKITC);
    let model = CurrentModel {
        panel_full_white_ma: num(option_env!("LED_PANEL_FULL_WHITE_MA"), CurrentModel::default().panel_full_white_ma),
        ..CurrentModel::default()
    };
    BuildConfig {
        supabase_url: option_env!("SUPABASE_URL").unwrap_or(""),
        anon_key: option_env!("SUPABASE_ANON_KEY").unwrap_or(""),
        panel: nonempty(option_env!("LED_PANEL")).unwrap_or(""),
        board,
        color_order: option_env!("LED_COLOR_ORDER")
            .and_then(ColorOrder::parse)
            .unwrap_or_default(),
        clk_div: num(option_env!("LED_HUB75_CLK_DIV"), 10u8).clamp(4, 64),
        drive: num(option_env!("LED_HUB75_DRIVE"), crate::hub75::DEFAULT_DRIVE).min(3),
        gamma: num(option_env!("LED_GAMMA"), fw_core::gamma::DEFAULT_GAMMA),
        supply_ma: num(option_env!("LED_SUPPLY_MA"), 4000u32),
        model,
        encoder_steps: num(option_env!("LED_ENCODER_STEPS"), 4u8),
        ota_pubkey: nonempty(option_env!("LED_OTA_PUBKEY")),
        manifest_url: nonempty(option_env!("LED_OTA_MANIFEST_URL"))
            .unwrap_or(fw_core::ota::DEFAULT_MANIFEST_URL),
        wifi: nonempty(option_env!("LED_WIFI_SSID"))
            .map(|s| (s, option_env!("LED_WIFI_PASSWORD").unwrap_or(""))),
    }
}
