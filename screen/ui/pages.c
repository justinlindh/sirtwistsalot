#include "pages.h"

#include <string.h>

#define MARGIN 16

lv_obj_t *whole_page(void) { return box(lv_screen_active(), 0, 0, UI_WIDTH, UI_HEIGHT); }

lv_obj_t *page(void) { return box(lv_screen_active(), PAGE_X, PAGE_Y, PAGE_W, PAGE_H); }

/* The heading and the text below it, with a bar in the ring's color at their side. */
typedef struct {
    lv_obj_t *column, *title, *detail;
} Status;

static Status status_make(lv_obj_t *root, int32_t y, int32_t w, Font detail) {
    Status s;
    s.column = column(root, MARGIN, y, w, 10);
    lv_obj_set_style_border_width(s.column, 10, 0);
    lv_obj_set_style_border_side(s.column, LV_BORDER_SIDE_LEFT, 0);
    lv_obj_set_style_pad_left(s.column, 20, 0);
    lv_obj_set_style_pad_ver(s.column, 2, 0);
    s.title = label(s.column, 0, 0, w - 30, WIDE_44, INK, "");
    s.detail = label(s.column, 0, 0, w - 30, detail, MUTED, "");
    return s;
}

/* Nothing to do but wait */

/* `title` and `detail` may be NULL, or get the labels. */
static lv_obj_t *splash(const char *text, const char *more, lv_obj_t **title, lv_obj_t **detail) {
    lv_obj_t *root = whole_page();
    logo(root, 140, 84, true);
    lv_obj_t *words = column(root, 60, 244, UI_WIDTH - 120, 12);
    lv_obj_set_style_text_align(words, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_t *first = label(words, 0, 0, UI_WIDTH - 120, WIDE_36, INK, text);
    lv_obj_t *second = label(words, 0, 0, UI_WIDTH - 120, TEXT_30, MUTED, more);
    if (title) *title = first;
    if (detail) *detail = second;
    return root;
}

static lv_obj_t *silent_make(void) {
    return splash("No answer from the machine",
                  "Start may still work. This page goes away by itself once the machine answers.", NULL, NULL);
}

/* The start and the end of the machine */

#define TILES 6
#define TILE 92
#define TILE_EDGE 3
#define TILE_ROOM (TILE - 2 * TILE_EDGE)
#define TILE_STEP ((UI_WIDTH - 2 * MARGIN) / TILES)
/* The middle of the tile under way grows and shrinks between these. */
#define SMALL 22
#define LARGE 58
#define BREATH_MS 1600
/* How fast it gets anywhere, in pixels per second. */
#define SPEED 240

/* A side of the cube that gets its colors one by one. The name plate is where it is on Home. */
static struct {
    lv_obj_t *row, *tiles[TILES], *middles[TILES], *marks[TILES], *names[TILES], *seconds[TILES];
    ScreenStep steps[TILES];
    int32_t sizes[TILES];
    uint64_t moved;
    Status status;
    lv_obj_t *end, *title, *text;
} startup;

static const uint32_t TILE_COLORS[TILES] = {0xf7d02c, 0xc8202f, 0x2458c5, 0x1f9d55, 0xff8a1f, 0xf4f2ec};

static lv_obj_t *startup_make(void) {
    static const char *const NAMES[TILES] = {"Power", "Raspberry Pi", "Memory card", "Program", "Motors", "Cameras"};
    lv_obj_t *root = whole_page();
    startup.row = box(root, 0, 0, UI_WIDTH, UI_HEIGHT);
    logo(startup.row, MARGIN, 14, false);
    for (int i = 0; i < TILES; i++) {
        lv_obj_t *place = box(startup.row, MARGIN + i * TILE_STEP, 92, TILE_STEP, 210);
        lv_obj_t *tile = box(place, (TILE_STEP - TILE) / 2, 0, TILE, TILE);
        lv_obj_set_style_radius(tile, 14, 0);
        lv_obj_set_style_border_width(tile, TILE_EDGE, 0);
        lv_obj_set_style_border_color(tile, LINE, 0);
        lv_obj_set_style_bg_color(tile, BASE, 0);
        lv_obj_set_style_bg_opa(tile, LV_OPA_COVER, 0);
        startup.middles[i] = box(tile, 0, 0, 0, 0);
        lv_obj_set_style_radius(startup.middles[i], 11, 0);
        lv_obj_set_style_bg_color(startup.middles[i], tone(TILE_COLORS[i]), 0);
        lv_obj_set_style_bg_opa(startup.middles[i], LV_OPA_COVER, 0);
        lv_obj_center(startup.middles[i]);
        startup.marks[i] = label(tile, 0, 0, 0, WIDE_58, TROUBLE, "!");
        lv_obj_center(startup.marks[i]);
        startup.tiles[i] = tile;
        startup.names[i] = label(place, 0, TILE + 12, TILE_STEP, TEXT_21, OFF, NAMES[i]);
        startup.seconds[i] = label(place, 0, TILE + 70, TILE_STEP, TEXT_21, MUTED, "");
        lv_obj_set_style_text_align(startup.names[i], LV_TEXT_ALIGN_CENTER, 0);
        lv_obj_set_style_text_align(startup.seconds[i], LV_TEXT_ALIGN_CENTER, 0);
    }
    startup.status = status_make(startup.row, 306, UI_WIDTH - 2 * MARGIN, TEXT_30);

    startup.end = splash("", "", &startup.title, &startup.text);
    lv_obj_set_parent(startup.end, root);
    return root;
}

static void startup_fill(const ScreenLook *look, bool lit) {
    static const Font TITLE[] = {WIDE_44, WIDE_36, WIDE_28, WIDE_24};
    (void)lit;
    set_shown(startup.row, look->start_has_steps);
    set_shown(startup.end, !look->start_has_steps);
    if (!look->start_has_steps) {
        set_text(startup.title, str(look->start_title));
        set_text(startup.text, str(look->start_text));
        return;
    }
    for (int i = 0; i < TILES; i++) {
        ScreenStep step = look->start_steps[i];
        startup.steps[i] = step;
        bool begun = step != SCREEN_STEP_WAITING;
        lv_color_t edge = step == SCREEN_STEP_TROUBLE ? TROUBLE : begun ? tone(TILE_COLORS[i]) : LINE;
        lv_obj_set_style_border_color(startup.tiles[i], edge, 0);
        lv_obj_set_style_text_color(startup.names[i], begun ? INK : OFF, 0);
        set_shown(startup.marks[i], step == SCREEN_STEP_TROUBLE);
        char text[12] = "";
        if (look->start_seconds[i] > 0) lv_snprintf(text, sizeof text, "%u\xc2\xa0s", look->start_seconds[i]);
        set_text(startup.seconds[i], text);
    }
    lv_obj_set_style_border_color(startup.status.column, look->start_trouble ? TROUBLE : ACCENT, 0);
    fit_text(startup.status.title, str(look->start_title), UI_WIDTH - 2 * MARGIN - 30, 56, ARRAY(TITLE));
    set_text(startup.status.detail, str(look->start_text));
    set_shown(startup.status.detail, look->start_text[0]);
}

static void startup_move(uint64_t now) {
    uint64_t gone = now - startup.moved;
    int32_t most = (int32_t)LV_MIN(gone, 1000) * SPEED / 1000;
    /* Too short a time for a single pixel. */
    if (most == 0) return;
    startup.moved = now;
    int32_t swing = lv_trigo_sin((int16_t)(now % BREATH_MS * 360 / BREATH_MS));
    int32_t breath = SMALL + (LARGE - SMALL) * (swing + LV_TRIGO_SIN_MAX) / (2 * LV_TRIGO_SIN_MAX);
    for (int i = 0; i < TILES; i++) {
        ScreenStep step = startup.steps[i];
        int32_t goal = step == SCREEN_STEP_DONE ? TILE_ROOM : step == SCREEN_STEP_UNDER_WAY ? breath : 0;
        int32_t size = startup.sizes[i] + LV_CLAMP(-most, goal - startup.sizes[i], most);
        if (size == startup.sizes[i]) continue;
        startup.sizes[i] = size;
        lv_obj_set_size(startup.middles[i], size, size);
        /* Once it is full, nothing dark shows at the corners. */
        lv_obj_set_style_bg_color(startup.tiles[i], size == TILE_ROOM ? tone(TILE_COLORS[i]) : BASE, 0);
    }
}

/* How far a new program for the screen has come, or nothing. */
static void updating_fill(lv_obj_t *label, const ScreenLook *look) {
    char text[32];
    lv_snprintf(text, sizeof text, "Updating this screen, %u %%", look->updated_percent);
    set_text(label, look->updating ? text : "");
}

static lv_obj_t *mismatch_updating;

static lv_obj_t *mismatch_make(void) {
    lv_obj_t *root = splash("This screen needs an update",
                            "Its version differs from the machine's. Start and the web page still work.", NULL, NULL);
    mismatch_updating = label(root, 60, 400, UI_WIDTH - 120, TEXT_30, INK, "");
    lv_obj_set_style_text_align(mismatch_updating, LV_TEXT_ALIGN_CENTER, 0);
    return root;
}

static void mismatch_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    updating_fill(mismatch_updating, look);
}

