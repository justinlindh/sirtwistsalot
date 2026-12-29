/* Cubes that the machine leaves to a person: cases to practice, and solving only a part. */
#include "pages.h"

/* What is left, with the cube as the person holds it. All of it is clear of the lever's handle. */

#define CUBE 172
#define TEXT_W 440
#define ROW_1 (PAGE_H - 2 * TOUCH - GAP)
#define ROW_2 (PAGE_H - TOUCH)

typedef struct {
    lv_obj_t *lines, *title, *text;
    CubeView cube;
} Left;

static void left_make(Left *l, lv_obj_t *root) {
    l->lines = column(root, 0, 0, TEXT_W, 6);
    l->title = label(l->lines, 0, 0, TEXT_W, WIDE_28, INK, "");
    l->text = label(l->lines, 0, 0, TEXT_W, TEXT_21, MUTED, "");
    /* The picture is empty at its edges, so that much of it may be outside of the page. */
    cube_view_make(&l->cube, root, PAGE_W - CUBE + 16, 20, CUBE);
}

static void left_fill(Left *l, const ScreenLook *look) {
    static const Font TITLE[] = {WIDE_28, WIDE_24};
    if (look->left_is_time) {
        set_font(l->title, WIDE_58);
        set_text(l->title, str(look->left_title));
    } else {
        fit_text(l->title, str(look->left_title), TEXT_W, 40, ARRAY(TITLE));
    }
    set_text(l->text, str(look->left_text));
    lv_obj_update_layout(l->lines);
    lv_obj_set_y(l->lines, LV_MAX((ROW_1 - lv_obj_get_height(l->lines)) / 2, HANDLE_BOTTOM + 2));
    cube_view_fill(&l->cube, look);
}

/* Solve part of it */

#define STOPS 6
#define STOP_W ((PAGE_W - 2 * GAP) / 3)

static struct {
    Left left;
    lv_obj_t *stops[STOPS];
} part;

lv_obj_t *part_make(void) {
    static const char *const NAMES[STOPS] = {"Cross", "One pair", "Two pairs", "Three pairs", "F2L", "OLL"};
    lv_obj_t *root = page();
    left_make(&part.left, root);
    for (int i = 0; i < STOPS; i++) {
        part.stops[i] = text_button(root, i % 3 * (STOP_W + GAP), i < 3 ? ROW_1 : ROW_2, STOP_W, TOUCH, PLAIN,
                                    SCREEN_ACT_STAGE, TEXT_21, NAMES[i]);
        set_entry(part.stops[i], 0, (uint16_t)i);
    }
    return root;
}

void part_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    left_fill(&part.left, look);
    for (int i = 0; i < STOPS; i++) set_enabled(part.stops[i], look->can_start && !look->asking);
}

/* Practice */

#define SETS 5
#define SET_W ((PAGE_W - (SETS - 1) * GAP) / SETS)
#define NEXT_W 312
#define SIDE_W ((PAGE_W - NEXT_W - 2 * GAP) / 2)

static const struct {
    const char *name, *about, *next;
    /* So many side by side, or 0 without cases. */
    int lanes;
} SET[SETS] = {
    {"PLL", "21 cases", "Next PLL", 6},     {"OLL", "57 cases", "Next OLL", 2}, {"F2L", "41 cases", "Next F2L", 3},
    {"Cross", "All mixed", "Next cross", 0}, {"Last layer", "Two steps", "Next one", 0},
};

static struct {
    Left left;
    lv_obj_t *sets[SETS], *abouts[SETS], *next, *which, *pick;
} practice;

lv_obj_t *practice_make(void) {
    lv_obj_t *root = page();
    left_make(&practice.left, root);
    for (int i = 0; i < SETS; i++) {
        lv_obj_t *obj = button(root, i * (SET_W + GAP), ROW_1, SET_W, TOUCH, PLAIN, SCREEN_ACT_SET);
        lv_obj_t *lines = column(obj, 0, 0, SET_W - 4, 2);
        lv_obj_center(lines);
        lv_obj_set_style_text_align(lines, LV_TEXT_ALIGN_CENTER, 0);
        words(lines, 0, 0, SET_W - 4, TEXT_21, SET[i].name);
        practice.abouts[i] = words(lines, 0, 0, SET_W - 4, TEXT_SMALL, "");
        practice.sets[i] = obj;
        set_entry(obj, 0, (uint16_t)i);
    }
    practice.next = text_button(root, 0, ROW_2, NEXT_W, TOUCH, MAIN, SCREEN_ACT_NEXT_CASE, WIDE_28, "");
    practice.which = text_button(root, NEXT_W + GAP, ROW_2, SIDE_W, TOUCH, PLAIN, SCREEN_ACT_WHICH, TEXT_21, "Which case?");
    practice.pick = text_button(root, NEXT_W + SIDE_W + 2 * GAP, ROW_2, SIDE_W, TOUCH, PLAIN, SCREEN_ACT_OPEN_PICK,
                                TEXT_21, "Pick cases");
    return root;
}

void practice_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    left_fill(&practice.left, look);
    for (int i = 0; i < SETS; i++) {
        bool now = i == look->set;
        char text[16];
        lv_snprintf(text, sizeof text, "%u picked", look->picked);
        set_text(practice.abouts[i], now && look->picked > 0 ? text : SET[i].about);
        set_marked(practice.sets[i], now);
        set_enabled(practice.sets[i], !look->asking);
    }
    set_text(lv_obj_get_child(practice.next, 0), SET[look->set].next);
    set_enabled(practice.next, look->can_start && !look->asking);
    set_enabled(practice.which, look->can_tell);
    set_enabled(practice.pick, SET[look->set].lanes > 0);
}

