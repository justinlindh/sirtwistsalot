/* What there is besides solving, and the patterns. */
#include "pages.h"

#include <string.h>

/* Play */

#define TILE_W ((PAGE_W - 2 * GAP) / 3)
#define TILE_H ((PAGE_H - 2 * GAP) / 3)
#define PLAY_CUBE 210

static struct {
    lv_obj_t *patterns, *how_many, *puppet, *yourself;
    CubeView cube;
} play;

/* A name with what there is to say about it, at this place of three by three. */
static lv_obj_t *tile(lv_obj_t *root, int32_t x, int32_t y, ScreenAct act, const char *name, const char *text,
                      lv_obj_t **more) {
    lv_obj_t *obj = button(root, x * (TILE_W + GAP), y * (TILE_H + GAP), TILE_W, TILE_H, PLAIN, act);
    lv_obj_t *lines = column(obj, 0, 0, TILE_W - 32, 5);
    lv_obj_align(lines, LV_ALIGN_LEFT_MID, 14, 0);
    words(lines, 0, 0, TILE_W - 32, WIDE_24, name);
    lv_obj_t *second = label(lines, 0, 0, TILE_W - 32, TEXT_SMALL, MUTED, text);
    if (more) *more = second;
    return obj;
}

lv_obj_t *play_make(void) {
    lv_obj_t *root = page();
    /* Four tiles large. */
    lv_obj_t *famous = button(root, 0, 0, 2 * TILE_W + GAP, 2 * TILE_H + GAP, PLAIN, SCREEN_ACT_OPEN_FAMOUS);
    lv_obj_t *lines = column(famous, 0, 0, TILE_W, 8);
    lv_obj_align(lines, LV_ALIGN_LEFT_MID, 18, 0);
    words(lines, 0, 0, TILE_W, WIDE_28, "Famous solves");
    label(lines, 0, 0, TILE_W - 10, TEXT_21, MUTED, "Records to watch turn for turn, and to beat");
    cube_view_make(&play.cube, famous, 2 * TILE_W + GAP - PLAY_CUBE - 6, (2 * TILE_H + GAP - PLAY_CUBE) / 2, PLAY_CUBE);
    tile(root, 2, 0, SCREEN_ACT_OPEN_RACE, "Race the machine", "At your own level", NULL);
    play.patterns = tile(root, 0, 2, SCREEN_ACT_OPEN_PATTERNS, "Patterns", "", &play.how_many);
    tile(root, 2, 1, SCREEN_ACT_OPEN_DUEL, "Duel", "Two people, one scramble", NULL);
    tile(root, 1, 2, SCREEN_ACT_OPEN_YOURSELF, "Watch yourself", "", &play.yourself);
    tile(root, 2, 2, SCREEN_ACT_OPEN_PUPPET, "Puppet", "", &play.puppet);
    return root;
}

void play_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    cube_view_fill(&play.cube, look);
    char text[24] = "";
    if (look->patterns.count > 0) lv_snprintf(text, sizeof text, "%u to pick from", look->patterns.count);
    set_text(play.how_many, text);
    char last[32] = "Needs a smart cube";
    if (look->has_yourself) lv_snprintf(last, sizeof last, "Your %s", str(look->yourself_time));
    set_text(play.yourself, last);
    set_text(play.puppet, look->has_hand ? "It copies your hands" : "Needs a smart cube");
}

/* Patterns */

#define LANES 4
#define PATTERN_W ((PAGE_W - (LANES - 1) * GAP) / LANES)
#define PATTERN_H 116
#define GRID_Y 44
#define PICTURE 52

static lv_obj_t *pattern_make(lv_obj_t *parent) {
    lv_obj_t *obj = button(parent, 0, 0, PATTERN_W, PATTERN_H, PLAIN, SCREEN_ACT_PATTERN);
    lv_obj_align(stickers_make(obj, PICTURE), LV_ALIGN_TOP_MID, 0, 6);
    lv_obj_t *name = words(obj, 0, 0, PATTERN_W - 12, TEXT_SMALL, "");
    lv_obj_set_style_text_align(name, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_set_style_text_line_space(name, -3, 0);
    return obj;
}

static void pattern_fill(lv_obj_t *item, const ScreenRow *row, uint16_t index, const ScreenLook *look) {
    lv_obj_t *picture = lv_obj_get_child(item, 0), *name = lv_obj_get_child(item, 1);
    set_entry(item, look->patterns.revision, index);
    set_shown(picture, row && row->has_picture);
    if (row && row->has_picture) stickers_show(picture, row->picture);
    set_text(name, row ? str(row->name) : "");
    /* In the middle of the room below the picture. */
    lv_obj_update_layout(name);
    int32_t top = PICTURE + 6, room = PATTERN_H - 4 - top;
    lv_obj_align(name, LV_ALIGN_TOP_MID, 0, top + (room - lv_obj_get_height(name)) / 2);
    set_enabled(item, look->can_start && !look->asking);
}

static Shelf patterns = {.list = SCREEN_LIST_PATTERNS, .lanes = LANES, .w = PATTERN_W, .h = PATTERN_H,
                         .make = pattern_make, .fill = pattern_fill};

lv_obj_t *patterns_make(void) {
    lv_obj_t *root = page();
    label(root, 0, 0, 0, WIDE_28, INK, "Patterns");
    shelf_make(&patterns, root, 0, GRID_Y, PAGE_W, PAGE_H - GRID_Y);
    return root;
}

void patterns_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    shelf_fill(&patterns, look->patterns, look);
}