/* Running */

#define RUN_X 20
#define RUN_W (UI_WIDTH - 2 * RUN_X)
#define RUN_LEFT 390
#define RUN_CUBE 330
#define STOP_W 220
#define STOP_Y 360

static struct {
    lv_obj_t *title, *stage, *time, *under, *turns, *aside, *skip, *track, *bar;
    CubeView cube;
} running;

static lv_obj_t *running_make(void) {
    lv_obj_t *root = whole_page();
    running.title = label(root, RUN_X, 18, RUN_LEFT, WIDE_28, INK, "");
    running.stage = label(root, RUN_X, 0, RUN_LEFT, TEXT_21, MUTED, "");
    running.time = label(root, RUN_X, 0, 0, WIDE_84, INK, "");
    running.under = label(root, RUN_X, 0, RUN_LEFT, TEXT_21, MUTED, "");
    cube_view_make(&running.cube, root, UI_WIDTH - RUN_X - RUN_CUBE - 16, 2, RUN_CUBE);
    /* Its sides turn. */
    running.cube.scale = 0.93f;
    running.track = box(root, RUN_X, 338, RUN_W, 8);
    paint(running.track, PRESSED, 4);
    lv_obj_set_style_clip_corner(running.track, true, 0);
    running.bar = box(running.track, 0, 0, 0, 8);
    paint(running.bar, ACCENT, 0);
    running.turns = label(root, RUN_X, STOP_Y + 36, 0, TEXT_21, MUTED, "");
    running.aside = label(root, RUN_X + 180, STOP_Y + 26, RUN_W - 180 - STOP_W - 20, TEXT_SMALL, MUTED,
                            "Not an emergency stop.\nThe lid cuts the power.");
    lv_obj_set_style_text_align(running.aside, LV_TEXT_ALIGN_RIGHT, 0);
    running.skip = text_button(root, RUN_X + RUN_W - STOP_W - 20 - 200, STOP_Y, 200, TOUCH, PLAIN, SCREEN_ACT_SKIP, TEXT_21,
                               "Skip, my turn");
    text_button(root, RUN_X + RUN_W - STOP_W, STOP_Y, STOP_W, TOUCH, DANGER, SCREEN_ACT_STOP, WIDE_36, "STOP");
    return root;
}

