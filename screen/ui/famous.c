/* The library of famous solves, and what the machine has shown of it. */
#include "pages.h"

#include <string.h>

/* The library */

#define WAYS 5
#define SMALL_GAP 6
#define WAY_Y 0
#define SHELF_Y 110
#define SHELF_H (PAGE_H - SHELF_Y)
#define NARROW 146
#define ITEM_X 7
/* Inside the edges of an item. */
#define INNER(w) ((w) - 2 * ITEM_X - 4)
#define WIDE (2 * NARROW + GAP)
#define SOLVE_X 318
#define SOLVE_W (PAGE_W - SOLVE_X)
#define ACT_W ((SOLVE_W - 2 * GAP) / 3)
#define ACT_Y (PAGE_H - TOUCH)
#define CUBE 108
#define CODE 150

static struct {
    lv_obj_t *ways[WAYS], *surprise;
    lv_obj_t *empty;
    lv_obj_t *solve, *who, *place, *time, *turns, *sign, *by, *watch, *later, *beat, *slow;
    CubeView cube;
    lv_obj_t *notice, *adding, *code;
    uint8_t shown[sizeof((ScreenLook *)0)->address];
} famous;

static lv_obj_t *dot(lv_obj_t *parent) {
    lv_obj_t *obj = box(parent, 0, 0, 10, 10);
    paint(obj, ACCENT, LV_RADIUS_CIRCLE);
    return obj;
}

/* Muted text has to stay readable on the light ground of the chosen one. */
static void set_quiet(lv_obj_t *label, bool chosen) { set_color(label, chosen ? BASE : MUTED); }

static lv_obj_t *line(lv_obj_t *parent, int32_t w) {
    lv_obj_t *obj = box(parent, 0, 0, w, LV_SIZE_CONTENT);
    lv_obj_set_flex_flow(obj, LV_FLEX_FLOW_ROW);
    lv_obj_set_flex_align(obj, LV_FLEX_ALIGN_START, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER);
    lv_obj_set_style_pad_column(obj, 5, 0);
    return obj;
}

static lv_obj_t *item(lv_obj_t *parent, int32_t w, ScreenAct act) {
    lv_obj_t *obj = button(parent, 0, 0, w, TOUCH, PLAIN, act);
    lv_obj_align(column(obj, 0, 0, INNER(w), 1), LV_ALIGN_LEFT_MID, ITEM_X, 0);
    return obj;
}

static lv_obj_t *group_make(lv_obj_t *parent) {
    lv_obj_t *obj = item(parent, NARROW, SCREEN_ACT_GROUP), *lines = lv_obj_get_child(obj, 0);
    lv_label_set_long_mode(words(lines, 0, 0, INNER(NARROW), TEXT_SMALL, ""), LV_LABEL_LONG_MODE_DOTS);
    lv_obj_t *second = line(lines, INNER(NARROW));
    words(second, 0, 0, 0, TEXT_SMALL, "");
    dot(second);
    return obj;
}

/* As many lines as there are, up to `most`. */
static void cut_after(lv_obj_t *label, const char *text, int32_t width, int most) {
    lv_point_t size;
    const lv_font_t *font = lv_obj_get_style_text_font(label, LV_PART_MAIN);
    int32_t space = lv_obj_get_style_text_line_space(label, LV_PART_MAIN);
    lv_text_get_size(&size, text, font, 0, space, width, LV_TEXT_FLAG_NONE);
    int32_t room = most * lv_font_get_line_height(font) + (most - 1) * space;
    lv_obj_set_height(label, LV_MIN(size.y, room));
    set_text(label, text);
}

static void group_fill(lv_obj_t *obj, const ScreenRow *row, uint16_t index, const ScreenLook *look) {
    lv_obj_t *lines = lv_obj_get_child(obj, 0), *name = lv_obj_get_child(lines, 0), *second = lv_obj_get_child(lines, 1);
    bool chosen = index == look->groups.chosen, year = look->way == 3;
    set_entry(obj, look->groups.revision, index);
    set_font(name, year ? WIDE_24 : TEXT_SMALL);
    cut_after(name, row ? str(row->name) : "", INNER(NARROW), year ? 1 : 2);
    set_text(lv_obj_get_child(second, 0), row ? str(row->note) : "");
    set_quiet(lv_obj_get_child(second, 0), chosen);
    set_shown(lv_obj_get_child(second, 1), row && row->is_new);
    set_marked(obj, chosen);
}

