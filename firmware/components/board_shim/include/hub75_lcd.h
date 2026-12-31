// Thin C shim: LCD_CAM (i8080, 16-bit) + GDMA circular output for HUB75.
//
// The Rust side owns the frame layout (crates/fw-core/src/hub75.rs) and
// the row-plane buffers; this file only programs the peripheral and
// links the buffers into two circular GDMA descriptor chains, one per
// frame buffer, so refresh runs with zero CPU involvement.
//
// It is C rather than Rust because it touches IDF's private GDMA API
// and the LCD_CAM register struct, both of which change shape between
// IDF releases; compiling against the real headers catches that.
#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#include "esp_err.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    // GPIO for LCD data line D0..D15, -1 = unused.
    int8_t data_gpio[16];
    // GPIO for the write strobe (HUB75 CLK).
    int8_t pclk_gpio;
    // PCLK = 160 MHz / clk_div (e.g. 10 => 16 MHz). 2..=255.
    uint8_t clk_div;
    // 1 = invert the CLK output (shift on the other PCLK edge).
    uint8_t invert_clk;
    // Bitmask of data lines (D0..D15) to invert at the pin.
    uint16_t invert_data;
    uint8_t drive;           // GPIO drive strength 0 (~5 mA) .. 3 (~40 mA)
} hub75_lcd_config_t;

// Enable LCD_CAM, route pins, allocate a GDMA TX channel. Call once.
esp_err_t hub75_lcd_init(const hub75_lcd_config_t *cfg);

// Build circular descriptor chain `chain` (0 or 1): descriptor i points
// at buffers[i] (lens[i] bytes, a multiple of 4, <= 4092; internal
// DMA-capable RAM).
// The same buffer may appear many times (that is how BCM weights are
// produced). Must be called for both chains before hub75_lcd_start.
esp_err_t hub75_lcd_set_chain(int chain, void *const *buffers, const uint16_t *lens, size_t n);

// Start continuous output from `chain`.
esp_err_t hub75_lcd_start(int chain);

// Switch output to `chain` at the next frame boundary and wait (up to
// timeout_ms) until the DMA engine has provably left the other chain,
// i.e. its buffers may be rewritten. Returns false on timeout.
bool hub75_lcd_flip(int chain, uint32_t timeout_ms);

// Number of completed buffer flips so far (each proves GDMA is running).
uint32_t hub75_lcd_frames(void);

#ifdef __cplusplus
}
#endif
