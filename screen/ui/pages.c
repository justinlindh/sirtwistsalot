#include "pages.h"

#include <string.h>

#include "ui.h"

#define ARRAY(a) (a), (int)(sizeof(a) / sizeof *(a))

/* With the lever open, its handle hangs over the top 60 pixels from 400 to 640 across. So pages keep their
 * names short of it, and begin below it. */
#define BODY_X (MARGIN + TOUCH + 28)
#define BODY_Y 72
#define BODY_W (UI_WIDTH - MARGIN - BODY_X)
#define BODY_H (UI_HEIGHT - BODY_Y)

static lv_obj_t *page(void) { return box(lv_screen_active(), 0, 0, UI_WIDTH, UI_HEIGHT); }

/* A page that a touch opened, with its name and the way back. */
static lv_obj_t *sub_page(const char *name) {
    lv_obj_t *root = page();
    text_button(root, MARGIN, MARGIN, TOUCH, TOUCH, PLAIN, SCREEN_ACT_BACK, TEXT_30, "Back");
    label(root, BODY_X, 20, 0, WIDE_26, INK, name);
    return root;
}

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

static void status_color(const Status *s, const ScreenLook *look, bool lit) {
    lv_color_t color = ring_color(look, lit);
    if (!lv_color_eq(lv_obj_get_style_border_color(s->column, LV_PART_MAIN), color)) {
        lv_obj_set_style_border_color(s->column, color, 0);
    }
}

/* Nothing to do but wait */

/* `title` and `detail` may be NULL, or get the labels. */
static lv_obj_t *splash(const char *text, const char *more, lv_obj_t **title, lv_obj_t **detail) {
    lv_obj_t *root = page();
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
    lv_obj_t *root = page();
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
        startup.marks[i] = label(tile, 0, 0, 0, WIDE_60, TROUBLE, "!");
        lv_obj_center(startup.marks[i]);
        startup.tiles[i] = tile;
        startup.names[i] = label(place, 0, TILE + 12, TILE_STEP, TEXT_24, OFF, NAMES[i]);
        startup.seconds[i] = label(place, 0, TILE + 70, TILE_STEP, TEXT_24, MUTED, "");
        lv_obj_set_style_text_align(startup.names[i], LV_TEXT_ALIGN_CENTER, 0);
        lv_obj_set_style_text_align(startup.seconds[i], LV_TEXT_ALIGN_CENTER, 0);
    }
    startup.status = status_make(startup.row, 306, UI_WIDTH - 2 * MARGIN, TEXT_30);

    startup.end = splash("", "", &startup.title, &startup.text);
    lv_obj_set_parent(startup.end, root);
    return root;
}

