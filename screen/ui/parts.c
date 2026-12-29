#include "parts.h"

#include <string.h>

#include "ui_state.h"

extern const uint8_t asset_text[], asset_wide[], asset_logo_small[], asset_logo_large[];
extern const size_t asset_text_size, asset_wide_size, asset_logo_small_size, asset_logo_large_size;

static const struct {
    bool wide;
    int32_t size;
} SIZES[FONTS] = {
    [WIDE_160] = {true, 160}, [WIDE_104] = {true, 104}, [WIDE_72] = {true, 72}, [WIDE_60] = {true, 60},  [WIDE_44] = {true, 44},
    [WIDE_36] = {true, 36},   [WIDE_30] = {true, 30}, [WIDE_26] = {true, 26},  [TEXT_30] = {false, 30},
    [TEXT_26] = {false, 26},  [TEXT_24] = {false, 24},
};
#define LINE_SPACE 4

const uint32_t STICKERS[7] = {0xf4f2ec, 0xc8202f, 0x1f9d55, 0xf7d02c, 0xff8a1f, 0x2458c5, 0x4a4640};

static lv_font_t *fonts[FONTS];
static lv_image_dsc_t logos[2];

static void load_logo(lv_image_dsc_t *image, const uint8_t *file, size_t size) {
    memcpy(&image->header, file, sizeof image->header);
    image->data = file + sizeof image->header;
    image->data_size = size - sizeof image->header;
}

void parts_start(void) {
    for (int f = 0; f < FONTS; f++) {
        const void *file = SIZES[f].wide ? asset_wide : asset_text;
        size_t size = SIZES[f].wide ? asset_wide_size : asset_text_size;
        fonts[f] = lv_tiny_ttf_create_data(file, size, SIZES[f].size);
        LV_ASSERT_NULL(fonts[f]);
    }
    load_logo(&logos[0], asset_logo_small, asset_logo_small_size);
    load_logo(&logos[1], asset_logo_large, asset_logo_large_size);
}

lv_color_t tone(uint32_t rgb) {
    uint32_t r = ((rgb >> 16 & 255) * 31 + 127) / 255;
    uint32_t g = ((rgb >> 8 & 255) * 63 + 127) / 255;
    uint32_t b = ((rgb & 255) * 31 + 127) / 255;
    return lv_color_make((uint8_t)(r << 3 | r >> 2), (uint8_t)(g << 2 | g >> 4), (uint8_t)(b << 3 | b >> 2));
}

lv_obj_t *box(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, int32_t h) {
    lv_obj_t *obj = lv_obj_create(parent);
    lv_obj_set_clickable(obj, false);
    lv_obj_set_scrollable(obj, false);
    lv_obj_set_pos(obj, x, y);
    lv_obj_set_size(obj, w, h);
    return obj;
}

lv_obj_t *column(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, int32_t gap) {
    lv_obj_t *obj = box(parent, x, y, w, LV_SIZE_CONTENT);
    lv_obj_set_flex_flow(obj, LV_FLEX_FLOW_COLUMN);
    lv_obj_set_style_pad_row(obj, gap, 0);
    return obj;
}

lv_obj_t *label(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, Font f, lv_color_t color, const char *text) {
    lv_obj_t *obj = lv_label_create(parent);
    lv_obj_set_pos(obj, x, y);
    if (w > 0) lv_obj_set_width(obj, w);
    lv_obj_set_style_text_font(obj, fonts[f], 0);
    lv_obj_set_style_text_color(obj, color, 0);
    lv_obj_set_style_text_line_space(obj, LINE_SPACE, 0);
    lv_label_set_text(obj, text);
    return obj;
}

/* What a button does, packed into the pointer that LVGL hands back. */
static void *packed(ScreenAct act, uint16_t revision, uint8_t index) {
    return (void *)((uintptr_t)act << 24 | (uintptr_t)revision << 8 | index);
}

static void on_tap(lv_event_t *event) {
    uintptr_t what = (uintptr_t)lv_obj_get_user_data(lv_event_get_current_target_obj(event));
    screen_act(ui_now(), (uint8_t)(what >> 24), (uint16_t)(what >> 8), (uint8_t)what);
}

