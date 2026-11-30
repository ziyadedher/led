#pragma once

#include <stdint.h>

#include "esp_err.h"

#ifdef __cplusplus
extern "C" {
#endif

esp_err_t status_ws2812_init(int gpio);
esp_err_t status_ws2812_set(uint8_t r, uint8_t g, uint8_t b);

#ifdef __cplusplus
}
#endif