static void startup_fill(const ScreenLook *look, bool lit) {
    static const Font TITLE[] = {WIDE_44, WIDE_36, WIDE_30, WIDE_26};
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

/* Home */

#define STICKER 26

static struct {
    Status status;
    lv_obj_t *time, *net, *solve, *scramble, *mock, *updating;
    /* What the net shows, with colors from 0 to 5 and 6 for unknown. */
    uint8_t cube[54];
} home;

static void draw_net(lv_event_t *event) {
    static const uint32_t COLORS[] = {0xf4f2ec, 0xc8202f, 0x1f9d55, 0xf7d02c, 0xff8a1f, 0x2458c5, 0x4a4640};
    /* Where each face begins, in stickers. */
    static const uint8_t AT[6][2] = {{3, 0}, {6, 3}, {3, 3}, {3, 6}, {0, 3}, {9, 3}};
    lv_layer_t *layer = lv_event_get_layer(event);
    lv_area_t net;
    lv_obj_get_coords(lv_event_get_target_obj(event), &net);
    lv_draw_rect_dsc_t dsc;
    lv_draw_rect_dsc_init(&dsc);
    dsc.radius = 5;
    for (int i = 0; i < 54; i++) {
        dsc.bg_color = tone(COLORS[home.cube[i]]);
        lv_area_t a;
        a.x1 = net.x1 + (AT[i / 9][0] + i % 3) * STICKER + 1;
        a.y1 = net.y1 + (AT[i / 9][1] + i % 9 / 3) * STICKER + 1;
        a.x2 = a.x1 + STICKER - 3;
        a.y2 = a.y1 + STICKER - 3;
        lv_draw_rect(layer, &dsc, &a);
    }
}

#define HOME_W 432
#define HOME_H 262

static lv_obj_t *home_make(void) {
    lv_obj_t *root = page();
    logo(root, MARGIN, 14, false);
    home.mock = box(root, 672, 16, 112, 44);
    lv_obj_set_style_border_width(home.mock, 2, 0);
    lv_obj_set_style_border_color(home.mock, INK, 0);
    lv_obj_set_style_radius(home.mock, 6, 0);
    lv_obj_center(label(home.mock, 0, 0, 0, TEXT_24, INK, "MOCK"));

    home.status = status_make(root, 88, HOME_W, TEXT_26);
    lv_obj_set_style_max_height(home.status.column, HOME_H, 0);
    home.time = label(home.status.column, 0, 0, 0, WIDE_72, INK, "");
    lv_label_set_long_mode(home.time, LV_LABEL_LONG_MODE_CLIP);
    home.net = box(root, UI_WIDTH - MARGIN - 12 * STICKER, 92, 12 * STICKER, 9 * STICKER);
    lv_obj_add_event_cb(home.net, draw_net, LV_EVENT_DRAW_MAIN, NULL);
    memset(home.cube, 6, sizeof home.cube);
    home.updating = label(root, 460, 328, UI_WIDTH - MARGIN - 460, TEXT_24, MUTED, "");
    lv_obj_set_style_text_align(home.updating, LV_TEXT_ALIGN_RIGHT, 0);

    int32_t y = UI_HEIGHT - MARGIN - TOUCH;
    home.solve = text_button(root, MARGIN, y, 340, TOUCH, MAIN, SCREEN_ACT_SOLVE, WIDE_44, "Solve");
    home.scramble = text_button(root, 368, y, 236, TOUCH, PLAIN, SCREEN_ACT_SCRAMBLE, TEXT_30, "Scramble");
    text_button(root, 616, y, 168, TOUCH, PLAIN, SCREEN_ACT_OPEN_MORE, TEXT_30, "More");
    return root;
}

static void home_fill(const ScreenLook *look, bool lit) {
    static const Font TITLE[] = {WIDE_44, WIDE_36, WIDE_30};
    static const Font TIME[] = {WIDE_72, WIDE_60, WIDE_44, WIDE_36};
    status_color(&home.status, look, lit);
    fit_text(home.status.title, str(look->title), HOME_W - 30, 110, ARRAY(TITLE));
    set_text(home.status.detail, str(look->detail));
    set_shown(home.status.detail, look->detail[0]);
    /* What blocks the machine matters more than how long the last run took. */
    bool timed = look->has_time && look->mode != SCREEN_MODE_BLOCKED;
    if (timed) fit_text(home.time, str(look->time), HOME_W - 30, 100, ARRAY(TIME));
    set_shown(home.time, timed);
    lv_obj_update_layout(home.status.column);
    if (lv_obj_get_y2(home.time) > HOME_H) set_shown(home.time, false);

    uint8_t cube[54];
    for (int i = 0; i < 54; i++) cube[i] = look->has_cube ? look->cube[i] : 6;
    if (memcmp(cube, home.cube, sizeof cube) != 0) {
        memcpy(home.cube, cube, sizeof cube);
        lv_obj_invalidate(home.net);
    }
    set_shown(home.mock, look->mock);
    updating_fill(home.updating, look);
    set_enabled(home.solve, look->can_start && !look->asking);
    set_enabled(home.scramble, look->can_start && !look->asking);
}

/* Waiting for Start */

static struct {
    Status status;
    lv_obj_t *start, *seconds;
} waiting;

static lv_obj_t *waiting_make(void) {
    lv_obj_t *root = page();
    waiting.status = status_make(root, 96, 480, WIDE_36);
    /* The Start button, so that it is found by its look. */
    waiting.start = box(root, 536, 84, 232, 232);
    lv_obj_set_style_radius(waiting.start, LV_RADIUS_CIRCLE, 0);
    lv_obj_set_style_border_width(waiting.start, 18, 0);
    lv_obj_set_style_bg_color(waiting.start, BASE, 0);
    lv_obj_set_style_bg_opa(waiting.start, LV_OPA_COVER, 0);
    waiting.seconds = label(waiting.start, 0, 0, 180, WIDE_72, INK, "");
    lv_obj_set_style_text_align(waiting.seconds, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_align(waiting.seconds, LV_ALIGN_CENTER, 0, -8);
    lv_obj_align(label(waiting.start, 0, 0, 0, TEXT_24, MUTED, "seconds"), LV_ALIGN_CENTER, 0, 42);

    text_button(root, MARGIN, UI_HEIGHT - MARGIN - TOUCH, 340, TOUCH, PLAIN, SCREEN_ACT_CANCEL, TEXT_30, "Cancel");
    return root;
}

static void waiting_fill(const ScreenLook *look, bool lit) {
    static const Font TITLE[] = {WIDE_60, WIDE_44, WIDE_36};
    static const Font DETAIL[] = {WIDE_36, WIDE_26, TEXT_24};
    static const Font SECONDS[] = {WIDE_72, WIDE_44, TEXT_24};
    status_color(&waiting.status, look, lit);
    lv_obj_set_style_border_color(waiting.start, ring_color(look, lit), 0);
    fit_text(waiting.status.title, str(look->title), 450, 130, ARRAY(TITLE));
    fit_text(waiting.status.detail, str(look->detail), 450, 120, ARRAY(DETAIL));
    char text[12];
    lv_snprintf(text, sizeof text, "%lu", (unsigned long)look->waiting_s);
    fit_text(waiting.seconds, text, 180, 90, ARRAY(SECONDS));
}

/* Running */

static struct {
    Status status;
    lv_obj_t *time, *turns, *track, *bar;
} running;

static lv_obj_t *running_make(void) {
    lv_obj_t *root = page();
    int32_t w = UI_WIDTH - 2 * MARGIN;
    running.status = status_make(root, 68, w, TEXT_30);
    running.time = label(root, MARGIN, 166, w, WIDE_104, INK, "");
    running.turns = label(root, MARGIN, 276, w, TEXT_30, MUTED, "");
    lv_obj_set_style_text_align(running.turns, LV_TEXT_ALIGN_RIGHT, 0);
    running.track = box(root, MARGIN, 322, w, 14);
    lv_obj_set_style_radius(running.track, 7, 0);
    lv_obj_set_style_clip_corner(running.track, true, 0);
    lv_obj_set_style_bg_color(running.track, PRESSED, 0);
    lv_obj_set_style_bg_opa(running.track, LV_OPA_COVER, 0);
    running.bar = box(running.track, 0, 0, 0, 14);
    lv_obj_set_style_bg_color(running.bar, ACCENT, 0);
    lv_obj_set_style_bg_opa(running.bar, LV_OPA_COVER, 0);

    int32_t y = UI_HEIGHT - MARGIN - TOUCH;
    lv_obj_t *aside = label(root, MARGIN, y + 20, 440, TEXT_26, MUTED, "Not an emergency stop.\nThe lid cuts the power.");
    lv_obj_set_style_text_align(aside, LV_TEXT_ALIGN_RIGHT, 0);
    text_button(root, 484, y, 300, TOUCH, DANGER, SCREEN_ACT_STOP, WIDE_44, "STOP");
    return root;
}

static void running_fill(const ScreenLook *look, bool lit) {
    static const Font TITLE[] = {WIDE_44, WIDE_30, WIDE_26};
    static const Font TIME[] = {WIDE_104, WIDE_72};
    status_color(&running.status, look, lit);
    fit_text(running.status.title, str(look->title), UI_WIDTH - 2 * MARGIN - 30, 56, ARRAY(TITLE));
    set_text(running.status.detail, str(look->detail));
    fit_text(running.time, look->has_time ? str(look->time) : "", UI_WIDTH - 2 * MARGIN, 130, ARRAY(TIME));

    bool counted = look->steps > 0;
    char text[24];
    lv_snprintf(text, sizeof text, "%u of %u turns", look->steps_done, look->steps);
    set_text(running.turns, counted ? text : "");
    set_shown(running.track, counted);
    if (counted) lv_obj_set_width(running.bar, lv_obj_get_width(running.track) * look->steps_done / look->steps);
}

/* More */

static struct {
    lv_obj_t *patterns, *speed, *times;
} more;

static lv_obj_t *tile(lv_obj_t *root, int i, ScreenAct act, const char *name, const char *text) {
    int32_t w = (BODY_W - GAP) / 2, h = (BODY_H - MARGIN - GAP) / 2;
    lv_obj_t *obj = button(root, BODY_X + i % 2 * (w + GAP), BODY_Y + i / 2 * (h + GAP), w, h, PLAIN, act);
    lv_obj_t *words = column(obj, 15, 19, w - 40, 10);
    label(words, 0, 0, w - 40, WIDE_30, INK, name);
    return label(words, 0, 0, w - 40, TEXT_26, MUTED, text);
}

static lv_obj_t *more_make(void) {
    lv_obj_t *root = sub_page("More");
    more.patterns = tile(root, 0, SCREEN_ACT_OPEN_PATTERNS, "Patterns", "");
    more.speed = tile(root, 1, SCREEN_ACT_OPEN_SPEED, "Speed and tips", "");
    more.times = tile(root, 2, SCREEN_ACT_OPEN_TIMES, "Times", "");
    tile(root, 3, SCREEN_ACT_OPEN_CONNECT, "Connect", "The web page, on a phone or computer");
    return root;
}

static void more_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    char text[80];
    if (look->patterns.count > 0) {
        lv_snprintf(text, sizeof text, "%u to pick from", look->patterns.count);
    } else {
        lv_snprintf(text, sizeof text, "Loading");
    }
    set_text(more.patterns, text);
    const char *tips = look->tips == SCREEN_TIPS_CORNER ? "Corner tips" : "Claw tips";
    lv_snprintf(text, sizeof text, "%s%s%s", str(look->speed_name), look->speed_name[0] ? "\n" : "", tips);
    set_text(more.speed, text);
    lv_snprintf(text, sizeof text, "Best %s", str(look->best));
    set_text(more.times, text);
}

/* Lists */

typedef struct {
    ScreenList list;
    ScreenAct act;
    int32_t columns, width;
    lv_obj_t *area, *empty;
    ScreenListState drawn;
    /* The entry marked as the present one, or -1. */
    int32_t marked;
} Choices;

static void choices_make(Choices *c, lv_obj_t *root, int32_t x, int32_t y, int32_t w) {
    c->marked = -1;
    c->width = (w - (c->columns - 1) * GAP) / c->columns;
    c->area = box(root, x, y, w, UI_HEIGHT - y);
    lv_obj_set_scrollable(c->area, true);
    lv_obj_set_scroll_dir(c->area, LV_DIR_VER);
    lv_obj_set_flex_flow(c->area, LV_FLEX_FLOW_ROW_WRAP);
    lv_obj_set_style_pad_gap(c->area, GAP, 0);
    lv_obj_set_style_pad_bottom(c->area, MARGIN, 0);
    c->empty = label(root, x, y, w, TEXT_26, MUTED, "Loading");
}

static void choices_fill(Choices *c, ScreenListState now, int32_t marked, bool enabled) {
    if (now.count != c->drawn.count || now.revision != c->drawn.revision) {
        lv_obj_clean(c->area);
        lv_obj_scroll_to_y(c->area, 0, LV_ANIM_OFF);
        for (int i = 0; i < now.count; i++) {
            uint8_t name[33];
            screen_entry(c->list, (uint8_t)i, name, sizeof name);
            lv_obj_t *row = button(c->area, 0, 0, c->width, TOUCH, PLAIN, c->act);
            set_entry(row, now.revision, (uint8_t)i);
            static const Font SIZES[] = {TEXT_30, TEXT_26, TEXT_24};
            lv_obj_t *words = label(row, 0, 0, c->width - 40, TEXT_30, INK, "");
            lv_obj_remove_local_style_prop(words, LV_STYLE_TEXT_COLOR, 0);
            fit_text(words, str(name), c->width - 40, TOUCH - 20, ARRAY(SIZES));
            lv_obj_align(words, LV_ALIGN_LEFT_MID, 15, 0);
        }
        c->drawn = now;
        c->marked = -1;
    }
    set_shown(c->empty, now.count == 0);
    if (marked != c->marked) {
        c->marked = marked;
        if (marked >= 0 && marked < now.count) {
            lv_obj_update_layout(c->area);
            lv_obj_scroll_to_view(lv_obj_get_child(c->area, marked), LV_ANIM_OFF);
        }
    }
    for (int32_t i = 0; i < now.count; i++) {
        lv_obj_t *row = lv_obj_get_child(c->area, i);
        set_enabled(row, enabled);
        set_marked(row, i == marked);
    }
}

/* Patterns */

static Choices patterns = {.list = SCREEN_LIST_PATTERNS, .act = SCREEN_ACT_PATTERN, .columns = 2};
static lv_obj_t *patterns_why;

static lv_obj_t *patterns_make(void) {
    lv_obj_t *root = sub_page("Patterns");
    choices_make(&patterns, root, BODY_X, BODY_Y, BODY_W);
    patterns_why = label(root, MARGIN, MARGIN + TOUCH + 20, TOUCH + 12, TEXT_24, MUTED, "");
    return root;
}

static void patterns_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    choices_fill(&patterns, look->patterns, -1, look->can_start && !look->asking);
    set_text(patterns_why, look->mode == SCREEN_MODE_BLOCKED ? str(look->title) : "");
}