static lv_obj_t *solve_make(lv_obj_t *parent, int32_t w) {
    lv_obj_t *obj = item(parent, w, SCREEN_ACT_FAMOUS_SOLVE), *lines = lv_obj_get_child(obj, 0);
    lv_obj_t *first = line(lines, INNER(w));
    words(first, 0, 0, 0, WIDE_24, "");
    /* Pushes the rest to the right. */
    lv_obj_set_flex_grow(box(first, 0, 0, 0, 1), 1);
    icon(first, 0, 0, 16, ICON_SHOWS);
    dot(first);
    words(first, 0, 0, 0, TEXT_SMALL, "");
    lv_label_set_long_mode(words(lines, 0, 0, INNER(w), TEXT_SMALL, ""), LV_LABEL_LONG_MODE_DOTS);
    words(lines, 0, 0, 0, TEXT_SMALL, "");
    return obj;
}

static void solve_fill(lv_obj_t *obj, const ScreenRow *row, uint16_t index, const ScreenLook *look) {
    lv_obj_t *lines = lv_obj_get_child(obj, 0), *first = lv_obj_get_child(lines, 0);
    lv_obj_t *name = lv_obj_get_child(lines, 1), *tag = lv_obj_get_child(lines, 2);
    /* The one after the last solve leads to something else. */
    bool extra = index >= look->solves.count, adds = extra && look->way == 4, tagged = row && row->tag[0];
    bool beside = look->adding || look->telling, chosen = extra ? beside : !beside && index == look->solves.chosen;
    set_act(obj, adds ? SCREEN_ACT_ADD_SOLVE : extra ? SCREEN_ACT_NOTICE : SCREEN_ACT_FAMOUS_SOLVE);
    set_entry(obj, look->solves.revision, index);
    set_shown(first, !extra);
    set_text(lv_obj_get_child(first, 0), row ? str(row->time) : "");
    set_shown(lv_obj_get_child(first, 2), row && row->plays);
    set_color(lv_obj_get_child(first, 2), chosen ? BASE : ACCENT);
    set_shown(lv_obj_get_child(first, 3), row && row->is_new);
    lv_obj_t *year = lv_obj_get_child(first, 4);
    set_text(year, row ? str(row->note) : "");
    set_quiet(year, chosen);
    /* Beside a long time there is no room for it. The chosen solve shows it as well. */
    lv_obj_set_hidden(year, false);
    lv_obj_update_layout(first);
    lv_obj_set_hidden(year, lv_obj_get_x2(year) > lv_obj_get_width(first));
    cut_after(name, adds ? "+ Add one" : extra ? "Where the results are from" : row ? str(row->name) : "", lv_obj_get_width(lines),
              extra ? 3 : tagged ? 1 : 2);
    set_text(tag, row ? str(row->tag) : "");
    set_shown(tag, tagged);
    set_color(tag, row && row->is_first ? (chosen ? ACCENT_DARK : ACCENT) : chosen ? BASE : MUTED);
    set_marked(obj, chosen);
}

static lv_obj_t *narrow_make(lv_obj_t *parent) { return solve_make(parent, NARROW); }
static lv_obj_t *wide_make(lv_obj_t *parent) { return solve_make(parent, WIDE); }

static Shelf groups = {.list = SCREEN_LIST_GROUPS, .lanes = 1, .w = NARROW, .h = TOUCH, .make = group_make, .fill = group_fill};
/* Beside the groups, or alone. */
static Shelf narrow = {.list = SCREEN_LIST_SOLVES, .lanes = 1, .w = NARROW, .h = TOUCH, .make = narrow_make, .fill = solve_fill};
static Shelf wide = {.list = SCREEN_LIST_SOLVES, .lanes = 1, .w = WIDE, .h = TOUCH, .make = wide_make, .fill = solve_fill};