static void running_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    static const Font TITLE[] = {WIDE_28, WIDE_24, TEXT_21};
    static const Font TIME[] = {WIDE_84, WIDE_58, WIDE_44};
    /* What it's about counts more than what it does for it. */
    fit_text(running.title, str(look->detail), RUN_LEFT, 74, ARRAY(TITLE));
    set_text(running.stage, str(look->title));
    static const Font WORD[] = {WIDE_160, WIDE_112, WIDE_84};
    if (look->big_word[0]) {
        fit_text(running.time, str(look->big_word), RUN_LEFT, 180, ARRAY(WORD));
    } else {
        fit_text(running.time, look->has_time ? str(look->time) : "", RUN_LEFT + 20, 110, ARRAY(TIME));
    }
    lv_obj_update_layout(running.title);
    int32_t y = lv_obj_get_y2(running.title);
    lv_obj_set_y(running.stage, y);
    lv_obj_update_layout(running.stage);
    lv_obj_set_y(running.time, LV_MAX(y + 34, lv_obj_get_y2(running.stage) + 6));
    lv_obj_update_layout(running.time);
    set_text(running.under, str(look->under));
    /* Right above the bar, if the word is tall. */
    lv_obj_set_y(running.under, LV_MIN(lv_obj_get_y2(running.time) + 4, 330 - lv_obj_get_height(running.under)));
    cube_view_fill(&running.cube, look);

    /* There isn't room for both. */
    set_shown(running.skip, look->can_skip);
    set_shown(running.aside, !look->can_skip);
    bool counted = look->steps > 0;
    char text[24];
    lv_snprintf(text, sizeof text, "%u of %u turns", look->steps_done, look->steps);
    set_text(running.turns, counted ? text : "");
    set_shown(running.track, counted);
    if (counted) lv_obj_set_width(running.bar, RUN_W * look->steps_done / look->steps);
}

