/* The touchscreen on its board. One task does everything: the wire, the finger and the picture. */
#include "driver/gpio.h"
#include "driver/uart.h"
#include "esp_app_desc.h"
#include "esp_check.h"
#include "esp_heap_caps.h"
#include "esp_intr_alloc.h"
#include "esp_log.h"
#include "esp_task_wdt.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "hal/efuse_hal.h"
#include "lvgl.h"
#include "panel.h"
#include "program.h"
#include "screen_core.h"
#include "touch.h"
#include "ui.h"

/* Pins 11 and 12 of the 40-pin socket. */
#define WIRE UART_NUM_1
#define PIN_TO_PI GPIO_NUM_5
#define PIN_FROM_PI GPIO_NUM_3
#define BAUD 921600
/* All that comes in while a piece of flash is cleared. */
#define WIRE_IN 16384

/* Holds the radio's chip in reset. */
#define PIN_RADIO GPIO_NUM_54

#define STACK 16384
#define STEP_MS 10
#define REPORT_MS 60000

static const char *TAG = "screen";

static uint64_t now_ms(void) { return (uint64_t)esp_timer_get_time() / 1000; }

static void silence_radio(void) {
    gpio_set_level(PIN_RADIO, 0);
    gpio_config_t config = {.pin_bit_mask = 1ULL << PIN_RADIO, .mode = GPIO_MODE_OUTPUT};
    ESP_ERROR_CHECK(gpio_config(&config));
    gpio_set_level(PIN_RADIO, 0);
}

static void wire_start(void) {
    uart_config_t config = {
        .baud_rate = BAUD,
        .data_bits = UART_DATA_8_BITS,
        .parity = UART_PARITY_DISABLE,
        .stop_bits = UART_STOP_BITS_1,
        .flow_ctrl = UART_HW_FLOWCTRL_DISABLE,
        .source_clk = UART_SCLK_DEFAULT,
    };
    /* No buffer for the other way, since all that the screen says fits into the port's own. */
    ESP_ERROR_CHECK(uart_driver_install(WIRE, WIRE_IN, 0, 0, NULL, ESP_INTR_FLAG_IRAM));
    ESP_ERROR_CHECK(uart_param_config(WIRE, &config));
    /* These two are JTAG pins from the start. This takes them over. */
    ESP_ERROR_CHECK(uart_set_pin(WIRE, PIN_TO_PI, PIN_FROM_PI, UART_PIN_NO_CHANGE, UART_PIN_NO_CHANGE));
    /* Without a Pi the line would float and bring noise. */
    ESP_ERROR_CHECK(gpio_set_pull_mode(PIN_FROM_PI, GPIO_PULLUP_ONLY));
}

/* Waits for bytes for up to 5 ms, and takes all there are. */
static void listen(void) {
    static uint8_t bytes[1024];
    int n = uart_read_bytes(WIRE, bytes, 1, pdMS_TO_TICKS(5));
    while (n > 0) {
        size_t more = 0;
        uart_get_buffered_data_len(WIRE, &more);
        if (more > sizeof bytes - (size_t)n) more = sizeof bytes - (size_t)n;
        if (more > 0) n += uart_read_bytes(WIRE, bytes + n, more, 0);
        screen_receive(now_ms(), bytes, (size_t)n);
        n = uart_read_bytes(WIRE, bytes, 1, 0);
    }
}

static void speak(void) {
    static uint8_t bytes[512];
    for (size_t n; (n = screen_send(bytes, sizeof bytes)) > 0;) uart_write_bytes(WIRE, bytes, n);
}

/* How long the pages take, with the wait for the panel. */
/* Never from the internal memory, which an update needs for its check. The emulator has no PSRAM. */
void *ui_picture(size_t bytes) { return heap_caps_malloc(bytes, MALLOC_CAP_SPIRAM); }

static int64_t busiest_us, busy_us, pictures;

static void draw(uint64_t now) {
    int64_t begun = esp_timer_get_time();
    ui_run(now);
    int64_t took = esp_timer_get_time() - begun;
    /* Most of the time there is nothing to draw. */
    if (took < 1000) return;
    busiest_us = LV_MAX(busiest_us, took);
    busy_us += took;
    pictures++;
}

/* How much is left, for whoever reads the log. */
static void report(uint64_t now) {
    static uint64_t next = 5000;
    if (now < next) return;
    next = now + REPORT_MS;
    ESP_LOGI(TAG, "%lld pictures, %lld ms each, %lld ms at most", pictures, busy_us / LV_MAX(pictures, 1) / 1000,
             busiest_us / 1000);
    busiest_us = busy_us = pictures = 0;
    ESP_LOGI(TAG, "Least free so far: %u KB of internal memory, %u KB of PSRAM, %u bytes of the stack",
             (unsigned)heap_caps_get_minimum_free_size(MALLOC_CAP_INTERNAL) / 1024,
             (unsigned)heap_caps_get_minimum_free_size(MALLOC_CAP_SPIRAM) / 1024,
             (unsigned)uxTaskGetStackHighWaterMark(NULL));
}

static void run(void *unused) {
    (void)unused;
    const char *version = esp_app_get_description()->version;
    uint16_t chip = (uint16_t)efuse_hal_chip_revision();
    ESP_LOGI(TAG, "Version %s, on a chip of revision %u.%u", version, chip / 100, chip % 100);
    ESP_ERROR_CHECK(esp_task_wdt_add(NULL));

    wire_start();
    lv_init();
    panel_start();
    touch_start();
    ui_start(now_ms(), version, chip);
    program_start(now_ms());

    for (uint64_t next = 0;;) {
        esp_task_wdt_reset();
        listen();
        uint64_t now = now_ms();
        if (now >= next) {
            next = now + STEP_MS;
            touch_run(now);
            draw(now);
            panel_light(ui_light());
            report(now);
        }
        speak();
    }
}

void app_main(void) {
    silence_radio();
    BaseType_t made = xTaskCreatePinnedToCore(run, "screen", STACK, NULL, 5, NULL, 1);
    ESP_ERROR_CHECK(made == pdPASS ? ESP_OK : ESP_ERR_NO_MEM);
}
