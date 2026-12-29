idf_component_register(
    SRCS main.c panel.c touch.c fingers.c program.c
    PRIV_REQUIRES core ui app_update driver esp_app_format esp_driver_gpio esp_driver_i2c esp_driver_ledc
                  esp_driver_uart esp_hw_support esp_lcd esp_timer efuse)
target_compile_options(${COMPONENT_LIB} PRIVATE -Wextra -Werror)
