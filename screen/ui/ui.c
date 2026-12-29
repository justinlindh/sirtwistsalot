#include "ui.h"

#include <string.h>

#include "pages.h"
#include "ui_state.h"

/* Half of a blink. */
#define BLINK_MS 500

static uint64_t time_now;
static lv_obj_t *roots[PAGES];
static ScreenLook look;
static ScreenPage shown;
/* Whether the pages show anything yet. */
static bool filled;

static lv_indev_t *finger;
static lv_point_t finger_at;
static bool finger_down;
/* The core didn't want the present touch, so the pages don't hear of it. */
static bool finger_ignored;
/* Whether each one is down, and whether that was for a clock in a duel. */
static bool down_now[UI_FINGERS], for_clock[UI_FINGERS];

uint64_t ui_now(void) { return time_now; }

static uint32_t tick(void) { return (uint32_t)time_now; }

static void read_finger(lv_indev_t *indev, lv_indev_data_t *data) {
    (void)indev;
    data->point = finger_at;
    data->state = finger_down && !finger_ignored ? LV_INDEV_STATE_PRESSED : LV_INDEV_STATE_RELEASED;
}

/* The page may be gone or covered, so the finger on it must not tap what is there now. */
static void drop_finger(void) {
    if (finger_down) finger_ignored = true;
    lv_indev_reset(finger, NULL);
}

static void draw(void) {
    static ScreenLook old;
    static bool was_lit;
    old = look;
    screen_look(time_now, &look);
    bool lit = time_now / BLINK_MS % 2 == 0;
    if (pages[look.page].move && look.light > 0) pages[look.page].move(time_now);
    if (filled && lit == was_lit && memcmp(&look, &old, sizeof look) == 0) return;
    if (look.page != old.page) drop_finger();
    filled = true;
    was_lit = lit;

    if (pages[look.page].fill) pages[look.page].fill(&look, lit);
    frame_fill(&look);
    if (look.page != shown) {
        lv_obj_set_hidden(roots[shown], true);
        lv_obj_set_hidden(roots[look.page], false);
        shown = look.page;
    }
}

void ui_start(uint64_t now, const char *version, uint16_t chip) {
    time_now = now;
    lv_tick_set_cb(tick);
    parts_start();
    screen_start(now, version, chip);

    lv_obj_t *screen = lv_screen_active();
    lv_obj_set_style_bg_color(screen, GROUND, 0);
    lv_obj_set_style_bg_opa(screen, LV_OPA_COVER, 0);
    lv_obj_set_scrollable(screen, false);
    for (int page = 0; page < PAGES; page++) {
        roots[page] = pages[page].make();
        lv_obj_set_hidden(roots[page], true);
    }
    frame_make(screen);

    finger = lv_indev_create();
    lv_indev_set_type(finger, LV_INDEV_TYPE_POINTER);
    lv_indev_set_read_cb(finger, read_finger);

    screen_look(now, &look);
    shown = look.page;
    lv_obj_set_hidden(roots[shown], false);
    draw();
}

void ui_run(uint64_t now) {
    time_now = now;
    screen_tick(now);
    draw();
    lv_timer_handler();
}

void ui_touch(uint64_t now, int which, bool down, int32_t x, int32_t y) {
    if (which < 0 || which >= UI_FINGERS) return;
    time_now = now;
    bool comes = down && !down_now[which], goes = !down && down_now[which];
    down_now[which] = down;
    if (comes) for_clock[which] = screen_press_half(now, (uint8_t)which, duel_half(x), duel_on_clock(x, y));
    if (for_clock[which]) {
        if (goes) screen_lift_half(now, (uint8_t)which);
        for_clock[which] = down;
        draw();
        return;
    }
    if (which != 0) return;
    if (down && !finger_down) finger_ignored = !screen_press(now);
    if (!down && finger_down) screen_lift(now);
    finger_down = down;
    finger_at.x = LV_CLAMP(0, x, UI_WIDTH - 1);
    finger_at.y = LV_CLAMP(0, y, UI_HEIGHT - 1);
    /* At once, since a quick tap can be over before LVGL looks by itself. */
    lv_indev_read(finger);
    draw();
}

void ui_touch_lost(uint64_t now) {
    time_now = now;
    screen_lose_finger();
    drop_finger();
    finger_down = false;
    memset(down_now, 0, sizeof down_now);
    memset(for_clock, 0, sizeof for_clock);
}

int ui_light(void) { return look.light; }
