/* Finds text on the page that is cut off, or that covers something else. For tests only. */
#include <emscripten.h>

#include "lvgl.h"

#define MOST 160
/* The boxes of letters have some air above and below. */
#define AIR 5

typedef struct {
    const lv_obj_t *obj;
    lv_area_t area;
} Place;

static struct {
    Place texts[MOST], buttons[MOST];
    int n_texts, n_buttons;
    char found[200];
} tight;

/* False if they have nothing in common. */
static bool overlap(lv_area_t *both, const lv_area_t *a, const lv_area_t *b) {
    *both = (lv_area_t){LV_MAX(a->x1, b->x1), LV_MAX(a->y1, b->y1), LV_MIN(a->x2, b->x2), LV_MIN(a->y2, b->y2)};
    return both->x1 <= both->x2 && both->y1 <= both->y2;
}

static void found(const char *what, const lv_obj_t *label) {
    if (!tight.found[0]) lv_snprintf(tight.found, sizeof tight.found, "%s: %s", what, lv_label_get_text(label));
}

static bool is_in(const lv_obj_t *obj, const lv_obj_t *parent) {
    for (; obj; obj = lv_obj_get_parent(obj)) {
        if (obj == parent) return true;
    }
    return false;
}

/* `seen` is the part of the display where `obj` can show at all, and `scrolls` if it can be moved in it. */
static void look(const lv_obj_t *obj, lv_area_t seen, bool scrolls) {
    if (lv_obj_is_hidden(obj)) return;
    lv_area_t at;
    lv_obj_get_coords(obj, &at);
    if (lv_obj_check_type(obj, &lv_label_class) && lv_label_get_text(obj)[0]) {
        lv_point_t size;
        int32_t width = lv_obj_get_content_width(obj);
        lv_text_get_size(&size, lv_label_get_text(obj), lv_obj_get_style_text_font(obj, LV_PART_MAIN), 0,
                         lv_obj_get_style_text_line_space(obj, LV_PART_MAIN), width, LV_TEXT_FLAG_NONE);
        /* What is cut on purpose ends with dots. */
        bool dots = lv_label_get_long_mode(obj) == LV_LABEL_LONG_MODE_DOTS;
        if (!dots && size.y > lv_area_get_height(&at) + AIR) found("cut off", obj);
        lv_text_align_t align = lv_obj_get_style_text_align(obj, LV_PART_MAIN);
        int32_t room = LV_MAX(width - size.x, 0);
        at.x1 += align == LV_TEXT_ALIGN_CENTER ? room / 2 : align == LV_TEXT_ALIGN_RIGHT ? room : 0;
        at.x2 = at.x1 + LV_MIN(size.x, width) - 1;
        lv_area_t in_view;
        bool shows = overlap(&in_view, &at, &seen);
        bool whole = shows && in_view.x1 <= at.x1 && in_view.x2 >= at.x2 && in_view.y1 <= at.y1 + AIR && in_view.y2 >= at.y2 - AIR;
        if (!scrolls && !whole) found("sticks out", obj);
        if (shows && tight.n_texts < MOST) tight.texts[tight.n_texts++] = (Place){obj, in_view};
        return;
    }
    lv_area_t inner;
    if (!overlap(&inner, &at, &seen)) return;
    if (lv_obj_is_clickable(obj) && !lv_obj_is_scrollable(obj) && tight.n_buttons < MOST) {
        tight.buttons[tight.n_buttons++] = (Place){obj, inner};
    }
    scrolls = scrolls || lv_obj_is_scrollable(obj);
    for (uint32_t i = 0; i < lv_obj_get_child_count(obj); i++) look(lv_obj_get_child(obj, (int32_t)i), inner, scrolls);
}

static bool covers(const Place *a, const Place *b) {
    lv_area_t both;
    return overlap(&both, &a->area, &b->area) && lv_area_get_height(&both) > AIR && lv_area_get_width(&both) > 1;
}

EMSCRIPTEN_KEEPALIVE const char *web_tight(void) {
    tight.n_texts = tight.n_buttons = 0;
    tight.found[0] = 0;
    lv_obj_t *screen = lv_screen_active();
    lv_obj_update_layout(screen);
    lv_area_t all = {0, 0, LV_HOR_RES - 1, LV_VER_RES - 1};
    for (uint32_t i = 0; i < lv_obj_get_child_count(screen); i++) look(lv_obj_get_child(screen, (int32_t)i), all, false);
    for (int i = 0; i < tight.n_texts; i++) {
        for (int j = i + 1; j < tight.n_texts; j++) {
            if (covers(&tight.texts[i], &tight.texts[j])) found("covers another text", tight.texts[i].obj);
        }
        for (int j = 0; j < tight.n_buttons; j++) {
            bool own = is_in(tight.texts[i].obj, tight.buttons[j].obj);
            if (!own && covers(&tight.texts[i], &tight.buttons[j])) found("covers a button", tight.texts[i].obj);
        }
    }
    return tight.found;
}