/* Speed and tips */

/* The end of a motor's shaft with one kind of tip, and the middle of a cube below it. */
typedef struct {
    int16_t x, y, w, h, radius;
    uint32_t color;
} Part;

static void tip_picture(lv_obj_t *parent, int32_t x, int32_t y, bool corner) {
    static const Part CLAW[] = {
        {28, 0, 40, 34, 4, 0xd6d1c6},   /* hub */
        {14, 30, 68, 62, 12, 0xf0561a}, /* tip */
        {30, 74, 36, 18, 3, 0x100f0e},  /* its opening */
        {32, 78, 32, 26, 4, 0xf4f2ec},  /* robot cap */
        {0, 102, 96, 30, 5, 0x5a554d},  /* cube */
    };
    static const Part CORNER[] = {
        {28, 0, 40, 34, 4, 0xd6d1c6},  /* hub */
        {14, 30, 68, 58, 4, 0xf5b800}, /* tip */
        {14, 80, 13, 26, 2, 0xf5b800}, /* its fingers */
        {69, 80, 13, 26, 2, 0xf5b800},
        {29, 96, 38, 36, 5, 0xf4f2ec}, /* center piece */
        {0, 96, 12, 36, 4, 0x5a554d},  /* the pieces beside it */
        {84, 96, 12, 36, 4, 0x5a554d},
    };
    lv_obj_t *picture = box(parent, x, y, 96, 132);
    const Part *parts = corner ? CORNER : CLAW;
    size_t n = corner ? sizeof CORNER / sizeof *CORNER : sizeof CLAW / sizeof *CLAW;
    for (const Part *p = parts; p < parts + n; p++) {
        lv_obj_t *part = box(picture, p->x, p->y, p->w, p->h);
        lv_obj_set_style_radius(part, p->radius, 0);
        lv_obj_set_style_bg_color(part, tone(p->color), 0);
        lv_obj_set_style_bg_opa(part, LV_OPA_COVER, 0);
    }
}