const Page pages[PAGES] = {
    [SCREEN_PAGE_STARTUP] = {startup_make, startup_fill, startup_move},
    [SCREEN_PAGE_SILENT] = {silent_make, NULL, NULL},
    [SCREEN_PAGE_MISMATCH] = {mismatch_make, mismatch_fill, NULL},
    [SCREEN_PAGE_HOME] = {home_make, home_fill, NULL},
    [SCREEN_PAGE_RUNNING] = {running_make, running_fill, NULL},
    [SCREEN_PAGE_SETTINGS] = {settings_make, settings_fill, NULL},
    [SCREEN_PAGE_WIFI] = {wifi_make, wifi_fill, NULL},
    [SCREEN_PAGE_PART] = {part_make, part_fill, NULL},
    [SCREEN_PAGE_PRACTICE] = {practice_make, practice_fill, NULL},
    [SCREEN_PAGE_PICK] = {pick_make, pick_fill, NULL},
    [SCREEN_PAGE_TIMER] = {timer_make, timer_fill, NULL},
    [SCREEN_PAGE_TIMES] = {times_make, times_fill, NULL},
    [SCREEN_PAGE_PLAY] = {play_make, play_fill, NULL},
    [SCREEN_PAGE_PATTERNS] = {patterns_make, patterns_fill, NULL},
    [SCREEN_PAGE_FAMOUS] = {famous_make, famous_fill, NULL},
    [SCREEN_PAGE_SHOWN] = {shown_make, shown_fill, NULL},
    [SCREEN_PAGE_BEAT] = {beat_make, timer_fill, NULL},
    [SCREEN_PAGE_RACE] = {race_make, race_fill, NULL},
    [SCREEN_PAGE_PUPPET] = {puppet_make, puppet_fill, NULL},
    [SCREEN_PAGE_YOURSELF] = {yourself_make, yourself_fill, NULL},
    [SCREEN_PAGE_DUEL] = {duel_make, duel_fill, NULL},
    [SCREEN_PAGE_IDLE] = {idle_make, idle_fill, idle_move},
};
