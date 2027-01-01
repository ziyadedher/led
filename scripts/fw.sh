#!/bin/bash
# Build / flash / release the ESP32-S3 firmware (firmware/).
#
#   scripts/fw.sh build   [panel]          build (release profile)
#   scripts/fw.sh flash   [panel] [port]   build, flash over USB, open monitor
#   scripts/fw.sh release                  build a fleet image + signed OTA manifest in dist/
#
# The Supabase URL + anon key come from the environment, else from
# dash/.env.local (they're the dash's public ones), else from the
# sops/tofu state via scripts/lib.sh. They are baked into the image at
# build time and never committed. Set LED_OFFLINE=1 to build the bring-up
# image instead: no network, the knob walks through patterns and scenes.
#
# Other build-time knobs (all optional): LED_BOARD (devkitc | rev0.1),
# LED_COLOR_ORDER, LED_HUB75_CLK_DIV, LED_GAMMA, LED_SUPPLY_MA,
# LED_PANEL_FULL_WHITE_MA, LED_ENCODER_STEPS, LED_OTA_PUBKEY,
# LED_WIFI_SSID / LED_WIFI_PASSWORD (dev only; provisioning is the
# normal path). See firmware/README.md.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib.sh
source "$SCRIPT_DIR/lib.sh"
FW="$REPO_ROOT/firmware"
# LED_FLASH=8mb: DevKitC-1 N8 (8 MB embedded flash, no PSRAM). Default is
# the controller board's ESP32-S3-WROOM-1 N16R8.
if [ "${LED_FLASH:-16mb}" = 8mb ]; then
    FLASH=8mb
    PARTS="$FW/partitions-8mb.csv"
    export ESP_IDF_SDKCONFIG_DEFAULTS="$FW/sdkconfig.defaults;$FW/sdkconfig.defaults.n8"
    # Separate target dir so the two sdkconfigs don't thrash one build.
    export CARGO_TARGET_DIR="$FW/target-n8"
else
    FLASH=16mb
    PARTS="$FW/partitions.csv"
fi
ELF="${CARGO_TARGET_DIR:-$FW/target}/xtensa-esp32s3-espidf/release/led-firmware"
BIN="${CARGO_TARGET_DIR:-$FW/target}/led-firmware.bin"

cmd="${1:-build}"
panel="${2:-${LED_PANEL:-}}"
port="${3:-}"

need() { command -v "$1" >/dev/null || { echo "ERROR: $1 not found ($2)" >&2; exit 1; }; }

setup_toolchain() {
    rustup toolchain list | grep -q '^esp' \
        || { echo "ERROR: Xtensa Rust toolchain missing: cargo install espup && espup install" >&2; exit 1; }
    need ldproxy "cargo install ldproxy"
    need espflash "cargo install espflash"
    if [ -f "$HOME/export-esp.sh" ]; then
        # shellcheck disable=SC1091
        source "$HOME/export-esp.sh"
    fi
    if [ -z "${LIBCLANG_PATH:-}" ]; then
        LIBCLANG_PATH="$(find "$HOME/.rustup/toolchains/esp/xtensa-esp32-elf-clang" -maxdepth 3 -type d -path '*esp-clang/lib' 2>/dev/null | sort | tail -1)"
        export LIBCLANG_PATH
    fi
}