static const char *const TIP_NAMES[] = {"Claw tips", "Corner tips"};
static const char *const TIP_USES[] = {"for a cube with robot caps", "for ordinary cubes"};

static struct {
    Choices speeds;
    lv_obj_t *tips[2];
} speed = {.speeds = {.list = SCREEN_LIST_SPEEDS, .act = SCREEN_ACT_SPEED, .columns = 1}};

static lv_obj_t *speed_make(void) {
    lv_obj_t *root = sub_page("Speed and tips");
    int32_t y = 108, w = 300, tips_x = BODY_X + w + GAP, tips_w = BODY_W - w - GAP;
    label(root, BODY_X, BODY_Y, 0, TEXT_24, MUTED, "Speed");
    label(root, tips_x, BODY_Y, 0, TEXT_24, MUTED, "Fitted tips");
    choices_make(&speed.speeds, root, BODY_X, y, w);
    int32_t h = (UI_HEIGHT - MARGIN - y - GAP) / 2;
    for (int i = 0; i < 2; i++) {
        ScreenAct act = i ? SCREEN_ACT_FIT_CORNER : SCREEN_ACT_FIT_CLAW;
        speed.tips[i] = button(root, tips_x, y + i * (h + GAP), tips_w, h, PLAIN, act);
        tip_picture(speed.tips[i], 13, (h - 142) / 2, i);
        lv_obj_t *words = column(speed.tips[i], 125, 28, tips_w - 144, 6);
        label(words, 0, 0, tips_w - 144, TEXT_30, INK, TIP_NAMES[i]);
        label(words, 0, 0, tips_w - 144, TEXT_24, MUTED, TIP_USES[i]);
    }
    return root;
}

