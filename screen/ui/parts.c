#include "parts.h"

#include <stdlib.h>
#include <string.h>

#include "cube.h"
#include "ui.h"
#include "ui_state.h"

extern const uint8_t asset_text[], asset_wide[], asset_logo_small[], asset_logo_large[];
extern const size_t asset_text_size, asset_wide_size, asset_logo_small_size, asset_logo_large_size;

int32_t ui_small_letters = SMALL_LETTERS;

static const struct {
    bool wide;
    int32_t size;
} SIZES[FONTS] = {
    [WIDE_160] = {true, 160}, [WIDE_112] = {true, 112}, [WIDE_84] = {true, 84},   [WIDE_58] = {true, 58},
    [WIDE_44] = {true, 44},   [WIDE_36] = {true, 36},   [WIDE_28] = {true, 28},   [WIDE_24] = {true, 24},
    [TEXT_30] = {false, 30},  [TEXT_26] = {false, 26},  [TEXT_21] = {false, 21},  /* This one can be tried in other sizes. */
    [TEXT_SMALL] = {false, 0},
};
#define LINE_SPACE 3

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
        fonts[f] = lv_tiny_ttf_create_data(file, size, f == TEXT_SMALL ? ui_small_letters : SIZES[f].size);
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

lv_obj_t *words(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, Font f, const char *text) {
    lv_obj_t *obj = lv_label_create(parent);
    lv_obj_set_pos(obj, x, y);
    if (w > 0) lv_obj_set_width(obj, w);
    lv_obj_set_style_text_font(obj, fonts[f], 0);
    lv_obj_set_style_text_line_space(obj, LINE_SPACE, 0);
    lv_label_set_text(obj, text);
    return obj;
}

lv_obj_t *label(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, Font f, lv_color_t color, const char *text) {
    lv_obj_t *obj = words(parent, x, y, w, f, text);
    lv_obj_set_style_text_color(obj, color, 0);
    return obj;
}

void paint(lv_obj_t *obj, lv_color_t color, int32_t radius) {
    lv_obj_set_style_bg_color(obj, color, 0);
    lv_obj_set_style_bg_opa(obj, LV_OPA_COVER, 0);
    lv_obj_set_style_radius(obj, radius, 0);
}

/* Buttons keep the entry that they stand for in the pointer that LVGL hands back, and have their act in the one
 * for the event. */

static void on_tap(lv_event_t *event) {
    uint32_t entry = (uint32_t)(uintptr_t)lv_obj_get_user_data(lv_event_get_current_target_obj(event));
    uint8_t act = (uint8_t)(uintptr_t)lv_event_get_user_data(event);
    screen_act(ui_now(), act, (uint16_t)(entry >> 16), (uint16_t)entry);
}

void set_entry(lv_obj_t *button, uint16_t revision, uint16_t index) {
    lv_obj_set_user_data(button, (void *)((uintptr_t)revision << 16 | index));
}

void set_act(lv_obj_t *button, ScreenAct act) {
    lv_obj_remove_event_cb(button, on_tap);
    lv_obj_add_event_cb(button, on_tap, LV_EVENT_CLICKED, (void *)(uintptr_t)act);
}

lv_obj_t *button(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, int32_t h, Kind kind, ScreenAct act) {
    LV_ASSERT(w >= TOUCH && h >= TOUCH);
    lv_obj_t *obj = box(parent, x, y, w, h);
    lv_obj_set_clickable(obj, true);
    lv_obj_set_press_lock(obj, false); /* Sliding off it is a way out. */
    lv_color_t back = kind == MAIN ? ACCENT : kind == DANGER ? STOP : GROUND;
    lv_color_t down = kind == MAIN ? ACCENT_PRESSED : kind == DANGER ? STOP_PRESSED : PRESSED;
    paint(obj, back, 10);
    lv_obj_set_style_bg_color(obj, down, LV_STATE_PRESSED);
    lv_obj_set_style_bg_color(obj, RAISED, LV_STATE_DISABLED);
    lv_obj_set_style_text_color(obj, kind == MAIN ? ON_ACCENT : kind == DANGER ? lv_color_white() : INK, 0);
    lv_obj_set_style_text_color(obj, OFF, LV_STATE_DISABLED);
    if (kind == PLAIN) {
        lv_obj_set_style_border_width(obj, 2, 0);
        lv_obj_set_style_border_color(obj, EDGE, 0);
        lv_obj_set_style_border_color(obj, PRESSED, LV_STATE_DISABLED);
        /* The one in use. It stays readable while it can't be tapped. */
        lv_obj_set_style_bg_color(obj, INK, LV_STATE_CHECKED);
        lv_obj_set_style_bg_color(obj, INK, LV_STATE_CHECKED | LV_STATE_PRESSED);
        lv_obj_set_style_bg_color(obj, INK, LV_STATE_CHECKED | LV_STATE_DISABLED);
        lv_obj_set_style_text_color(obj, BASE, LV_STATE_CHECKED);
        lv_obj_set_style_text_color(obj, BASE, LV_STATE_CHECKED | LV_STATE_DISABLED);
        lv_obj_set_style_border_color(obj, INK, LV_STATE_CHECKED);
        lv_obj_set_style_border_color(obj, INK, LV_STATE_CHECKED | LV_STATE_DISABLED);
    }
    set_act(obj, act);
    return obj;
}

