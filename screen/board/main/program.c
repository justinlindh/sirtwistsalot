#include "program.h"

#include "esp_log.h"
#include "esp_ota_ops.h"
#include "esp_system.h"
#include "screen_core.h"

static const char *TAG = "program";
static const esp_partition_t *place;
static esp_ota_handle_t writing;

static bool worked(esp_err_t error, const char *what) {
    if (error != ESP_OK) ESP_LOGE(TAG, "%s: %s", what, esp_err_to_name(error));
    return error == ESP_OK;
}

static bool begin(uint32_t bytes) {
    if (writing) esp_ota_abort(writing);
    writing = 0;
    place = esp_ota_get_next_update_partition(NULL);
    if (!place || bytes > place->size) return false;
    ESP_LOGI(TAG, "New program of %lu bytes for %s", (unsigned long)bytes, place->label);
    /* It clears the flash as it goes, so that no single step takes long. */
    return worked(esp_ota_begin(place, OTA_WITH_SEQUENTIAL_WRITES, &writing), "begin");
}

static bool write(const uint8_t *bytes, size_t len) {
    return writing && worked(esp_ota_write(writing, bytes, len), "write");
}

static bool finish(void) {
    esp_ota_handle_t done = writing;
    writing = 0;
    /* Reads it back, and checks its hash and which chips it is for. */
    return done && worked(esp_ota_end(done), "check") && worked(esp_ota_set_boot_partition(place), "choose");
}

static void restart(void) {
    ESP_LOGI(TAG, "Starting the new program");
    esp_restart();
}

static void confirm(void) {
    if (worked(esp_ota_mark_app_valid_cancel_rollback(), "keep")) ESP_LOGI(TAG, "This program stays");
}

static void go_back(void) {
    ESP_LOGW(TAG, "No word from the Pi. Back to the program before");
    /* Returns only if there is none. */
    worked(esp_ota_mark_app_invalid_rollback_and_reboot(), "go back");
}

void program_start(uint64_t now) {
    static const ScreenFlash FLASH = {
        .begin = begin, .write = write, .finish = finish, .restart = restart, .confirm = confirm, .go_back = go_back,
    };
    esp_ota_img_states_t state;
    bool on_trial = esp_ota_get_state_partition(esp_ota_get_running_partition(), &state) == ESP_OK &&
                    state == ESP_OTA_IMG_PENDING_VERIFY;
    if (on_trial) ESP_LOGI(TAG, "New here, and on trial");
    screen_allow_updates(now, &FLASH, on_trial);
}
