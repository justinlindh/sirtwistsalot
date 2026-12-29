/* Around the pages: the places at the left edge, and one strip at the bottom for every message, with small signs
 * of what is connected. */
#include "pages.h"

/* Places */

#define PLACES 4
#define PLACE_STEP 104
#define ICON_SIZE 38

static struct {
    lv_obj_t *root;
    struct {
        lv_obj_t *button, *icon, *back, *name;
    } places[PLACES];
} rail;

static const struct {
    ScreenPlace place;
    Icon icon;
    const char *name;
    ScreenAct act;
} PLACE[PLACES] = {
    {SCREEN_PLACE_HOME, ICON_HOME, "Home", SCREEN_ACT_GO_HOME},
    {SCREEN_PLACE_PRACTICE, ICON_PRACTICE, "Practice", SCREEN_ACT_GO_PRACTICE},
    {SCREEN_PLACE_TIMER, ICON_TIMER, "Timer", SCREEN_ACT_GO_TIMER},
    {SCREEN_PLACE_PLAY, ICON_PLAY, "Play", SCREEN_ACT_GO_PLAY},
};

static void rail_make(lv_obj_t *parent) {
    rail.root = box(parent, EDGE_X, PAGE_Y, RAIL_W, PAGE_H);
    for (int i = 0; i < PLACES; i++) {
        lv_obj_t *obj = button(rail.root, 0, i * PLACE_STEP, RAIL_W, TOUCH, PLAIN, PLACE[i].act);
        lv_obj_set_style_border_width(obj, 0, 0);
        /* Up to the edge, and to the next one. */
        lv_obj_set_ext_click_area(obj, 2);
        rail.places[i].button = obj;
        rail.places[i].icon = icon(obj, (RAIL_W - ICON_SIZE) / 2, 18, ICON_SIZE, PLACE[i].icon);
        lv_obj_t *line = box(obj, 0, 62, RAIL_W, 28);
        lv_obj_set_flex_flow(line, LV_FLEX_FLOW_ROW);
        lv_obj_set_flex_align(line, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER);
        lv_obj_set_style_pad_column(line, 1, 0);
        rail.places[i].back = icon(line, 0, 0, 16, ICON_BACK);
        rail.places[i].name = words(line, 0, 0, 0, TEXT_21, PLACE[i].name);
    }
}

static void rail_fill(const ScreenLook *look) {
    for (int i = 0; i < PLACES; i++) {
        bool here = look->place == PLACE[i].place;
        set_ground(rail.places[i].button, here ? PRESSED : GROUND);
        set_color(rail.places[i].button, here ? INK : MUTED);
        set_color(rail.places[i].icon, here ? ACCENT : MUTED);
        set_shown(rail.places[i].back, here && look->is_inside);
    }
}

/* The strip at the bottom */

#define WORD_MOST 600
#define WORD_ICON 34
#define SIGN 28

static struct {
    lv_obj_t *root;
    lv_obj_t *word, *mat, *cube, *text;
    lv_obj_t *aside, *aside_dot;
    lv_obj_t *signs, *mock, *cube_sign, *battery, *mat_sign, *mats;
} strip;

static void strip_make(lv_obj_t *parent) {
    strip.root = box(parent, EDGE_X, STRIP_Y, UI_WIDTH - 2 * EDGE_X, STRIP_H);

    strip.word = box(strip.root, 0, 0, LV_SIZE_CONTENT, STRIP_H);
    paint(strip.word, INK, 10);
    lv_obj_set_style_text_color(strip.word, BASE, 0);
    lv_obj_set_style_pad_hor(strip.word, 14, 0);
    lv_obj_set_style_pad_column(strip.word, 10, 0);
    lv_obj_set_flex_flow(strip.word, LV_FLEX_FLOW_ROW);
    lv_obj_set_flex_align(strip.word, LV_FLEX_ALIGN_START, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER);
    lv_obj_set_clickable(strip.word, true);
    lv_obj_set_ext_click_area(strip.word, 4);
    set_act(strip.word, SCREEN_ACT_WORD);
    strip.mat = icon(strip.word, 0, 0, WORD_ICON, ICON_MAT);
    strip.cube = icon(strip.word, 0, 0, WORD_ICON, ICON_CUBE);
    lv_obj_set_style_text_color(strip.mat, ACCENT_DARK, 0);
    lv_obj_set_style_text_color(strip.cube, ACCENT_DARK, 0);
    strip.text = words(strip.word, 0, 0, 0, TEXT_21, "");

    strip.aside = label(strip.root, 0, 0, 0, TEXT_SMALL, MUTED, "");
    lv_obj_align(strip.aside, LV_ALIGN_LEFT_MID, 4, 0);
    strip.aside_dot = box(strip.root, PAGE_X - EDGE_X, (STRIP_H - 10) / 2, 10, 10);
    paint(strip.aside_dot, ACCENT, LV_RADIUS_CIRCLE);

    strip.signs = box(strip.root, 0, 0, LV_SIZE_CONTENT, STRIP_H);
    lv_obj_align(strip.signs, LV_ALIGN_RIGHT_MID, 0, 0);
    lv_obj_set_flex_flow(strip.signs, LV_FLEX_FLOW_ROW);
    lv_obj_set_flex_align(strip.signs, LV_FLEX_ALIGN_END, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER);
    lv_obj_set_style_pad_column(strip.signs, 8, 0);
    lv_obj_set_style_text_color(strip.signs, MUTED, 0);
    strip.cube_sign = icon(strip.signs, 0, 0, SIGN, ICON_CUBE);
    strip.battery = words(strip.signs, 0, 0, 0, TEXT_SMALL, "");
    strip.mat_sign = icon(strip.signs, 0, 0, SIGN, ICON_MAT);
    strip.mats = words(strip.signs, 0, 0, 0, TEXT_SMALL, "");
    strip.mock = words(strip.signs, 0, 0, 0, TEXT_SMALL, "Mock machine");
}

