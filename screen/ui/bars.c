/* Where the time of a solve went, one bar for each part of it. There is one set of them, which goes to the page that
 * shows it. */
#include "pages.h"

#define BAR_GAP 10
#define NAME_W 130
#define KEY_H 26
#define BARS (int)(sizeof((ScreenLook *)0)->splits / sizeof *((ScreenLook *)0)->splits)

static lv_obj_t *bar(lv_obj_t *parent, lv_color_t color) {
    lv_obj_t *obj = box(parent, 0, 0, 0, 0);
    paint(obj, color, 3);
    return obj;
}

static struct {
    lv_obj_t *all, *key;
    struct {
        lv_obj_t *row, *name, *looking, *turning, *time;
    } bars[BARS];
} bars;

static void make(lv_obj_t *parent) {
    bars.all = box(parent, 0, 0, 0, 0);
    for (int i = 0; i < BARS; i++) {
        lv_obj_t *row = bars.bars[i].row = box(bars.all, 0, 0, lv_pct(100), 0);
        bars.bars[i].name = label(row, 0, 0, 0, TEXT_21, INK, "");
        bars.bars[i].looking = bar(row, EDGE);
        bars.bars[i].turning = bar(row, ACCENT);
        bars.bars[i].time = label(row, 0, 0, 0, TEXT_21, INK, "");
        lv_obj_align(bars.bars[i].time, LV_ALIGN_RIGHT_MID, 0, 0);
        lv_obj_align(bars.bars[i].name, LV_ALIGN_LEFT_MID, 0, 0);
        lv_label_set_long_mode(bars.bars[i].name, LV_LABEL_LONG_MODE_CLIP);
    }
    bars.key = label(bars.all, 0, 0, 0, TEXT_SMALL, MUTED, "Grey is looking, orange is turning");
}

/* The width that the widest of these texts needs. */
static int32_t widest(const ScreenLook *look, bool times) {
    const lv_font_t *font = lv_obj_get_style_text_font(bars.bars[0].name, LV_PART_MAIN);
    int32_t most = 0;
    for (int i = 0; i < look->parts; i++) {
        lv_point_t size;
        const char *text = str(times ? look->splits[i].time : look->splits[i].name);
        lv_text_get_size(&size, text, font, 0, 0, LV_COORD_MAX, LV_TEXT_FLAG_NONE);
        most = LV_MAX(most, size.x);
    }
    return most;
}

/* As many as there are share the height. */
void bars_fill(const ScreenLook *look, lv_obj_t *parent, int32_t left, int32_t width) {
    if (!bars.all) make(parent);
    if (lv_obj_get_parent(bars.all) != parent) lv_obj_set_parent(bars.all, parent);
    lv_obj_set_pos(bars.all, left, 0);
    lv_obj_set_size(bars.all, width, BARS_H);
    int parts = look->parts;
    set_shown(bars.all, parts > 0);
    int32_t step = LV_MIN((BARS_H - KEY_H) / LV_MAX(parts, 1), 36);
    int32_t top = (BARS_H - KEY_H - step * parts) / 2, thick = LV_MIN(step - 6, 22);
    int32_t name_w = LV_MIN(widest(look, false), NAME_W), x = name_w + BAR_GAP;
    int32_t w = LV_MAX(width - x - BAR_GAP - widest(look, true), 0);
    for (int i = 0; i < BARS; i++) {
        set_shown(bars.bars[i].row, i < parts);
        if (i >= parts) continue;
        const ScreenSplitRow *part = &look->splits[i];
        int32_t looking = w * part->looking / 100, turning = w * part->turning / 100;
        lv_obj_set_y(bars.bars[i].row, top + i * step);
        lv_obj_set_height(bars.bars[i].row, step);
        set_text(bars.bars[i].name, str(part->name));
        lv_obj_set_width(bars.bars[i].name, name_w);
        set_text(bars.bars[i].time, str(part->time));
        lv_obj_set_pos(bars.bars[i].looking, x, (step - thick) / 2);
        lv_obj_set_size(bars.bars[i].looking, LV_MAX(looking - 2, 0), thick);
        lv_obj_set_pos(bars.bars[i].turning, x + looking, (step - thick) / 2);
        lv_obj_set_size(bars.bars[i].turning, turning, thick);
    }
    lv_obj_set_y(bars.key, top + step * parts + 2);
}
