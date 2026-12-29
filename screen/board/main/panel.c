#include "panel.h"

#include <string.h>

#include "driver/ledc.h"
#include "esp_attr.h"
#include "esp_check.h"
#include "esp_heap_caps.h"
#include "esp_lcd_mipi_dsi.h"
#include "esp_lcd_panel_ops.h"
#include "esp_lcd_st7701.h"
#include "esp_ldo_regulator.h"
#include "esp_log.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "lvgl.h"
#include "turn.h"
#include "ui.h"

#define PIN_LIGHT GPIO_NUM_26
#define PIN_RESET GPIO_NUM_27
#define BRIGHT 1023
#define FADE_MS 400

/* Rows of the picture that LVGL draws at once, in fast memory. */
#define ROWS 48

#ifndef CONFIG_SCREEN_EMULATED
static const char *TAG = "panel";
static esp_lcd_panel_handle_t panel;
/* The panel shows one frame while the next is drawn into the other. */
static uint16_t *frames[2];
static int drawn;
static SemaphoreHandle_t frame_shown;
/* The rows of the panel that differ between the frames. */
static int32_t first_row = PANEL_HEIGHT, last_row = -1;

/* From Waveshare's board package esp32_p4_wifi6_touch_lcd_4_3, version 1.0.2, under the Apache License 2.0. */
#define SEND(command, ...) \
    {command, (uint8_t[]){__VA_ARGS__}, sizeof((uint8_t[]){__VA_ARGS__}), 0}
static const st7701_lcd_init_cmd_t SETUP[] = {
    SEND(0xFF, 0x77, 0x01, 0x00, 0x00, 0x13),
    SEND(0xEF, 0x08),
    SEND(0xFF, 0x77, 0x01, 0x00, 0x00, 0x10),
    SEND(0xC0, 0x63, 0x00),
    SEND(0xC1, 0x0D, 0x02),
    SEND(0xC2, 0x17, 0x08),
    SEND(0xCC, 0x10),
    SEND(0xB0, 0x40, 0xC9, 0x94, 0x0E, 0x10, 0x05, 0x0B, 0x09, 0x08, 0x26, 0x04, 0x52, 0x10, 0x69, 0x6B, 0x69),
    SEND(0xB1, 0x40, 0xD2, 0x98, 0x0C, 0x92, 0x07, 0x09, 0x08, 0x07, 0x25, 0x02, 0x0E, 0x0C, 0x6E, 0x78, 0x55),
    SEND(0xFF, 0x77, 0x01, 0x00, 0x00, 0x11),
    SEND(0xB0, 0x5D),
    SEND(0xB1, 0x4E),
    SEND(0xB2, 0x87),
    SEND(0xB3, 0x80),
    SEND(0xB5, 0x4E),
    SEND(0xB7, 0x85),
    SEND(0xB8, 0x21),
    SEND(0xB9, 0x10, 0x1F),
    SEND(0xBB, 0x03),
    SEND(0xBC, 0x00),
    SEND(0xC1, 0x78),
    SEND(0xC2, 0x78),
    SEND(0xD0, 0x88),
    SEND(0xE0, 0x00, 0x3A, 0x02),
    SEND(0xE1, 0x04, 0xA0, 0x00, 0xA0, 0x05, 0xA0, 0x00, 0xA0, 0x00, 0x40, 0x40),
    SEND(0xE2, 0x30, 0x00, 0x40, 0x40, 0x32, 0xA0, 0x00, 0xA0, 0x00, 0xA0, 0x00, 0xA0, 0x00),
    SEND(0xE3, 0x00, 0x00, 0x33, 0x33),
    SEND(0xE4, 0x44, 0x44),
    SEND(0xE5, 0x09, 0x2E, 0xA0, 0xA0, 0x0B, 0x30, 0xA0, 0xA0, 0x05, 0x2A, 0xA0, 0xA0, 0x07, 0x2C, 0xA0, 0xA0),
    SEND(0xE6, 0x00, 0x00, 0x33, 0x33),
    SEND(0xE7, 0x44, 0x44),
    SEND(0xE8, 0x08, 0x2D, 0xA0, 0xA0, 0x0A, 0x2F, 0xA0, 0xA0, 0x04, 0x29, 0xA0, 0xA0, 0x06, 0x2B, 0xA0, 0xA0),
    SEND(0xEB, 0x00, 0x00, 0x4E, 0x4E, 0x00, 0x00, 0x00),
    SEND(0xEC, 0x08, 0x01),
    SEND(0xED, 0xB0, 0x2B, 0x98, 0xA4, 0x56, 0x7F, 0xFF, 0xFF, 0xFF, 0xFF, 0xF7, 0x65, 0x4A, 0x89, 0xB2, 0x0B),
    SEND(0xEF, 0x08, 0x08, 0x08, 0x45, 0x3F, 0x54),
    SEND(0xFF, 0x77, 0x01, 0x00, 0x00, 0x00),
    {0x11, NULL, 0, 120},
    {0x29, NULL, 0, 0},
};