static void speed_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    choices_fill(&speed.speeds, look->speeds, look->speed, !look->asking);
    for (int i = 0; i < 2; i++) {
        bool fitted = (look->tips == SCREEN_TIPS_CORNER) == i;
        set_marked(speed.tips[i], fitted);
        set_enabled(speed.tips[i], !look->asking);
    }
}

/* Other tips? */

static struct {
    lv_obj_t *cards[2], *state[2], *confirm;
} tips;

static lv_obj_t *tips_make(void) {
    lv_obj_t *root = sub_page("Change tips");
    int32_t w = (BODY_W - GAP) / 2, h = 186;
    for (int i = 0; i < 2; i++) {
        tips.cards[i] = box(root, BODY_X + i * (w + GAP), BODY_Y, w, h);
        lv_obj_set_style_radius(tips.cards[i], 12, 0);
        tip_picture(tips.cards[i], 13, (h - 142) / 2, i);
        lv_obj_t *words = column(tips.cards[i], 125, 18, w - 144, 6);
        tips.state[i] = label(words, 0, 0, w - 144, TEXT_24, MUTED, "");
        label(words, 0, 0, w - 144, TEXT_30, INK, TIP_NAMES[i]);
        label(words, 0, 0, w - 144, TEXT_24, MUTED, TIP_USES[i]);
    }
    label(root, BODY_X, BODY_Y + h + 16, BODY_W, TEXT_26, INK,
          "Swap them on all six motors first. The wrong tips can break the cube.");
    int32_t y = UI_HEIGHT - MARGIN - TOUCH;
    tips.confirm = text_button(root, BODY_X, y, 400, TOUCH, MAIN, SCREEN_ACT_CONFIRM_TIPS, WIDE_30, "");
    text_button(root, BODY_X + 400 + GAP, y, BODY_W - 400 - GAP, TOUCH, PLAIN, SCREEN_ACT_BACK, TEXT_30, "Cancel");
    return root;
}

