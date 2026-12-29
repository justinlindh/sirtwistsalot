/* The touchscreen in the browser: the pages on a picture in memory, which screen.js puts on a canvas. */
#include <emscripten.h>
#include <stdlib.h>

#include "lvgl.h"
#include "screen_core.h"
#include "ui.h"

#define LINES 48

/* The part of the picture that has changed: left, top, width, height. */
static int32_t changed[4];
static uint8_t picture[UI_WIDTH * UI_HEIGHT * 4];
_Alignas(4) static uint8_t lines[UI_WIDTH * LINES * 2];
/* Bytes from and to the Pi. */
static uint8_t in[1024], out[1024];

static void flush(lv_display_t *display, const lv_area_t *area, uint8_t *pixels) {
    const uint16_t *from = (const uint16_t *)pixels;
    for (int32_t y = area->y1; y <= area->y2; y++) {
        uint8_t *to = picture + (y * UI_WIDTH + area->x1) * 4;
        for (int32_t x = area->x1; x <= area->x2; x++, to += 4) {
            uint16_t p = *from++;
            uint8_t r = p >> 11, g = p >> 5 & 63, b = p & 31;
            to[0] = (uint8_t)(r << 3 | r >> 2);
            to[1] = (uint8_t)(g << 2 | g >> 4);
            to[2] = (uint8_t)(b << 3 | b >> 2);
            to[3] = 255;
        }
    }
    int32_t x1 = area->x1, y1 = area->y1, x2 = area->x2 + 1, y2 = area->y2 + 1;
    if (changed[2] > 0) {
        x1 = LV_MIN(x1, changed[0]);
        y1 = LV_MIN(y1, changed[1]);
        x2 = LV_MAX(x2, changed[0] + changed[2]);
        y2 = LV_MAX(y2, changed[1] + changed[3]);
    }
    changed[0] = x1;
    changed[1] = y1;
    changed[2] = x2 - x1;
    changed[3] = y2 - y1;
    lv_display_flush_ready(display);
}

void *ui_picture(size_t bytes) { return malloc(bytes); }

EMSCRIPTEN_KEEPALIVE uint8_t *web_picture(void) { return picture; }
EMSCRIPTEN_KEEPALIVE int32_t *web_changed(void) { return changed; }
EMSCRIPTEN_KEEPALIVE uint8_t *web_in(void) { return in; }
EMSCRIPTEN_KEEPALIVE uint32_t web_in_size(void) { return sizeof in; }
EMSCRIPTEN_KEEPALIVE uint8_t *web_out(void) { return out; }

/* `small` is the size of the smallest letters, or 0 for the usual one. */
EMSCRIPTEN_KEEPALIVE void web_start(double now, int32_t small) {
    if (small > 0) ui_small_letters = small;
    lv_init();
    lv_display_t *display = lv_display_create(UI_WIDTH, UI_HEIGHT);
    lv_display_set_buffers(display, lines, NULL, sizeof lines, LV_DISPLAY_RENDER_MODE_PARTIAL);
    lv_display_set_flush_cb(display, flush);
    /* No chip, so the Pi never sends a program. */
    ui_start((uint64_t)now, VERSION, 0);
}

EMSCRIPTEN_KEEPALIVE void web_run(double now) { ui_run((uint64_t)now); }

/* The first `length` bytes of web_in have come from the Pi. */
EMSCRIPTEN_KEEPALIVE void web_receive(double now, uint32_t length) {
    screen_receive((uint64_t)now, in, LV_MIN(length, sizeof in));
}

/* Puts bytes for the Pi at web_out, and returns how many. */
EMSCRIPTEN_KEEPALIVE uint32_t web_send(void) { return screen_send(out, sizeof out); }

EMSCRIPTEN_KEEPALIVE void web_touch(double now, int32_t finger, bool down, int32_t x, int32_t y) {
    ui_touch((uint64_t)now, finger, down, x, y);
}

EMSCRIPTEN_KEEPALIVE void web_touch_lost(double now) { ui_touch_lost((uint64_t)now); }

EMSCRIPTEN_KEEPALIVE int32_t web_light(void) { return ui_light(); }