/* Picking cases */

/* Single cases need the room, so that a third row shows that there are more. */
#define CASES_Y 68
#define GROUPS_Y 86
#define CLEAR_W STOP_W

static lv_obj_t *case_make(lv_obj_t *parent, int32_t w) {
    lv_obj_t *obj = button(parent, 0, 0, w, TOUCH, PLAIN, SCREEN_ACT_CASE);
    lv_obj_t *lines = column(obj, 0, 0, w - 16, 2);
    lv_obj_center(lines);
    lv_obj_set_style_text_align(lines, LV_TEXT_ALIGN_CENTER, 0);
    words(lines, 0, 0, w - 16, TEXT_21, "");
    words(lines, 0, 0, w - 16, TEXT_SMALL, "");
    return obj;
}

static void case_fill(lv_obj_t *item, const ScreenRow *row, uint16_t index, const ScreenLook *look) {
    lv_obj_t *lines = lv_obj_get_child(item, 0), *note = lv_obj_get_child(lines, 1);
    set_entry(item, look->cases.revision, index);
    set_text(lv_obj_get_child(lines, 0), row ? str(row->name) : "");
    set_text(note, row ? str(row->note) : "");
    set_shown(note, row && row->note[0]);
    set_marked(item, row && row->picked);
    lv_color_t edge = row && row->partly ? ACCENT : EDGE;
    if (!lv_color_eq(lv_obj_get_style_border_color(item, LV_PART_MAIN), edge) && !(row && row->picked)) {
        lv_obj_set_style_border_color(item, edge, 0);
    }
}

#define LANE_W(n) ((PAGE_W - ((n) - 1) * GAP) / (n))
static lv_obj_t *six_make(lv_obj_t *parent) { return case_make(parent, LANE_W(6)); }
static lv_obj_t *two_make(lv_obj_t *parent) { return case_make(parent, LANE_W(2)); }
static lv_obj_t *three_make(lv_obj_t *parent) { return case_make(parent, LANE_W(3)); }

/* One for each number of lanes. Only one shows. */
static Shelf grids[] = {
    {.list = SCREEN_LIST_CASES, .lanes = 6, .w = LANE_W(6), .h = TOUCH, .make = six_make, .fill = case_fill},
    {.list = SCREEN_LIST_CASES, .lanes = 2, .w = LANE_W(2), .h = TOUCH, .make = two_make, .fill = case_fill},
    {.list = SCREEN_LIST_CASES, .lanes = 3, .w = LANE_W(3), .h = TOUCH, .make = three_make, .fill = case_fill},
};
#define GRIDS ((int)(sizeof grids / sizeof *grids))

static struct {
    lv_obj_t *title, *about, *next, *clear;
} pick;

lv_obj_t *pick_make(void) {
    lv_obj_t *root = page();
    pick.title = label(root, 0, 0, HANDLE_X - 4, WIDE_28, INK, "");
    pick.about = label(root, 0, 0, 0, TEXT_21, MUTED, "");
    for (int i = 0; i < GRIDS; i++) {
        int32_t y = grids[i].lanes == 6 ? CASES_Y : GROUPS_Y;
        shelf_make(&grids[i], root, 0, y, PAGE_W, ROW_2 - GAP - y);
    }
    pick.next = text_button(root, 0, ROW_2, PAGE_W - CLEAR_W - GAP, TOUCH, MAIN, SCREEN_ACT_NEXT_CASE, WIDE_28, "");
    pick.clear = text_button(root, PAGE_W - CLEAR_W, ROW_2, CLEAR_W, TOUCH, PLAIN, SCREEN_ACT_CLEAR_CASES, TEXT_21, "Clear");
    return root;
}

void pick_fill(const ScreenLook *look, bool lit) {
    static const Font TITLE[] = {WIDE_28, WIDE_24, TEXT_21};
    (void)lit;
    const char *name = SET[look->set].name;
    int lanes = SET[look->set].lanes;
    char text[40];
    if (look->picked > 0) {
        lv_snprintf(text, sizeof text, "%s: %u picked", name, look->picked);
    } else {
        lv_snprintf(text, sizeof text, lanes > 0 ? "%s: all of them" : "%s", name);
    }
    fit_text(pick.title, text, HANDLE_X - 4, 40, ARRAY(TITLE));
    set_text(pick.about, lanes == 0   ? "This kind has no cases to pick."
                         : lanes == 6 ? "Tap the ones you want."
                                      : "Tap the groups you want. Single cases are on the web page.");
    lv_obj_set_y(pick.about, lanes == 6 ? 34 : HANDLE_BOTTOM + 2);
    for (int i = 0; i < GRIDS; i++) {
        bool now = grids[i].lanes == lanes;
        set_shown(grids[i].area, now);
        if (now) shelf_fill(&grids[i], look->cases, look);
    }
    set_text(lv_obj_get_child(pick.next, 0), SET[look->set].next);
    set_enabled(pick.next, look->can_start && !look->asking);
    set_enabled(pick.clear, look->picked > 0 && !look->asking);
}