lv_obj_t *text_button(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, int32_t h, Kind kind, ScreenAct act,
                      Font f, const char *text) {
    lv_obj_t *obj = button(parent, x, y, w, h, kind, act);
    lv_obj_center(words(obj, 0, 0, 0, f, text));
    return obj;
}

void logo(lv_obj_t *parent, int32_t x, int32_t y, bool large) {
    lv_obj_t *image = lv_image_create(parent);
    lv_image_set_src(image, &logos[large]);
    lv_obj_set_pos(image, x, y);
}

/* Icons, on a square of 38 units. A line goes from point to point, and stops at each `END`. */

#define ICON_UNITS 38
#define END -1

typedef struct {
    const float *line;
    /* x, y and radius of two circles at most. */
    float circles[2][3];
} Drawing;

static const float HOME_LINE[] = {5, 18, 19, 5, 33, 18, 33, 33, 5, 33, 5, 18, END, 15, 33, 15, 22, 23, 22, 23, 33, END, END};
static const float PRACTICE_LINE[] = {5, 5,  33, 5,  33, 33, 5,  33, 5,   5,  END, 14, 5,  14, 33, END,
                                      24, 5, 24, 33, END, 5, 14, 33, 14, END, 5,  24, 33, 24, END, END};
static const float TIMER_LINE[] = {19, 22, 19, 15, END, 15, 4, 23, 4, END, 19, 4, 19, 10, END, END};
static const float PLAY_LINE[] = {11, 6, 11, 32, 32, 19, 11, 6, END, END};
static const float SETTINGS_LINE[] = {5, 11, 18, 11, END, 26, 11, 33, 11, END, 5, 27, 12, 27, END, 20, 27, 33, 27, END, END};
static const float CUBE_LINE[] = {19, 4,  33, 11, 33, 27, 19, 34, 5,  27, 5,  11,  19, 4, END,
                                  5,  11, 19, 18, 33, 11, END, 19, 18, 19, 34, END, END};
static const float MAT_LINE[] = {3,  9,  35, 9,  35, 29, 3,  29, 3, 9,  END, 14, 14, 24, 14, 24, 20, 14, 20,
                                 14, 14, END, 8, 24, 9, 24, END, 29, 24, 30, 24, END, END};
static const float BACK_LINE[] = {24, 8, 13, 19, 24, 30, END, END};

static const Drawing DRAWINGS[] = {
    [ICON_HOME] = {.line = HOME_LINE},
    [ICON_PRACTICE] = {.line = PRACTICE_LINE},
    [ICON_TIMER] = {.line = TIMER_LINE, .circles = {{19, 22, 12}}},
    [ICON_PLAY] = {.line = PLAY_LINE},
    [ICON_SETTINGS] = {.line = SETTINGS_LINE, .circles = {{22, 11, 4}, {16, 27, 4}}},
    [ICON_CUBE] = {.line = CUBE_LINE},
    [ICON_MAT] = {.line = MAT_LINE},
    [ICON_BACK] = {.line = BACK_LINE},
    [ICON_SHOWS] = {.line = PLAY_LINE},
};

static void draw_icon(lv_event_t *event) {
    lv_obj_t *obj = lv_event_get_target_obj(event);
    lv_layer_t *layer = lv_event_get_layer(event);
    const Drawing *drawing = &DRAWINGS[(uintptr_t)lv_event_get_user_data(event)];
    lv_area_t at;
    lv_obj_get_coords(obj, &at);
    float unit = (float)lv_obj_get_width(obj) / ICON_UNITS;
    int32_t width = LV_MAX((int32_t)(2.3f * unit + 0.5f), 2);

    lv_draw_line_dsc_t line;
    lv_draw_line_dsc_init(&line);
    line.color = lv_obj_get_style_text_color(obj, LV_PART_MAIN);
    line.width = width;
    line.round_start = line.round_end = true;
    for (const float *p = drawing->line; *p != END; p++) {
        for (; p[2] != END; p += 2) {
            line.p1 = (lv_point_precise_t){at.x1 + (int32_t)(p[0] * unit), at.y1 + (int32_t)(p[1] * unit)};
            line.p2 = (lv_point_precise_t){at.x1 + (int32_t)(p[2] * unit), at.y1 + (int32_t)(p[3] * unit)};
            lv_draw_line(layer, &line);
        }
        p += 2;
    }
    lv_draw_arc_dsc_t arc;
    lv_draw_arc_dsc_init(&arc);
    arc.color = line.color;
    arc.width = width;
    arc.start_angle = 0;
    arc.end_angle = 360;
    for (int i = 0; i < 2 && drawing->circles[i][2] > 0; i++) {
        const float *c = drawing->circles[i];
        arc.center = (lv_point_t){at.x1 + (int32_t)(c[0] * unit), at.y1 + (int32_t)(c[1] * unit)};
        arc.radius = (uint16_t)(c[2] * unit + (float)width / 2);
        lv_draw_arc(layer, &arc);
    }
}