static void tips_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    for (int i = 0; i < 2; i++) {
        bool new = (look->asked_tips == SCREEN_TIPS_CORNER) == i;
        set_marked(tips.cards[i], new);
        set_text(tips.state[i], new ? "Put on" : "Take off");
    }
    set_text(lv_obj_get_child(tips.confirm, 0),
             look->asked_tips == SCREEN_TIPS_CORNER ? "Corner tips are on" : "Claw tips are on");
}

/* Times */

static struct {
    lv_obj_t *last, *best, *average, *solves;
} times;

static lv_obj_t *times_make(void) {
    lv_obj_t *root = sub_page("Times");
    static const char *const NAMES[] = {"Last", "Best", "Average of five", "Solves"};
    lv_obj_t **values[] = {&times.last, &times.best, &times.average, &times.solves};
    int32_t w = (BODY_W - GAP) / 2, h = (BODY_H - MARGIN - GAP) / 2;
    for (int i = 0; i < 4; i++) {
        lv_obj_t *cell = box(root, BODY_X + i % 2 * (w + GAP), BODY_Y + i / 2 * (h + GAP), w, h);
        lv_obj_set_style_border_width(cell, 2, 0);
        lv_obj_set_style_border_color(cell, LINE, 0);
        lv_obj_set_style_border_side(cell, LV_BORDER_SIDE_TOP, 0);
        label(cell, 0, 20, 0, TEXT_26, MUTED, NAMES[i]);
        *values[i] = label(cell, 0, 66, w, WIDE_60, INK, "");
    }
    return root;
}

