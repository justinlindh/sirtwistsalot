/* Home, and the settings behind it. */
#include "pages.h"

#include <string.h>

/* Home */

#define STATUS_W 296
#define STATUS_H 256
#define CUBE 244
#define GO_Y 272
#define GO_H 140
/* Once something was used, it has the last row, and everything above it is less tall. */
#define AGAIN_H 102
#define LOW_GO_H 114
#define LOW_GO_Y (PAGE_H - AGAIN_H - GAP - LOW_GO_H)
#define LOW_STATUS_H (LOW_GO_Y - GAP)
#define LOW_CUBE 176
#define NAME_W 420
#define GEAR_W 112

static struct {
    lv_obj_t *column, *title, *detail, *time, *gear, *why, *solve, *scramble, *part;
    lv_obj_t *again, *name, *note;
    CubeView cube, low_cube;
} home;

lv_obj_t *home_make(void) {
    lv_obj_t *root = page();
    home.column = column(root, 0, 0, STATUS_W, 6);
    lv_obj_set_style_border_width(home.column, 8, 0);
    lv_obj_set_style_border_side(home.column, LV_BORDER_SIDE_LEFT, 0);
    lv_obj_set_style_pad_left(home.column, 16, 0);
    home.title = label(home.column, 0, 0, STATUS_W - 24, WIDE_44, INK, "");
    home.detail = label(home.column, 0, 0, STATUS_W - 24, TEXT_21, MUTED, "");
    home.time = label(home.column, 0, 0, 0, WIDE_58, INK, "");
    lv_label_set_long_mode(home.time, LV_LABEL_LONG_MODE_CLIP);
    cube_view_make(&home.cube, root, STATUS_W, 6, CUBE);
    cube_view_make(&home.low_cube, root, STATUS_W + (CUBE - LOW_CUBE) / 2, 0, LOW_CUBE);

    int32_t gear = PAGE_W - GEAR_W;
    home.gear = button(root, gear, 0, GEAR_W, TOUCH, PLAIN, SCREEN_ACT_OPEN_SETTINGS);
    lv_obj_center(icon(home.gear, 0, 0, 44, ICON_SETTINGS));
    home.why = text_button(root, gear, 0, GEAR_W, TOUCH, PLAIN, SCREEN_ACT_OPEN_SETTINGS, TEXT_21, "See why");
    lv_obj_set_style_border_color(home.why, WARNING, 0);
    lv_obj_set_style_text_color(home.why, WARNING, 0);

    home.solve = text_button(root, 0, GO_Y, 272, GO_H, MAIN, SCREEN_ACT_SOLVE, WIDE_44, "Solve");
    home.scramble = text_button(root, 284, GO_Y, 180, GO_H, PLAIN, SCREEN_ACT_SCRAMBLE, TEXT_21, "Scramble");
    home.part = text_button(root, 476, GO_Y, 180, GO_H, PLAIN, SCREEN_ACT_OPEN_PART, TEXT_21, "Solve part of it");

    home.again = button(root, 0, PAGE_H - AGAIN_H, PAGE_W, AGAIN_H, PLAIN, SCREEN_ACT_AGAIN);
    lv_obj_t *lines = column(home.again, 0, 0, NAME_W, 2);
    lv_obj_align(lines, LV_ALIGN_LEFT_MID, 18, 0);
    label(lines, 0, 0, 0, TEXT_SMALL, ACCENT, "Again");
    home.name = words(lines, 0, 0, NAME_W, WIDE_24, "");
    home.note = label(home.again, 0, 0, PAGE_W - NAME_W - 48, TEXT_21, MUTED, "");
    lv_label_set_long_mode(home.note, LV_LABEL_LONG_MODE_DOTS);
    lv_obj_set_height(home.note, 27);
    lv_obj_set_style_text_align(home.note, LV_TEXT_ALIGN_RIGHT, 0);
    lv_obj_align(home.note, LV_ALIGN_RIGHT_MID, -18, 0);
    return root;
}

