// One WS2812 pixel (the DevKitC-1's RGB LED) via the led_strip
// component's RMT backend.

#include "status_ws2812.h"

#include "led_strip.h"

static led_strip_handle_t s_strip;

esp_err_t status_ws2812_init(int gpio)
{
    led_strip_config_t strip = {
        .strip_gpio_num = gpio,
        .max_leds = 1,
        .led_model = LED_MODEL_WS2812,
        .color_component_format = LED_STRIP_COLOR_COMPONENT_FMT_GRB,
    };
    led_strip_rmt_config_t rmt = {
        .clk_src = RMT_CLK_SRC_DEFAULT,
        .resolution_hz = 10 * 1000 * 1000,
        .mem_block_symbols = 0,
    };
    return led_strip_new_rmt_device(&strip, &rmt, &s_strip);
}

esp_err_t status_ws2812_set(uint8_t r, uint8_t g, uint8_t b)
{
    if (!s_strip) {
        return ESP_ERR_INVALID_STATE;
    }
    esp_err_t err = led_strip_set_pixel(s_strip, 0, r, g, b);
    if (err != ESP_OK) {
        return err;
    }
    return led_strip_refresh(s_strip);
}