static void times_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    static const Font SIZES[] = {WIDE_60, WIDE_44, WIDE_36, WIDE_26};
    int32_t w = (BODY_W - GAP) / 2 - 20;
    fit_text(times.last, str(look->time), w, 80, ARRAY(SIZES));
    fit_text(times.best, str(look->best), w, 80, ARRAY(SIZES));
    fit_text(times.average, str(look->average), w, 80, ARRAY(SIZES));
    char text[12];
    lv_snprintf(text, sizeof text, "%lu", (unsigned long)look->solves);
    fit_text(times.solves, text, w, 80, ARRAY(SIZES));
}

/* Connect */

#define CODE 320

static struct {
    lv_obj_t *code, *with, *address, *without;
    uint8_t shown[sizeof((ScreenLook *)0)->address];
} link;

static lv_obj_t *connect_make(void) {
    lv_obj_t *root = sub_page("Connect");
    link.with = box(root, BODY_X, BODY_Y, BODY_W, BODY_H);
    /* Phones read dark on light best, with a light edge around it. */
    lv_obj_t *paper = box(link.with, 0, 0, CODE + 40, CODE + 40);
    lv_obj_set_style_bg_color(paper, lv_color_white(), 0);
    lv_obj_set_style_bg_opa(paper, LV_OPA_COVER, 0);
    lv_obj_set_style_radius(paper, 12, 0);
    link.code = lv_qrcode_create(paper);
    lv_qrcode_set_size(link.code, CODE);
    lv_qrcode_set_dark_color(link.code, lv_color_black());
    lv_qrcode_set_light_color(link.code, lv_color_white());
    lv_obj_center(link.code);
    int32_t x = CODE + 40 + 20;
    lv_obj_t *words = column(link.with, x, 0, BODY_W - x, 14);
    label(words, 0, 0, BODY_W - x, TEXT_26, MUTED, "Scan this, or open");
    link.address = label(words, 0, 0, BODY_W - x, TEXT_30, INK, "");
    label(words, 0, 0, BODY_W - x, TEXT_26, MUTED, "for calibration, pictures and the rest.");
    link.without = label(root, BODY_X, BODY_Y, BODY_W, TEXT_30, MUTED, "The machine has no network address yet.");
    return root;
}