static IRAM_ATTR bool on_frame_shown(esp_lcd_panel_handle_t which, esp_lcd_dpi_panel_event_data_t *event, void *user) {
    (void)which, (void)event, (void)user;
    BaseType_t woken = pdFALSE;
    xSemaphoreGiveFromISR(frame_shown, &woken);
    return woken == pdTRUE;
}

static void switch_on(void) {
    frame_shown = xSemaphoreCreateBinary();
    /* The chip makes the voltage for the panel's data lanes itself. */
    esp_ldo_channel_handle_t power;
    esp_ldo_channel_config_t power_config = {.chan_id = 3, .voltage_mv = 2500};
    ESP_ERROR_CHECK(esp_ldo_acquire_channel(&power_config, &power));

    esp_lcd_dsi_bus_handle_t bus;
    /* Without a clock source ESP-IDF picks the one that fits the chip's revision. */
    esp_lcd_dsi_bus_config_t bus_config = {.bus_id = 0, .num_data_lanes = 2, .lane_bit_rate_mbps = 500};
    ESP_ERROR_CHECK(esp_lcd_new_dsi_bus(&bus_config, &bus));
    esp_lcd_panel_io_handle_t io;
    esp_lcd_dbi_io_config_t io_config = {.virtual_channel = 0, .lcd_cmd_bits = 8, .lcd_param_bits = 8};
    ESP_ERROR_CHECK(esp_lcd_new_panel_io_dbi(bus, &io_config, &io));

    esp_lcd_dpi_panel_config_t dpi_config = {
        .dpi_clk_src = MIPI_DSI_DPI_CLK_SRC_DEFAULT,
        .dpi_clock_freq_mhz = 30,
        .in_color_format = LCD_COLOR_FMT_RGB565,
        .num_fbs = 2,
        .video_timing = {
            .h_size = PANEL_WIDTH,
            .v_size = PANEL_HEIGHT,
            .hsync_back_porch = 42,
            .hsync_pulse_width = 12,
            .hsync_front_porch = 42,
            .vsync_back_porch = 2,
            .vsync_pulse_width = 8,
            .vsync_front_porch = 60,
        },
    };
    st7701_vendor_config_t vendor_config = {
        .init_cmds = SETUP,
        .init_cmds_size = sizeof SETUP / sizeof *SETUP,
        .flags.use_mipi_interface = 1,
        .mipi_config = {.dsi_bus = bus, .dpi_config = &dpi_config},
    };
    esp_lcd_panel_dev_config_t panel_config = {
        .bits_per_pixel = 16,
        .rgb_ele_order = LCD_RGB_ELEMENT_ORDER_RGB,
        .reset_gpio_num = PIN_RESET,
        .vendor_config = &vendor_config,
    };
    ESP_ERROR_CHECK(esp_lcd_new_panel_st7701(io, &panel_config, &panel));
    ESP_ERROR_CHECK(esp_lcd_panel_reset(panel));
    ESP_ERROR_CHECK(esp_lcd_panel_init(panel));
    ESP_ERROR_CHECK(esp_lcd_dpi_panel_get_frame_buffer(panel, 2, (void **)&frames[0], (void **)&frames[1]));

    esp_lcd_dpi_panel_event_callbacks_t callbacks = {.on_frame_buf_complete = on_frame_shown};
    ESP_ERROR_CHECK(esp_lcd_dpi_panel_register_event_callbacks(panel, &callbacks, NULL));
}

