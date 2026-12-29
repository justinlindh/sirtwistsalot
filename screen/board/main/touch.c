#include "touch.h"

#include <stdbool.h>

#include "driver/i2c_master.h"
#include "esp_log.h"
#include "fingers.h"
#include "panel.h"
#include "turn.h"
#include "ui.h"

#define PIN_SDA GPIO_NUM_7
#define PIN_SCL GPIO_NUM_8
#define TIMEOUT_MS 20
/* The controller speaks about every 10 ms while a finger is down. */
#define GONE_MS 200
#define RETRY_MS 10000

/* Its status, and right after it one report for each finger. */
#define STATUS 0x814E
#define FINGER (STATUS + 1)
#define FRESH 0x80
#define COUNT 0x0F

static const char *TAG = "touch";
static i2c_master_bus_handle_t bus;
static i2c_master_dev_handle_t chip;
static uint64_t heard, tried;

static bool find(void) {
    /* Which of the two it answers to depends on a pin at its start. */
    static const uint16_t ADDRESSES[] = {0x5D, 0x14};
    for (int i = 0; i < 2; i++) {
        if (i2c_master_probe(bus, ADDRESSES[i], TIMEOUT_MS) != ESP_OK) continue;
        i2c_device_config_t config = {.device_address = ADDRESSES[i], .scl_speed_hz = 400000};
        if (i2c_master_bus_add_device(bus, &config, &chip) != ESP_OK) return false;
        ESP_LOGI(TAG, "Found at 0x%02x", ADDRESSES[i]);
        return true;
    }
    return false;
}

static bool read_from(uint16_t place, uint8_t *into, size_t size) {
    uint8_t address[] = {(uint8_t)(place >> 8), (uint8_t)place};
    return i2c_master_transmit_receive(chip, address, sizeof address, into, size, TIMEOUT_MS) == ESP_OK;
}

static bool ask_again(void) {
    uint8_t message[] = {STATUS >> 8, STATUS & 0xFF, 0};
    return i2c_master_transmit(chip, message, sizeof message, TIMEOUT_MS) == ESP_OK;
}

void touch_start(void) {
    i2c_master_bus_config_t config = {
        .i2c_port = I2C_NUM_1,
        .sda_io_num = PIN_SDA,
        .scl_io_num = PIN_SCL,
        .clk_source = I2C_CLK_SRC_DEFAULT,
        .glitch_ignore_cnt = 7,
        .flags.enable_internal_pullup = true,
    };
    ESP_ERROR_CHECK(i2c_new_master_bus(&config, &bus));
    if (!find()) ESP_LOGE(TAG, "No touch controller");
}

static void moved(uint64_t now, int finger, bool down, int x, int y) {
    Point p = to_picture((Point){x, y}, TURNED);
    ui_touch(now, finger, down, p.x, p.y);
}

void touch_run(uint64_t now) {
    if (!chip) {
        if (now - tried < RETRY_MS) return;
        tried = now;
        find();
        return;
    }
    uint8_t status, at[UI_FINGERS * REPORT];
    if (!read_from(STATUS, &status, 1)) status = 0;
    if (status & FRESH) {
        int count = status & COUNT;
        if (count > UI_FINGERS) count = UI_FINGERS;
        bool read = count == 0 || read_from(FINGER, at, (size_t)count * REPORT);
        ask_again();
        if (read) {
            heard = now;
            fingers_follow(now, at, count, moved);
        }
    } else if (fingers_any() && now - heard > GONE_MS) {
        fingers_forget();
        ui_touch_lost(now);
    }
}