lv_obj_t *icon(lv_obj_t *parent, int32_t x, int32_t y, int32_t size, Icon which) {
    lv_obj_t *obj = box(parent, x, y, size, size);
    lv_obj_add_event_cb(obj, draw_icon, LV_EVENT_DRAW_MAIN, (void *)(uintptr_t)which);
    return obj;
}

/* From the front, a little from the right and from above. */
#define TURN (-0.59f)
#define TILT 0.45f

void cube_view_make(CubeView *v, lv_obj_t *parent, int32_t x, int32_t y, int32_t size) {
    v->size = size;
    v->ground = GROUND_RGB;
    v->scale = 1;
    v->canvas = lv_canvas_create(parent);
    lv_obj_set_pos(v->canvas, x, y);
}

void cube_view_show(CubeView *v, const uint8_t known[54], const int16_t behind[6]) {
    uint8_t cube[54];
    for (int i = 0; i < 54; i++) cube[i] = known ? known[i] : 6;
    if (v->drawn && memcmp(cube, v->shown, sizeof cube) == 0 && memcmp(behind, v->behind, sizeof v->behind) == 0) return;
    if (!v->picture) {
        /* It stays. Without enough memory the rest of the page still shows. */
        v->picture = ui_picture((size_t)(v->size * v->size) * sizeof *v->picture);
        if (!v->picture) return;
        lv_canvas_set_buffer(v->canvas, v->picture, v->size, v->size, LV_COLOR_FORMAT_RGB565);
    }
    memcpy(v->shown, cube, sizeof cube);
    memcpy(v->behind, behind, sizeof v->behind);
    v->drawn = true;
    CubeColors colors = {.ground = v->ground, .body = 0x0b0a09, .scale = v->scale};
    for (int i = 0; i < 54; i++) colors.stickers[i] = STICKERS[cube[i]];
    cube_draw(v->picture, v->size, &colors, TURN, TILT, v->behind);
    lv_obj_invalidate(v->canvas);
}

void cube_view_fill(CubeView *v, const ScreenLook *look) {
    cube_view_show(v, look->has_cube ? look->cube : NULL, look->behind);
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

void set_marked(lv_obj_t *button, bool marked) {
    if (lv_obj_has_state(button, LV_STATE_CHECKED) != marked) lv_obj_set_state(button, LV_STATE_CHECKED, marked);
}

void set_color(lv_obj_t *obj, lv_color_t color) {
    if (!lv_color_eq(lv_obj_get_style_text_color(obj, LV_PART_MAIN), color)) {
        lv_obj_set_style_text_color(obj, color, 0);
    }
}

void set_ground(lv_obj_t *obj, lv_color_t color) {
    if (!lv_color_eq(lv_obj_get_style_bg_color(obj, LV_PART_MAIN), color)) lv_obj_set_style_bg_color(obj, color, 0);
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

/* One side of a cube. The nine colors fit into the pointer that LVGL keeps for whoever makes an object. */

static void draw_stickers(lv_event_t *event) {
    lv_obj_t *obj = lv_event_get_current_target_obj(event);
    uint32_t colors = (uint32_t)(uintptr_t)lv_obj_get_user_data(obj);
    lv_area_t all;
    lv_obj_get_coords(obj, &all);
    int32_t step = (lv_area_get_width(&all) + 2) / 3;
    lv_draw_rect_dsc_t one;
    lv_draw_rect_dsc_init(&one);
    one.radius = 3;
    for (int i = 0; i < 9; i++) {
        one.bg_color = tone(STICKERS[colors >> 3 * i & 7]);
        int32_t x = all.x1 + i % 3 * step, y = all.y1 + i / 3 * step;
        lv_area_t area = {x, y, x + step - 3, y + step - 3};
        lv_draw_rect(lv_event_get_layer(event), &one, &area);
    }
}

lv_obj_t *stickers_make(lv_obj_t *parent, int32_t size) {
    lv_obj_t *obj = box(parent, 0, 0, size, size);
    lv_obj_add_event_cb(obj, draw_stickers, LV_EVENT_DRAW_MAIN, NULL);
    return obj;
}

void stickers_show(lv_obj_t *obj, const uint8_t colors[9]) {
    uint32_t all = 0;
    for (int i = 0; i < 9; i++) all |= (uint32_t)(colors[i] & 7) << 3 * i;
    if (all == (uint32_t)(uintptr_t)lv_obj_get_user_data(obj)) return;
    lv_obj_set_user_data(obj, (void *)(uintptr_t)all);
    lv_obj_invalidate(obj);
}