void home_fill(const ScreenLook *look, bool lit) {
    static const Font TITLE[] = {WIDE_44, WIDE_36, WIDE_28, WIDE_24};
    static const Font TIME[] = {WIDE_58, WIDE_44, WIDE_36, WIDE_28};
    /* Something needs a look, but the machine works. What blocks it says so by itself. */
    bool trouble = look->health_known && !look->is_healthy;
    bool blocked = look->mode == SCREEN_MODE_BLOCKED;
    lv_color_t side = trouble && !blocked ? WARNING : ring_color(look, lit);
    if (!lv_color_eq(lv_obj_get_style_border_color(home.column, LV_PART_MAIN), side)) {
        lv_obj_set_style_border_color(home.column, side, 0);
    }
    bool low = look->has_again;
    int32_t room = low ? LOW_STATUS_H : STATUS_H;
    lv_obj_set_style_max_height(home.column, room, 0);
    fit_text(home.title, str(look->title), STATUS_W - 24, low ? 86 : 112, ARRAY(TITLE));
    set_text(home.detail, trouble && !blocked ? str(look->health_words) : str(look->detail));
    set_shown(home.detail, lv_label_get_text(home.detail)[0]);
    bool timed = look->has_time && !blocked;
    if (timed) fit_text(home.time, str(look->time), STATUS_W - 24, 80, ARRAY(TIME));
    set_shown(home.time, timed);
    lv_obj_update_layout(home.column);
    if (lv_obj_get_y2(home.time) > room) set_shown(home.time, false);

    set_shown(home.cube.canvas, !low);
    set_shown(home.low_cube.canvas, low);
    cube_view_fill(low ? &home.low_cube : &home.cube, look);
    lv_obj_t *const GO[] = {home.solve, home.scramble, home.part};
    for (int i = 0; i < 3; i++) {
        lv_obj_set_y(GO[i], low ? LOW_GO_Y : GO_Y);
        lv_obj_set_height(GO[i], low ? LOW_GO_H : GO_H);
    }
    static const Font NAME[] = {WIDE_24, TEXT_26, TEXT_21};
    set_shown(home.again, low);
    fit_text(home.name, str(look->again_name), NAME_W, 34, ARRAY(NAME));
    set_text(home.note, str(look->again_note));
    set_enabled(home.again, look->can_start && !look->asking);
    set_shown(home.gear, !trouble);
    set_shown(home.why, trouble);
    set_enabled(home.solve, look->can_start && !look->asking);
    set_enabled(home.scramble, look->can_start && !look->asking);
}

/* Settings */

#define SPEED_W 156
#define LOW_Y 122
#define ROWS ((int)(sizeof((ScreenLook *)0)->health / sizeof(ScreenHealthRow)))
#define ROW_W 220
#define ROW_H 57
#define PAPER 206
#define CODE 178

static struct {
    lv_obj_t *dot, *words, *rest, *asking;
    lv_obj_t *dots[ROWS], *names[ROWS], *values[ROWS];
    lv_obj_t *with, *code, *lines, *address, *phone, *wifi, *without;
    uint8_t shown[sizeof((ScreenLook *)0)->own_code];
} settings;

static lv_obj_t *speed_make(lv_obj_t *parent) {
    lv_obj_t *obj = button(parent, 0, 0, SPEED_W, TOUCH, PLAIN, SCREEN_ACT_SPEED);
    lv_obj_t *lines = column(obj, 0, 0, SPEED_W - 16, 2);
    lv_obj_center(lines);
    lv_obj_set_style_text_align(lines, LV_TEXT_ALIGN_CENTER, 0);
    words(lines, 0, 0, SPEED_W - 16, TEXT_21, "");
    words(lines, 0, 0, SPEED_W - 16, TEXT_SMALL, "Speed now");
    return obj;
}

static void speed_fill(lv_obj_t *item, const ScreenRow *row, uint16_t index, const ScreenLook *look) {
    static const Font SIZES[] = {TEXT_21, TEXT_SMALL};
    lv_obj_t *lines = lv_obj_get_child(item, 0);
    bool now = index == look->speeds.chosen;
    set_entry(item, look->speeds.revision, index);
    fit_text(lv_obj_get_child(lines, 0), row ? str(row->name) : "", SPEED_W - 16, 56, ARRAY(SIZES));
    set_shown(lv_obj_get_child(lines, 1), now);
    set_marked(item, now);
    set_enabled(item, !look->asking && !now);
}

static Shelf speeds = {
    .list = SCREEN_LIST_SPEEDS, .sideways = true, .lanes = 1, .w = SPEED_W, .h = TOUCH, .make = speed_make, .fill = speed_fill};

static lv_obj_t *dot(lv_obj_t *parent, int32_t x, int32_t y, int32_t size) {
    lv_obj_t *obj = box(parent, x, y, size, size);
    paint(obj, LINE, LV_RADIUS_CIRCLE);
    return obj;
}

static void set_dot(lv_obj_t *obj, ScreenHealth state) {
    set_ground(obj, state == SCREEN_HEALTH_GOOD ? GOOD : state == SCREEN_HEALTH_BAD ? TROUBLE : LINE);
}