/* A long message gets two lines, in smaller letters. */
static void word_fill(const char *text) {
    lv_point_t size;
    set_font(strip.text, TEXT_21);
    lv_text_get_size(&size, text, lv_obj_get_style_text_font(strip.text, LV_PART_MAIN), 0, 0, LV_COORD_MAX,
                     LV_TEXT_FLAG_NONE);
    bool one_line = size.x < WORD_MOST - 28;
    lv_label_set_long_mode(strip.text, one_line ? LV_LABEL_LONG_MODE_WRAP : LV_LABEL_LONG_MODE_DOTS);
    lv_obj_set_size(strip.text, one_line ? LV_SIZE_CONTENT : WORD_MOST - 28, one_line ? LV_SIZE_CONTENT : STRIP_H - 4);
    lv_obj_set_style_text_line_space(strip.text, one_line ? 0 : -2, 0);
    if (!one_line) set_font(strip.text, TEXT_SMALL);
    set_text(strip.text, text);
}

static void strip_fill(const ScreenLook *look) {
    bool any = look->word_about != SCREEN_WORD_NOTHING;
    set_shown(strip.word, any);
    if (any) {
        set_shown(strip.mat, look->word_about == SCREEN_WORD_MAT);
        set_shown(strip.cube, look->word_about == SCREEN_WORD_SMART_CUBE);
        word_fill(str(look->word));
    }
    char text[40] = "";
    if (look->updating) lv_snprintf(text, sizeof text, "Updating this screen, %u %%", look->updated_percent);
    bool dotted = !look->updating && look->aside_is_new;
    set_text(strip.aside, look->updating ? text : str(look->aside));
    lv_obj_align(strip.aside, LV_ALIGN_LEFT_MID, dotted ? PAGE_X - EDGE_X + 18 : 4, 0);
    set_shown(strip.aside, !any);
    set_shown(strip.aside_dot, dotted && !any);

    /* A message may need the room of these two, which are always the same. */
    set_shown(strip.mock, look->mock && !any);
    bool cube = look->signs && look->has_smart_cube, mat = look->signs && look->mats > 0;
    set_shown(strip.cube_sign, cube);
    text[0] = 0;
    if (look->cube_battery >= 0) lv_snprintf(text, sizeof text, "%d%%", look->cube_battery);
    set_text(strip.battery, text);
    set_shown(strip.battery, cube && text[0]);
    lv_color_t color = look->cube_battery_low ? WARNING : MUTED;
    set_color(strip.cube_sign, color);
    set_color(strip.battery, color);
    set_shown(strip.mat_sign, mat);
    set_shown(strip.mats, mat);
    set_text(strip.mats, look->mats > 1 ? "2 mats" : "Mat");
}

void frame_make(lv_obj_t *parent) {
    rail_make(parent);
    strip_make(parent);
}

void frame_fill(const ScreenLook *look) {
    /* Nothing is beside a running clock, or beside a machine that turns. */
    bool dueling = look->page == SCREEN_PAGE_DUEL && (look->duel == SCREEN_DUEL_TURNING || look->duel == SCREEN_DUEL_RUNNING);
    bool shown = look->place != SCREEN_PLACE_NOWHERE && look->timer != SCREEN_TIMER_SOLVING && !look->puppet_is_on && !dueling;
    set_shown(rail.root, shown);
    set_shown(strip.root, shown);
    if (!shown) return;
    rail_fill(look);
    strip_fill(look);
}
