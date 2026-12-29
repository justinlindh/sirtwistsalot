/* Watch yourself: a solve with a smart cube, which the machine repeats. Any cube inside will do. */
#include "pages.h"

#define MID_Y 96
#define MID_H BARS_H
#define TIME_W 250
#define CUBE MID_H
#define ACT_W ((PAGE_W - 2 * GAP) / 3)

static struct {
    lv_obj_t *words, *solve, *time, *about, *none, *watch[3];
    CubeView cube;
} yourself;

lv_obj_t *yourself_make(void) {
    static const ScreenAct ACTS[3] = {SCREEN_ACT_WATCH, SCREEN_ACT_SLOW, SCREEN_ACT_FAST};
    static const char *const NAMES[3] = {"Watch", "Slow motion", "Twice as fast"};
    lv_obj_t *root = page();
    label(root, 0, 0, 0, WIDE_28, INK, "Watch yourself");
    yourself.words = label(root, 0, 36, PAGE_W, TEXT_21, MUTED, "");

    yourself.solve = box(root, 0, MID_Y, PAGE_W, MID_H);
    lv_obj_t *left = column(yourself.solve, 0, 0, TIME_W, 2);
    lv_obj_align(left, LV_ALIGN_LEFT_MID, 0, 0);
    yourself.time = label(left, 0, 0, 0, WIDE_84, INK, "");
    yourself.about = label(left, 0, 0, TIME_W, TEXT_21, MUTED, "");

    yourself.none = box(root, 0, MID_Y, PAGE_W, MID_H);
    cube_view_make(&yourself.cube, yourself.none, 20, (MID_H - CUBE) / 2, CUBE);
    lv_obj_t *how = label(yourself.none, 0, 0, PAGE_W - CUBE - 60, TEXT_26, INK,
                          "Solve it once by hand. Then see your own solve from outside.");
    lv_obj_align(how, LV_ALIGN_LEFT_MID, CUBE + 60, 0);

    for (int i = 0; i < 3; i++) {
        yourself.watch[i] = text_button(root, i * (ACT_W + GAP), PAGE_H - TOUCH, ACT_W, TOUCH, i ? PLAIN : MAIN, ACTS[i],
                                        i ? TEXT_21 : WIDE_28, NAMES[i]);
    }
    return root;
}

void yourself_fill(const ScreenLook *look, bool lit) {
    static const Font TIME[] = {WIDE_84, WIDE_58, WIDE_44, WIDE_36};
    (void)lit;
    bool has = look->has_yourself;
    set_text(yourself.words, look->yourself_took[0] ? str(look->yourself_took)
                             : has ? "The machine repeats your solve, with your own pauses."
                                   : "Needs a smart cube. Turn one near the machine, and it connects by itself.");
    set_shown(yourself.solve, has);
    set_shown(yourself.none, !has);
    if (has) {
        fit_text(yourself.time, str(look->yourself_time), TIME_W, 100, ARRAY(TIME));
        set_text(yourself.about, str(look->yourself_words));
        bars_fill(look, yourself.solve, TIME_W + 20, PAGE_W - TIME_W - 20);
    } else {
        cube_view_fill(&yourself.cube, look);
    }
    for (int i = 0; i < 3; i++) set_enabled(yourself.watch[i], has && look->can_start && !look->asking);
}
