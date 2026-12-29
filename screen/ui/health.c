/* How the machine is. */
#include "pages.h"

#define ROWS ((int)(sizeof((ScreenLook *)0)->health / sizeof(ScreenHealthRow)))
#define ROW_H 64

static struct {
    lv_obj_t *dot, *words, *rest, *asking, *address;
    lv_obj_t *dots[ROWS], *names[ROWS], *values[ROWS];
} health;

static lv_obj_t *dot(lv_obj_t *parent, int32_t x, int32_t y, int32_t size) {
    lv_obj_t *obj = box(parent, x, y, size, size);
    lv_obj_set_style_radius(obj, LV_RADIUS_CIRCLE, 0);
    lv_obj_set_style_bg_opa(obj, LV_OPA_COVER, 0);
    return obj;
}

static void set_dot(lv_obj_t *obj, ScreenHealth state) {
    lv_color_t color = state == SCREEN_HEALTH_GOOD ? GOOD : state == SCREEN_HEALTH_BAD ? TROUBLE : LINE;
    if (!lv_color_eq(lv_obj_get_style_bg_color(obj, LV_PART_MAIN), color)) lv_obj_set_style_bg_color(obj, color, 0);
}

lv_obj_t *health_make(void) {
    lv_obj_t *root = sub_page("Health");
    health.asking = label(root, BODY_X, BODY_Y, BODY_W, TEXT_30, MUTED, "Loading");
    health.rest = box(root, BODY_X, BODY_Y, BODY_W, BODY_H);
    health.dot = dot(health.rest, 0, 9, 24);
    health.words = label(health.rest, 40, 0, BODY_W - 40, WIDE_30, INK, "");
    int32_t w = BODY_W / 2;
    for (int i = 0; i <= ROWS; i++) {
        lv_obj_t *row = box(health.rest, i % 2 * w, 62 + i / 2 * ROW_H, i < ROWS ? w : BODY_W, ROW_H);
        /* The last one is the web address, which takes a whole line. */
        lv_obj_t *mark = dot(row, 5, 10, 14);
        lv_obj_t *name = label(row, 40, 0, 0, TEXT_24, MUTED, "Web page");
        lv_obj_t *value = label(row, 40, 28, (i < ROWS ? w : BODY_W) - 44, TEXT_24, INK, "");
        lv_label_set_long_mode(value, LV_LABEL_LONG_MODE_DOTS);
        lv_obj_set_height(value, 32);
        set_dot(mark, SCREEN_HEALTH_PLAIN);
        if (i < ROWS) {
            health.dots[i] = mark;
            health.names[i] = name;
            health.values[i] = value;
        } else {
            health.address = value;
        }
    }
    return root;
}

void health_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    set_shown(health.rest, look->health_known);
    set_shown(health.asking, !look->health_known);
    set_dot(health.dot, look->is_healthy ? SCREEN_HEALTH_GOOD : SCREEN_HEALTH_BAD);
    static const Font SIZES[] = {WIDE_30, WIDE_26, TEXT_24};
    fit_text(health.words, str(look->health_words), BODY_W - 40, 44, ARRAY(SIZES));
    for (int i = 0; i < ROWS; i++) {
        set_dot(health.dots[i], look->health[i].state);
        set_text(health.names[i], str(look->health[i].name));
        set_text(health.values[i], str(look->health[i].value));
    }
    set_text(health.address, look->address[0] ? str(look->address) : "No network yet");
}