lv_obj_t *button(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, int32_t h, Kind kind, ScreenAct act) {
    LV_ASSERT(w >= TOUCH && h >= TOUCH);
    lv_obj_t *obj = box(parent, x, y, w, h);
    lv_obj_set_clickable(obj, true);
    lv_obj_set_press_lock(obj, false); /* Sliding off it is a way out. */
    lv_obj_set_style_radius(obj, 12, 0);
    lv_obj_set_style_bg_opa(obj, LV_OPA_COVER, 0);
    lv_color_t back = kind == MAIN ? ACCENT : kind == DANGER ? STOP : GROUND;
    lv_color_t down = kind == MAIN ? ACCENT_PRESSED : kind == DANGER ? STOP_PRESSED : PRESSED;
    lv_obj_set_style_bg_color(obj, back, 0);
    lv_obj_set_style_bg_color(obj, down, LV_STATE_PRESSED);
    lv_obj_set_style_bg_color(obj, RAISED, LV_STATE_DISABLED);
    lv_obj_set_style_text_color(obj, kind == MAIN ? ON_ACCENT : kind == DANGER ? lv_color_white() : INK, 0);
    lv_obj_set_style_text_color(obj, OFF, LV_STATE_DISABLED);
    if (kind == PLAIN) {
        lv_obj_set_style_border_width(obj, 2, 0);
        lv_obj_set_style_pad_all(obj, 3, 0);
        lv_obj_set_style_border_color(obj, EDGE, 0);
        lv_obj_set_style_border_color(obj, RAISED, LV_STATE_DISABLED);
    }
    lv_obj_set_user_data(obj, packed(act, 0, 0));
    lv_obj_add_event_cb(obj, on_tap, LV_EVENT_CLICKED, NULL);
    return obj;
}

lv_obj_t *text_button(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, int32_t h, Kind kind, ScreenAct act,
                      Font f, const char *text) {
    lv_obj_t *obj = button(parent, x, y, w, h, kind, act);
    lv_obj_t *words = lv_label_create(obj);
    lv_obj_set_style_text_font(words, fonts[f], 0);
    lv_label_set_text(words, text);
    lv_obj_center(words);
    return obj;
}

void set_entry(lv_obj_t *button, uint16_t revision, uint8_t index) {
    uintptr_t what = (uintptr_t)lv_obj_get_user_data(button);
    lv_obj_set_user_data(button, packed((ScreenAct)(what >> 24), revision, index));
}

void logo(lv_obj_t *parent, int32_t x, int32_t y, bool large) {
    lv_obj_t *image = lv_image_create(parent);
    lv_image_set_src(image, &logos[large]);
    lv_obj_set_pos(image, x, y);
}

void set_text(lv_obj_t *label, const char *text) {
    if (strcmp(lv_label_get_text(label), text) != 0) lv_label_set_text(label, text);
}

void set_font(lv_obj_t *label, Font f) {
    if (lv_obj_get_style_text_font(label, LV_PART_MAIN) != fonts[f]) {
        lv_obj_set_style_text_font(label, fonts[f], 0);
    }
}

void set_shown(lv_obj_t *obj, bool shown) {
    if (lv_obj_is_hidden(obj) == shown) lv_obj_set_hidden(obj, !shown);
}

void set_enabled(lv_obj_t *button, bool enabled) {
    if (lv_obj_has_state(button, LV_STATE_DISABLED) == enabled) {
        lv_obj_set_state(button, LV_STATE_DISABLED, !enabled);
    }
}

void set_marked(lv_obj_t *obj, bool marked) {
    int32_t width = marked ? 5 : 2;
    if (lv_obj_get_style_border_width(obj, LV_PART_MAIN) == width) return;
    lv_obj_set_style_border_width(obj, width, 0);
    lv_obj_set_style_border_color(obj, marked ? ACCENT : EDGE, 0);
    /* What is inside stays where it is. */
    lv_obj_set_style_pad_all(obj, 5 - width, 0);
}

void fit_text(lv_obj_t *label, const char *text, int32_t width, int32_t height, const Font *sizes, int n) {
    int i = 0;
    for (; i < n - 1; i++) {
        lv_point_t size;
        lv_text_get_size(&size, text, fonts[sizes[i]], 0, LINE_SPACE, width, LV_TEXT_FLAG_NONE);
        if (size.y <= height && size.x <= width) break;
    }
    set_font(label, sizes[i]);
    set_text(label, text);
}

lv_color_t ring_color(const ScreenLook *look, bool lit) {
    static const uint32_t COLORS[] = {
        [SCREEN_RING_DARK] = 0x6d675e,  [SCREEN_RING_BLUE] = 0x6aa5ff,  [SCREEN_RING_PURPLE] = 0xbd97ff,
        [SCREEN_RING_WHITE] = 0xffffff, [SCREEN_RING_GREEN] = 0x45d287, [SCREEN_RING_RED] = 0xff6a5e,
    };
    return tone(look->ring_blinks && !lit ? 0x3b3939 : COLORS[look->ring]);
}