static void connect_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    bool known = look->address[0];
    if (known && strcmp(str(look->address), str(link.shown)) != 0) {
        memcpy(link.shown, look->address, sizeof link.shown);
        bool fits = lv_qrcode_update(link.code, link.shown, (uint32_t)strlen(str(link.shown))) == LV_RESULT_OK;
        set_shown(link.code, fits);
        static const Font SIZES[] = {TEXT_30, TEXT_26, TEXT_24};
        fit_text(link.address, str(link.shown), BODY_W - CODE - 60, 150, ARRAY(SIZES));
    }
    set_shown(link.with, known);
    set_shown(link.without, !known);
}

/* A refusal, over any page */

static struct {
    lv_obj_t *message, *fix;
} refusal;

lv_obj_t *notice_make(lv_obj_t *parent) {
    lv_obj_t *root = box(parent, 0, 0, UI_WIDTH, UI_HEIGHT);
    lv_obj_set_clickable(root, true); /* Keeps touches from the page below. */
    lv_obj_set_style_bg_color(root, BASE, 0);
    lv_obj_set_style_bg_opa(root, LV_OPA_COVER, 0);
    lv_obj_t *words = column(root, 60, 92, UI_WIDTH - 120, 16);
    lv_obj_set_style_border_width(words, 10, 0);
    lv_obj_set_style_border_side(words, LV_BORDER_SIDE_LEFT, 0);
    lv_obj_set_style_border_color(words, ACCENT, 0);
    lv_obj_set_style_pad_left(words, 24, 0);
    refusal.message = label(words, 0, 0, UI_WIDTH - 154, WIDE_36, INK, "");
    refusal.fix = label(words, 0, 0, UI_WIDTH - 154, TEXT_30, MUTED, "");
    text_button(root, 60, UI_HEIGHT - MARGIN - TOUCH, 340, TOUCH, MAIN, SCREEN_ACT_DISMISS, WIDE_36, "OK");
    return root;
}

void notice_fill(const ScreenLook *look) {
    static const Font SIZES[] = {WIDE_36, WIDE_30, WIDE_26};
    fit_text(refusal.message, str(look->notice_message), UI_WIDTH - 154, 140, ARRAY(SIZES));
    set_text(refusal.fix, str(look->notice_fix));
}

const Page pages[PAGES] = {
    [SCREEN_PAGE_STARTUP] = {startup_make, startup_fill, startup_move},
    [SCREEN_PAGE_SILENT] = {silent_make, NULL, NULL},
    [SCREEN_PAGE_MISMATCH] = {mismatch_make, mismatch_fill, NULL},
    [SCREEN_PAGE_HOME] = {home_make, home_fill, NULL},
    [SCREEN_PAGE_WAITING] = {waiting_make, waiting_fill, NULL},
    [SCREEN_PAGE_RUNNING] = {running_make, running_fill, NULL},
    [SCREEN_PAGE_MORE] = {more_make, more_fill, NULL},
    [SCREEN_PAGE_PATTERNS] = {patterns_make, patterns_fill, NULL},
    [SCREEN_PAGE_SPEED] = {speed_make, speed_fill, NULL},
    [SCREEN_PAGE_TIPS] = {tips_make, tips_fill, NULL},
    [SCREEN_PAGE_TIMES] = {times_make, times_fill, NULL},
    [SCREEN_PAGE_CONNECT] = {connect_make, connect_fill, NULL},
};
