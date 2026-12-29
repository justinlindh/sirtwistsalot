/* Lists of any length, with a handful of items that are used again and again. */
#include "pages.h"

/* From the beginning of one line of items to the next. */
static int32_t step(const Shelf *s) { return (s->sideways ? s->w : s->h) + GAP; }

static int32_t lines(const Shelf *s) { return (s->shown.count + s->extra + s->lanes - 1) / s->lanes; }

static int32_t scrolled(const Shelf *s) {
    int32_t at = s->sideways ? lv_obj_get_scroll_x(s->area) : lv_obj_get_scroll_y(s->area);
    return LV_MAX(at, 0);
}

/* Gives each item the row that belongs where it is. */
static void place(Shelf *s) {
    int32_t count = s->shown.count + s->extra, in_all = s->items / s->lanes;
    int32_t first = LV_CLAMP(0, scrolled(s) / step(s), LV_MAX(lines(s) - in_all, 0));
    for (int32_t i = first * s->lanes; i < (first + in_all) * s->lanes; i++) {
        lv_obj_t *item = s->item[i % s->items];
        bool used = i < count;
        set_shown(item, used);
        if (!used) continue;
        int32_t along = i / s->lanes * step(s), across = i % s->lanes * ((s->sideways ? s->h : s->w) + GAP);
        lv_obj_set_pos(item, s->sideways ? along : across, s->sideways ? across : along);
        ScreenRow row;
        bool here = i < s->shown.count && screen_row(ui_now(), (uint8_t)s->list, (uint16_t)i, &row);
        s->fill(item, here ? &row : NULL, (uint16_t)i, s->look);
    }
}

static void on_scroll(lv_event_t *event) {
    Shelf *s = lv_event_get_user_data(event);
    if (s->look) place(s);
}

/* One line that comes into view, one that leaves it, and one more that is fetched ahead. */
static int needed(const Shelf *s, int most) {
    int32_t seen = s->room / step(s) + 1;
    return (int)LV_MIN((seen + 2) * s->lanes, most / s->lanes * s->lanes);
}

static void clear(Shelf *s) {
    for (int i = 0; i < s->made; i++) lv_obj_set_hidden(s->item[i], true);
    s->look = NULL;
    s->shown = (ScreenListState){.chosen = -1};
}

void shelf_arrange(Shelf *s, int32_t lanes, int32_t w, int32_t y, int32_t h) {
    s->lanes = lanes;
    s->w = w;
    s->room = h;
    lv_obj_set_y(s->area, y);
    lv_obj_set_height(s->area, h);
    lv_obj_scroll_to_y(s->area, 0, LV_ANIM_OFF);
    s->items = needed(s, s->made);
    clear(s);
}

void shelf_make(Shelf *s, lv_obj_t *root, int32_t x, int32_t y, int32_t w, int32_t h) {
    s->area = box(root, x, y, w, h);
    s->room = s->sideways ? w : h;
    lv_obj_set_scrollable(s->area, true);
    /* Or a finger between the items couldn't scroll it. */
    lv_obj_set_clickable(s->area, true);
    lv_obj_set_scroll_dir(s->area, s->sideways ? LV_DIR_HOR : LV_DIR_VER);
    lv_obj_set_scroll_elastic(s->area, false);
    /* Keeps the area as long as the list. */
    s->end = box(s->area, 0, 0, 1, 1);
    s->items = s->made = needed(s, MOST_ITEMS);
    for (int i = 0; i < s->made; i++) s->item[i] = s->make(s->area);
    clear(s);
    lv_obj_add_event_cb(s->area, on_scroll, LV_EVENT_SCROLL, s);
}

void shelf_fill(Shelf *s, ScreenListState now, const ScreenLook *look) {
    bool first = !s->look || (now.is_known && !s->shown.is_known);
    bool other = now.chosen != s->shown.chosen;
    s->look = look;
    s->shown = now;
    int32_t end = LV_MAX(lines(s) * step(s) - GAP - 1, 0);
    if (s->tail) {
        bool shows = now.is_known && lv_label_get_text(s->tail)[0];
        set_shown(s->tail, shows);
        lv_obj_set_y(s->tail, end + GAP);
        lv_obj_update_layout(s->tail);
        if (shows) end += GAP + lv_obj_get_height(s->tail);
    }
    lv_obj_set_pos(s->end, s->sideways ? end : 0, s->sideways ? 0 : end);
    lv_obj_update_layout(s->area);
    /* A list that got shorter may end above what was in view. */
    lv_obj_readjust_scroll(s->area, LV_ANIM_OFF);
    if ((first || other) && now.chosen >= 0) {
        /* The present one comes into view, and nothing moves if it's there already. */
        int32_t at = now.chosen / s->lanes * step(s), size = step(s) - GAP;
        int32_t from = scrolled(s);
        if (at < from || at + size > from + s->room) {
            int32_t to = LV_CLAMP(0, at < from ? at : at + size - s->room, LV_MAX(end + 1 - s->room, 0));
            if (s->sideways) {
                lv_obj_scroll_to_x(s->area, to, LV_ANIM_OFF);
            } else {
                lv_obj_scroll_to_y(s->area, to, LV_ANIM_OFF);
            }
        }
    }
    place(s);
}
