/* What an unused screen shows: the cube, turning slowly, with the time of day and the best times. */
#include "pages.h"

#include <stdlib.h>
#include <string.h>

#include "cube.h"

/* A new picture of the cube this often. */
#define FRAME_MS 33
/* Once round, and once up and down. */
#define TURN_MS 36000
#define TILT_MS 23000
/* Everything wanders by this many pixels, so that nothing burns into the panel. */
#define WANDER 14
#define WANDER_X_MS 420000
#define WANDER_Y_MS 290000

#define CUBE_X 34
#define CUBE_Y ((UI_HEIGHT - CUBE_SIZE) / 2 + 6)
#define SIDE_X 424
#define SIDE_W (UI_WIDTH - WANDER - SIDE_X)
#define SIDE_Y (72 + WANDER)
#define WHOSE_W 146
#define TIME_W (SIDE_W - WHOSE_W)

static struct {
    lv_obj_t *cube, *side, *clock, *best, *your_best, *trouble;
    lv_obj_t *lines[2];
    uint16_t *picture;
    CubeColors colors;
    bool has_side;
    uint64_t drawn;
} idle;

/* A best time, with whose it is. */
static lv_obj_t *best_line(int i, const char *whose) {
    lv_obj_t *line = box(idle.side, 0, 0, SIDE_W, 48);
    lv_obj_align(label(line, 0, 0, 0, TEXT_26, MUTED, whose), LV_ALIGN_LEFT_MID, 0, 0);
    lv_obj_t *time = label(line, 0, 0, 0, WIDE_36, INK, "");
    lv_obj_align(time, LV_ALIGN_LEFT_MID, WHOSE_W, 0);
    idle.lines[i] = line;
    return time;
}

lv_obj_t *idle_make(void) {
    lv_obj_t *root = whole_page();
    idle.cube = lv_canvas_create(root);
    idle.side = box(root, SIDE_X, SIDE_Y, SIDE_W, UI_HEIGHT - 2 * SIDE_Y + 12);
    lv_obj_set_flex_flow(idle.side, LV_FLEX_FLOW_COLUMN);
    lv_obj_set_flex_align(idle.side, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_START, LV_FLEX_ALIGN_START);
    idle.clock = label(idle.side, 0, 0, 0, WIDE_112, INK, "");
    idle.best = best_line(0, "Best");
    idle.your_best = best_line(1, "Your best");
    idle.trouble = label(idle.side, 0, 0, SIDE_W, TEXT_26, TROUBLE, "");
    idle.colors.ground = 0x1a1917;
    idle.colors.body = 0x0b0a09;
    idle.colors.scale = 1;
    return root;
}

void idle_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    bool best = look->has_best, yours = look->your_solves > 0;
    set_text(idle.clock, str(look->idle_clock));
    set_shown(idle.clock, look->idle_clock[0]);
    static const Font TIMES[] = {WIDE_36, WIDE_28, WIDE_24, TEXT_21};
    fit_text(idle.best, str(look->best), TIME_W, 48, ARRAY(TIMES));
    set_shown(idle.lines[0], best);
    fit_text(idle.your_best, str(look->your_best), TIME_W, 48, ARRAY(TIMES));
    set_shown(idle.lines[1], yours);
    set_text(idle.trouble, str(look->idle_trouble));
    set_shown(idle.trouble, look->idle_trouble[0]);
    idle.has_side = look->idle_clock[0] || best || yours || look->idle_trouble[0];
    set_shown(idle.side, idle.has_side);
    for (int i = 0; i < 54; i++) idle.colors.stickers[i] = STICKERS[look->cube[i]];
}

/* From -1 to 1 and back. */
static float swing(uint64_t now, uint32_t period) {
    return (float)lv_trigo_sin((int16_t)(now % period * 360 / period)) / LV_TRIGO_SIN_MAX;
}

void idle_move(uint64_t now) {
    if (now - idle.drawn < FRAME_MS) return;
    idle.drawn = now;
    if (!idle.picture) {
        /* It stays, since the next time will come. Without enough memory the rest still shows. */
        idle.picture = ui_picture(CUBE_SIZE * CUBE_SIZE * sizeof *idle.picture);
        if (!idle.picture) return;
        lv_canvas_set_buffer(idle.cube, idle.picture, CUBE_SIZE, CUBE_SIZE, LV_COLOR_FORMAT_RGB565);
    }
    float turn = (float)(now % TURN_MS) * 6.2831853f / TURN_MS;
    float tilt = (CUBE_TILT_LOW + CUBE_TILT_HIGH) / 2 + (CUBE_TILT_HIGH - CUBE_TILT_LOW) / 2 * swing(now, TILT_MS);
    cube_draw(idle.picture, CUBE_SIZE, &idle.colors, turn, tilt, NULL);
    int32_t x = (int32_t)(WANDER * swing(now, WANDER_X_MS)), y = (int32_t)(WANDER * swing(now, WANDER_Y_MS));
    lv_obj_set_pos(idle.cube, (idle.has_side ? CUBE_X : (UI_WIDTH - CUBE_SIZE) / 2) + x, CUBE_Y + y);
    lv_obj_set_pos(idle.side, SIDE_X + x, SIDE_Y + y);
    lv_obj_invalidate(idle.cube);
}