/* Shows the frame that was drawn, and returns once the other one is free. */
static void show(void) {
    xSemaphoreTake(frame_shown, 0);
    esp_lcd_panel_draw_bitmap(panel, 0, first_row, PANEL_WIDTH, last_row + 1, frames[drawn]);
    if (xSemaphoreTake(frame_shown, pdMS_TO_TICKS(100)) != pdTRUE) ESP_LOGW(TAG, "No frame for 100 ms");
}
static void flush(lv_display_t *display, const lv_area_t *area, uint8_t *pixels) {
    Point at = {area->x1, area->y1};
    turn_part(frames[drawn], (const uint16_t *)pixels, at, lv_area_get_width(area), lv_area_get_height(area), TURNED);
    int32_t a = to_panel(at, TURNED).y, b = to_panel((Point){area->x2, area->y2}, TURNED).y;
    first_row = LV_MIN3(first_row, a, b);
    last_row = LV_MAX3(last_row, a, b);

    if (lv_display_flush_is_last(display)) {
        show();
        /* The next picture is drawn over this one, so both frames have to be the same again. */
        size_t from = (size_t)first_row * PANEL_WIDTH;
        size_t count = (size_t)(last_row + 1 - first_row) * PANEL_WIDTH;
        memcpy(frames[1 - drawn] + from, frames[drawn] + from, count * sizeof(uint16_t));
        drawn = 1 - drawn;
        first_row = PANEL_HEIGHT;
        last_row = -1;
    }
    lv_display_flush_ready(display);
}

#else
static void switch_on(void) {}

static void flush(lv_display_t *display, const lv_area_t *area, uint8_t *pixels) {
    (void)area, (void)pixels;
    lv_display_flush_ready(display);
}
#endif

static void light_start(void) {
    /* The driver takes more voltage here for less light, so the output is turned round. */
    ledc_timer_config_t timer = {
        .speed_mode = LEDC_LOW_SPEED_MODE,
        .duty_resolution = LEDC_TIMER_10_BIT,
        .timer_num = LEDC_TIMER_1,
        .freq_hz = 5000,
        .clk_cfg = LEDC_AUTO_CLK,
    };
    ledc_channel_config_t channel = {
        .gpio_num = PIN_LIGHT,
        .speed_mode = LEDC_LOW_SPEED_MODE,
        .channel = LEDC_CHANNEL_1,
        .timer_sel = LEDC_TIMER_1,
        .duty = 0,
        .flags.output_invert = 1,
    };
    ESP_ERROR_CHECK(ledc_timer_config(&timer));
    ESP_ERROR_CHECK(ledc_channel_config(&channel));
    ESP_ERROR_CHECK(ledc_fade_func_install(0));
}

void panel_start(void) {
    light_start();
    switch_on();

    /* On a cache line of its own, and never in the PSRAM. */
    size_t size = UI_WIDTH * ROWS * sizeof(uint16_t);
    void *rows = heap_caps_aligned_alloc(128, size, MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT);
    ESP_ERROR_CHECK(rows ? ESP_OK : ESP_ERR_NO_MEM);
    lv_display_t *display = lv_display_create(UI_WIDTH, UI_HEIGHT);
    lv_display_set_buffers(display, rows, NULL, size, LV_DISPLAY_RENDER_MODE_PARTIAL);
    lv_display_set_flush_cb(display, flush);
}

void panel_light(int percent) {
    static int now = -1;
    if (now == percent) return;
    now = percent;
    /* To the eye, half the light is far more than half as bright. */
    ledc_set_fade_time_and_start(LEDC_LOW_SPEED_MODE, LEDC_CHANNEL_1, BRIGHT * percent * percent / 10000, FADE_MS,
                                 LEDC_FADE_NO_WAIT);
}