lv_obj_t *famous_make(void) {
    static const char *const NAMES[WAYS] = {"Records", "Players", "Competitions", "Years", "Yours"};
    static const int32_t WIDTHS[WAYS] = {TOUCH, TOUCH, PAGE_W - 5 * TOUCH - 5 * SMALL_GAP, TOUCH, TOUCH};
    static const Font SIZES[] = {TEXT_21, TEXT_SMALL};
    lv_obj_t *root = page();
    int32_t x = 0;
    for (int i = 0; i < WAYS; i++) {
        famous.ways[i] = text_button(root, x, WAY_Y, WIDTHS[i], TOUCH, PLAIN, SCREEN_ACT_WAY, TEXT_21, "");
        fit_text(lv_obj_get_child(famous.ways[i], 0), NAMES[i], WIDTHS[i] - 8, 40, ARRAY(SIZES));
        set_entry(famous.ways[i], 0, (uint16_t)i);
        x += WIDTHS[i] + SMALL_GAP;
    }
    lv_obj_t *widest = lv_obj_get_child(famous.ways[2], 0);
    lv_obj_update_layout(widest);
    if (lv_obj_get_width(widest) > WIDTHS[2] - 6) set_text(widest, "Events");
    famous.surprise = button(root, x, WAY_Y, TOUCH, TOUCH, PLAIN, SCREEN_ACT_SURPRISE);
    lv_obj_set_style_border_color(famous.surprise, ACCENT, 0);
    lv_obj_set_style_text_color(famous.surprise, ACCENT, 0);
    lv_obj_t *text = words(famous.surprise, 0, 0, TOUCH - 8, TEXT_21, "Surprise me");
    lv_obj_set_style_text_align(text, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_center(text);

    shelf_make(&groups, root, 0, SHELF_Y, NARROW, SHELF_H);
    shelf_make(&narrow, root, NARROW + GAP, SHELF_Y, NARROW, SHELF_H);
    shelf_make(&wide, root, 0, SHELF_Y, WIDE, SHELF_H);
    wide.tail = label(wide.area, 0, 0, WIDE, TEXT_SMALL, MUTED, "");

    famous.solve = box(root, SOLVE_X, SHELF_Y, SOLVE_W, SHELF_H);
    famous.who = label(famous.solve, 0, 0, SOLVE_W, WIDE_24, INK, "");
    lv_label_set_long_mode(famous.who, LV_LABEL_LONG_MODE_DOTS);
    lv_obj_set_height(famous.who, 34);
    famous.place = label(famous.solve, 0, 34, SOLVE_W, TEXT_SMALL, MUTED, "");
    lv_label_set_long_mode(famous.place, LV_LABEL_LONG_MODE_DOTS);
    famous.time = label(famous.solve, 0, 0, 0, WIDE_44, INK, "");
    famous.turns = label(famous.solve, 0, 0, SOLVE_W - CUBE - 4, TEXT_SMALL, INK, "");
    lv_obj_t *last = line(famous.solve, SOLVE_W);
    lv_obj_set_pos(last, 0, 168);
    lv_obj_set_style_pad_column(last, 8, 0);
    famous.sign = label(last, 0, 0, 0, TEXT_SMALL, ACCENT, "");
    famous.by = label(last, 0, 0, 0, TEXT_SMALL, MUTED, "");
    cube_view_make(&famous.cube, famous.solve, SOLVE_W - CUBE + 8, 56, CUBE);
    famous.watch = text_button(famous.solve, 0, ACT_Y - SHELF_Y, ACT_W, TOUCH, MAIN, SCREEN_ACT_WATCH, TEXT_21, "Watch it");
    famous.later = button(famous.solve, 0, ACT_Y - SHELF_Y, ACT_W, TOUCH, PLAIN, SCREEN_ACT_WATCH);
    text = words(famous.later, 0, 0, ACT_W - 12, TEXT_SMALL, "Turns not here yet");
    lv_obj_set_style_text_align(text, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_center(text);
    set_enabled(famous.later, false);
    famous.beat = text_button(famous.solve, ACT_W + GAP, ACT_Y - SHELF_Y, ACT_W, TOUCH, PLAIN, SCREEN_ACT_BEAT, TEXT_21, "Beat it");
    famous.slow = button(famous.solve, 2 * (ACT_W + GAP), ACT_Y - SHELF_Y, ACT_W, TOUCH, PLAIN, SCREEN_ACT_SLOW);
    text = words(famous.slow, 0, 0, ACT_W - 12, TEXT_21, "Slow motion");
    lv_obj_set_style_text_align(text, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_center(text);
    famous.empty = label(root, SOLVE_X, SHELF_Y, SOLVE_W, TEXT_21, MUTED,
                         "Nothing of your own yet. A solve with a smart cube comes here by itself.");

    famous.notice = label(root, SOLVE_X, SHELF_Y, SOLVE_W, TEXT_21, INK, "");

    famous.adding = box(root, SOLVE_X, SHELF_Y, SOLVE_W, SHELF_H);
    lv_obj_t *how = column(famous.adding, 0, 0, SOLVE_W, 6);
    label(how, 0, 0, SOLVE_W, WIDE_24, INK, "Add one on your phone");
    label(how, 0, 0, SOLVE_W, TEXT_SMALL, MUTED, "Scan this, then paste a scramble and the turns.");
    lv_obj_t *paper = box(famous.adding, 0, SHELF_H - CODE - 20, CODE + 20, CODE + 20);
    paint(paper, lv_color_white(), 10);
    famous.code = lv_qrcode_create(paper);
    lv_qrcode_set_size(famous.code, CODE);
    lv_qrcode_set_dark_color(famous.code, lv_color_black());
    lv_qrcode_set_light_color(famous.code, lv_color_white());
    lv_obj_center(famous.code);
    return root;
}

static void code_fill(const ScreenLook *look) {
    if (!look->address[0] || strcmp(str(look->address), str(famous.shown)) == 0) return;
    memcpy(famous.shown, look->address, sizeof famous.shown);
    char text[sizeof famous.shown + 16];
    lv_snprintf(text, sizeof text, "%s/#/famous", str(look->address));
    set_shown(famous.code, lv_qrcode_update(famous.code, text, (uint32_t)strlen(text)) == LV_RESULT_OK);
}

void famous_fill(const ScreenLook *look, bool lit) {
    static const Font WHO[] = {WIDE_28, WIDE_24, TEXT_26, TEXT_21};
    static const Font TIME[] = {WIDE_44, WIDE_36, WIDE_28};
    (void)lit;
    for (int i = 0; i < WAYS; i++) {
        set_marked(famous.ways[i], i == look->way);
        set_enabled(famous.ways[i], !look->asking);
    }
    bool grouped = look->way >= 1 && look->way <= 3, yours = look->way == 4;
    set_shown(groups.area, grouped);
    set_shown(narrow.area, grouped);
    set_shown(wide.area, !grouped);
    wide.extra = yours;
    narrow.extra = look->solves.count > 0;
    set_text(wide.tail, yours ? "" : str(look->notice));
    if (grouped) {
        shelf_fill(&groups, look->groups, look);
        shelf_fill(&narrow, look->solves, look);
    } else {
        shelf_fill(&wide, look->solves, look);
    }

    bool beside = look->adding || look->telling;
    set_shown(famous.solve, look->has_solve && !beside);
    set_shown(famous.empty, !look->has_solve && !beside && yours && look->solves.is_known);
    set_shown(famous.adding, look->adding);
    set_shown(famous.notice, look->telling);
    set_text(famous.notice, str(look->notice));
    if (look->adding) code_fill(look);
    if (!look->has_solve || beside) return;
    fit_text(famous.who, str(look->solve_who), SOLVE_W, 34, ARRAY(WHO));
    cut_after(famous.place, str(look->solve_place), SOLVE_W, 2);
    lv_obj_update_layout(famous.place);
    int32_t y = lv_obj_get_y2(famous.place);
    fit_text(famous.time, str(look->solve_time), SOLVE_W - CUBE - 4, 50, ARRAY(TIME));
    lv_obj_set_y(famous.time, LV_MAX(y + 2, 66));
    lv_obj_update_layout(famous.time);
    set_text(famous.turns, str(look->solve_turns));
    lv_obj_set_y(famous.turns, lv_obj_get_y2(famous.time));
    set_text(famous.sign, str(look->solve_sign));
    set_text(famous.by, str(look->solve_by));
    /* Whoever worked out the turns has to be named, so a record is left out if there isn't room for both. */
    lv_obj_set_hidden(famous.sign, false);
    lv_obj_update_layout(famous.by);
    lv_obj_set_hidden(famous.sign, !look->solve_sign[0] || (look->solve_by[0] && lv_obj_get_x2(famous.by) > SOLVE_W));
    cube_view_fill(&famous.cube, look);
    set_shown(famous.cube.canvas, look->has_cube);
    bool ready = look->can_start && !look->asking && look->solve_has_scramble, can = ready && look->solve_has_turns;
    set_shown(famous.watch, look->solve_has_turns);
    set_shown(famous.later, !look->solve_has_turns);
    set_enabled(famous.watch, can);
    set_enabled(famous.slow, can);
    set_enabled(famous.beat, ready);
}

/* What was shown */

#define ACTS 4
#define SHOWN_W ((PAGE_W - (ACTS - 1) * GAP) / ACTS)
#define SHOWN_CUBE 270
#define SHOWN_TEXT (PAGE_W - SHOWN_CUBE + 10)

static struct {
    lv_obj_t *lines, *who, *time, *text, *by, *beat, *again, *other;
    CubeView cube;
} shown;

lv_obj_t *shown_make(void) {
    lv_obj_t *root = page();
    shown.lines = column(root, 0, 0, SHOWN_TEXT, 6);
    shown.who = label(shown.lines, 0, 0, SHOWN_TEXT, WIDE_28, INK, "");
    shown.time = label(shown.lines, 0, 0, 0, WIDE_84, INK, "");
    shown.text = label(shown.lines, 0, 0, SHOWN_TEXT, TEXT_21, MUTED, "");
    shown.by = label(shown.lines, 0, 0, SHOWN_TEXT, TEXT_SMALL, MUTED, "");
    cube_view_make(&shown.cube, root, PAGE_W - SHOWN_CUBE + 16, 12, SHOWN_CUBE);
    shown.beat = text_button(root, 0, ACT_Y, SHOWN_W, TOUCH, MAIN, SCREEN_ACT_BEAT, WIDE_24, "Beat it");
    shown.again = text_button(root, SHOWN_W + GAP, ACT_Y, SHOWN_W, TOUCH, PLAIN, SCREEN_ACT_REPEAT, TEXT_21, "Again");
    shown.other = button(root, 2 * (SHOWN_W + GAP), ACT_Y, SHOWN_W, TOUCH, PLAIN, SCREEN_ACT_OTHER);
    lv_obj_t *text = words(shown.other, 0, 0, SHOWN_W - 16, TEXT_21, "");
    lv_obj_set_style_text_align(text, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_center(text);
    text_button(root, 3 * (SHOWN_W + GAP), ACT_Y, SHOWN_W, TOUCH, PLAIN, SCREEN_ACT_OPEN_FAMOUS, TEXT_21, "All solves");
    return root;
}

void shown_fill(const ScreenLook *look, bool lit) {
    static const Font WHO[] = {WIDE_36, WIDE_28, WIDE_24};
    static const Font TIME[] = {WIDE_84, WIDE_58, WIDE_44};
    (void)lit;
    fit_text(shown.who, str(look->solve_who), SHOWN_TEXT, 46, ARRAY(WHO));
    fit_text(shown.time, str(look->solve_time), SHOWN_TEXT, 100, ARRAY(TIME));
    set_text(shown.text, str(look->left_text));
    set_text(shown.by, str(look->solve_by));
    set_shown(shown.by, look->solve_by[0]);
    lv_obj_update_layout(shown.lines);
    lv_obj_set_y(shown.lines, LV_MAX((ACT_Y - lv_obj_get_height(shown.lines)) / 2, 0));
    cube_view_fill(&shown.cube, look);
    bool ready = look->can_start && !look->asking && look->has_solve;
    set_enabled(shown.beat, ready);
    set_enabled(shown.again, ready);
    set_text(lv_obj_get_child(shown.other, 0), str(look->other));
    set_enabled(shown.other, ready && look->has_other);
}