lv_obj_t *settings_make(void) {
    lv_obj_t *root = page();
    shelf_make(&speeds, root, 0, 0, PAGE_W, TOUCH);

    settings.asking = label(root, 0, LOW_Y, 400, TEXT_21, MUTED, "Loading");
    settings.rest = box(root, 0, LOW_Y - PAGE_Y, 2 * ROW_W, PAGE_H - LOW_Y + PAGE_Y);
    settings.dot = dot(settings.rest, 0, 9, 16);
    settings.words = label(settings.rest, 28, 0, 2 * ROW_W - 32, WIDE_28, INK, "");
    for (int i = 0; i < ROWS; i++) {
        lv_obj_t *row = box(settings.rest, i % 2 * ROW_W, 62 + i / 2 * ROW_H, ROW_W, ROW_H);
        settings.dots[i] = dot(row, 3, 7, 10);
        settings.names[i] = label(row, 28, 0, 0, TEXT_SMALL, MUTED, "");
        settings.values[i] = label(row, 28, 22, ROW_W - 32, TEXT_21, INK, "");
        lv_label_set_long_mode(settings.values[i], LV_LABEL_LONG_MODE_DOTS);
        lv_obj_set_height(settings.values[i], 27);
    }

    int32_t x = PAGE_W - PAPER, y = LOW_Y - PAGE_Y;
    settings.with = box(root, x, y, PAPER, PAGE_H - y);
    /* All of it leads to the page about the Wi-Fi. */
    lv_obj_set_clickable(settings.with, true);
    lv_obj_set_press_lock(settings.with, false);
    set_act(settings.with, SCREEN_ACT_OPEN_WIFI);
    /* Phones read dark on light best, with a light edge around it. */
    lv_obj_t *paper = box(settings.with, 0, 0, PAPER, PAPER);
    paint(paper, lv_color_white(), 10);
    settings.code = lv_qrcode_create(paper);
    lv_qrcode_set_size(settings.code, CODE);
    lv_qrcode_set_dark_color(settings.code, lv_color_black());
    lv_qrcode_set_light_color(settings.code, lv_color_white());
    lv_obj_center(settings.code);
    settings.lines = column(settings.with, 0, PAPER + 10, PAPER, 4);
    settings.address = label(settings.lines, 0, 0, PAPER, TEXT_21, INK, "");
    settings.phone = label(settings.lines, 0, 0, PAPER, TEXT_SMALL, MUTED, "The rest, on your phone");
    settings.wifi = label(settings.lines, 0, 0, PAPER, TEXT_SMALL, ACCENT, "");
    lv_label_set_long_mode(settings.wifi, LV_LABEL_LONG_MODE_DOTS);
    lv_obj_set_height(settings.wifi, lv_font_get_line_height(lv_obj_get_style_text_font(settings.wifi, LV_PART_MAIN)));
    settings.without = label(root, x, y, PAPER, TEXT_21, MUTED, "The machine has no network address yet.");
    return root;
}

void settings_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    shelf_fill(&speeds, look->speeds, look);

    set_shown(settings.rest, look->health_known);
    set_shown(settings.asking, !look->health_known);
    set_dot(settings.dot, look->is_healthy ? SCREEN_HEALTH_GOOD : SCREEN_HEALTH_BAD);
    static const Font SIZES[] = {WIDE_28, WIDE_24, TEXT_21, TEXT_SMALL};
    fit_text(settings.words, str(look->health_words), 2 * ROW_W - 32, 56, SIZES, 3);
    for (int i = 0; i < ROWS; i++) {
        set_dot(settings.dots[i], look->health[i].state);
        set_text(settings.names[i], str(look->health[i].name));
        fit_text(settings.values[i], str(look->health[i].value), ROW_W - 32, 27, SIZES + 2, 2);
    }

    /* In its own network, that is what a phone has to join first. */
    static bool fits;
    bool open = look->own_net_open, known = open || look->address[0];
    const char *code = open ? str(look->own_code) : str(look->address);
    set_shown(settings.with, known);
    set_shown(settings.without, !known);
    if (known && strcmp(code, str(settings.shown)) != 0) {
        lv_snprintf((char *)settings.shown, sizeof settings.shown, "%s", code);
        uint32_t length = (uint32_t)strlen(str(settings.shown));
        set_shown(settings.code, lv_qrcode_update(settings.code, settings.shown, length) == LV_RESULT_OK);
        static const Font LINES[] = {TEXT_21, TEXT_SMALL};
        fit_text(settings.address, open ? str(look->own_net) : code, PAPER, 27, ARRAY(LINES));
        set_text(settings.phone, open ? "Join it with your phone" : "The rest, on your phone");
        fits = false;
    }
    char text[72] = "";
    if (look->has_wifi) lv_snprintf(text, sizeof text, open ? "Its own Wi-Fi  >" : "Wi-Fi: %s  >", str(look->wifi_title));
    if (!fits || strcmp(text, lv_label_get_text(settings.wifi)) != 0) {
        fits = true;
        set_text(settings.wifi, text);
        set_shown(settings.wifi, text[0]);
        /* Whatever is long needs all of the room. */
        set_shown(settings.phone, true);
        lv_obj_update_layout(settings.with);
        set_shown(settings.phone, lv_obj_get_y2(settings.lines) < lv_obj_get_height(settings.with));
    }
}