# Set $1 from dash/.env.local's NEXT_PUBLIC_$1, if it's there.
dash_env() {
    local line
    line=$(grep -m1 "^NEXT_PUBLIC_$1=" "$REPO_ROOT/dash/.env.local" 2>/dev/null) || return 0
    line=${line#*=}; line=${line#[\"\']}; line=${line%[\"\']}
    printf -v "$1" %s "$line"
}

setup_secrets() {
    if [ "${LED_OFFLINE:-0}" = 1 ]; then
        unset SUPABASE_URL SUPABASE_ANON_KEY
        echo "Building the offline bring-up image (no Supabase)."
        return
    fi
    if [ -z "${SUPABASE_URL:-}" ] || [ -z "${SUPABASE_ANON_KEY:-}" ]; then
        dash_env SUPABASE_URL
        dash_env SUPABASE_ANON_KEY
    fi
    if [ -z "${SUPABASE_URL:-}" ] || [ -z "${SUPABASE_ANON_KEY:-}" ]; then
        load_secrets
        load_tofu_outputs
    fi
    export SUPABASE_URL SUPABASE_ANON_KEY
}

build() {
    setup_toolchain
    setup_secrets
    export LED_PANEL="$panel"
    (cd "$FW" && cargo build --release)
    espflash save-image --chip esp32s3 --flash-size "$FLASH" --partition-table "$PARTS" \
        "$ELF" "$BIN" >/dev/null
    echo "Image: $BIN ($(stat -c %s "$BIN") bytes)"
}

# The bootloader esp-idf-sys built with our sdkconfig (rollback enabled);
# espflash's bundled one doesn't have CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE.
bootloader() {
    find "${CARGO_TARGET_DIR:-$FW/target}/xtensa-esp32s3-espidf/release/build" -path '*esp-idf-sys-*/out/build/bootloader/bootloader.bin' \
        -printf '%T@ %p\n' 2>/dev/null | sort -n | tail -1 | cut -d' ' -f2-
}

case "$cmd" in
    build)
        build
        ;;
    flash)
        build
        bl="$(bootloader)"
        [ -n "$bl" ] || { echo "ERROR: bootloader.bin not found under firmware/target" >&2; exit 1; }
        args=(--chip esp32s3 --flash-size "$FLASH" --partition-table "$PARTS" --bootloader "$bl")
        # No monitor when there's no terminal to show it on.
        [ -t 1 ] && args+=(--monitor)
        [ -n "$port" ] && args+=(--port "$port")
        espflash flash "${args[@]}" "$ELF"
        ;;
    release)
        # One image for the whole fleet: no panel name baked in (set it
        # during provisioning; it lives in NVS).
        panel=""
        : "${LED_OTA_PUBKEY:?set LED_OTA_PUBKEY (cargo run -p fw-core --example ota_sign -- keygen)}"
        : "${LED_OTA_SIGNING_KEY:?set LED_OTA_SIGNING_KEY}"
        build
        version=$(awk -F\" '/^\[workspace\.package\]/{f=1} f && /^version =/{print $2; exit}' "$REPO_ROOT/Cargo.toml")
        dist="$REPO_ROOT/dist"
        mkdir -p "$dist"
        cp "$BIN" "$dist/led-firmware.bin"
        sha=$(sha256sum "$dist/led-firmware.bin" | cut -d' ' -f1)
        size=$(stat -c %s "$dist/led-firmware.bin")
        url="https://github.com/ziyadedher/led/releases/download/v${version}/led-firmware.bin"
        printf '{"version":"%s","url":"%s","sha256":"%s","size":%s}' "$version" "$url" "$sha" "$size" > "$dist/fw-manifest.json"
        (cd "$REPO_ROOT" && cargo run -q -p fw-core --example ota_sign -- sign "$dist/fw-manifest.json") > "$dist/fw-manifest.json.sig"
        (cd "$REPO_ROOT" && cargo run -q -p fw-core --example ota_sign -- verify "$dist/fw-manifest.json" "$(cat "$dist/fw-manifest.json.sig")" "$LED_OTA_PUBKEY")
        echo "Upload dist/{led-firmware.bin,fw-manifest.json,fw-manifest.json.sig} to release v${version}:"
        echo "  gh release upload v${version} dist/led-firmware.bin dist/fw-manifest.json dist/fw-manifest.json.sig"
        ;;
    *)
        echo "usage: $0 build|flash|release [panel] [port]" >&2
        exit 2
        ;;
esac
