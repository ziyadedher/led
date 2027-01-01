# Small C shims for things that need IDF-internal headers or C-only
# components: the HUB75 LCD_CAM/GDMA driver and the WS2812 status LED.
idf_component_register(
    SRCS "hub75_lcd.c" "status_ws2812.c"
    INCLUDE_DIRS "include"
    PRIV_REQUIRES esp_driver_gpio esp_hw_support esp_rom freertos hal soc log heap espressif__led_strip
)
