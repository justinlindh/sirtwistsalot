/* A race against the machine. The cube comes out for it, so everything is clear of the lever's handle. */
#include "pages.h"

#define PAD_H 192
#define PAD_X 16
#define PAD_W (PAGE_W - 2 * PAD_X)
#define SIDE_W (PAD_W / 2)
#define ROW_1 (PAGE_H - 2 * TOUCH - GAP)
#define ROW_2 (PAGE_H - TOUCH)
#define LEVELS 4
#define LEVEL_W ((PAGE_W - LEVELS * GAP) / (LEVELS + 1))
#define MAIN_W 434
#define DOTS (int)(sizeof((ScreenLook *)0)->won / sizeof *((ScreenLook *)0)->won)

static struct {
    lv_obj_t *pad, *words, *you, *machine, *names[2], *last, *dots[DOTS], *text;
    lv_obj_t *levels[LEVELS], *times[LEVELS], *cubes, *how_many, *how;
    lv_obj_t *main, *quiet, *stop, *yours;
} race;

static void on_rest(lv_event_t *event) {
    (void)event;
    screen_act(ui_now(), SCREEN_ACT_REST, 0, 0);
}

static lv_obj_t *centered(lv_obj_t *obj) {
    lv_obj_set_style_text_align(obj, LV_TEXT_ALIGN_CENTER, 0);
    return obj;
}

/* Two lines in the middle of a button. */
static lv_obj_t *two_lines(lv_obj_t *button, int32_t w, Font first, const char *second, lv_obj_t **more) {
    lv_obj_t *lines = column(button, 0, 0, w, 2);
    lv_obj_center(lines);
    lv_obj_t *top = centered(words(lines, 0, 0, w, first, "")), *low = centered(words(lines, 0, 0, w, TEXT_SMALL, second));
    if (more) *more = low;
    return top;
}

lv_obj_t *race_make(void) {
    static const char *const NAMES[LEVELS] = {"Even", "Easy", "Hard", "Full speed"};
    lv_obj_t *root = page();
    race.pad = box(root, 0, 0, PAGE_W, PAD_H);
    paint(race.pad, RAISED, 10);
    lv_obj_set_style_text_color(race.pad, INK, 0);
    lv_obj_set_clickable(race.pad, true);
    lv_obj_add_event_cb(race.pad, on_rest, LV_EVENT_PRESSED, NULL);
    race.words = centered(words(race.pad, PAD_X, HANDLE_BOTTOM, PAD_W, TEXT_21, ""));
    for (int i = 0; i < 2; i++) {
        lv_obj_t *side = column(race.pad, PAD_X + i * SIDE_W, 0, SIDE_W, 0);
        lv_obj_align(side, LV_ALIGN_TOP_LEFT, PAD_X + i * SIDE_W, 82);
        lv_obj_set_flex_align(side, LV_FLEX_ALIGN_START, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER);
        race.names[i] = words(side, 0, 0, 0, TEXT_SMALL, i ? "The machine" : "You");
        lv_obj_t *time = words(side, 0, 0, 0, WIDE_58, "");
        if (i) race.machine = time;
        else race.you = time;
    }
    race.last = box(race.pad, PAD_X, PAD_H - 28, PAD_W, 26);
    lv_obj_set_flex_flow(race.last, LV_FLEX_FLOW_ROW);
    lv_obj_set_flex_align(race.last, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER);
    lv_obj_set_style_pad_column(race.last, 6, 0);
    for (int i = 0; i < DOTS; i++) {
        race.dots[i] = box(race.last, 0, 0, 12, 12);
        paint(race.dots[i], EDGE, LV_RADIUS_CIRCLE);
    }
    race.text = words(race.last, 0, 0, 0, TEXT_SMALL, "");

    for (int i = 0; i < LEVELS; i++) {
        race.levels[i] = button(root, i * (LEVEL_W + GAP), ROW_1, LEVEL_W, TOUCH, PLAIN, SCREEN_ACT_LEVEL);
        set_entry(race.levels[i], 0, (uint16_t)i);
        race.times[i] = two_lines(race.levels[i], LEVEL_W - 4, WIDE_24, NAMES[i], NULL);
    }
    race.cubes = button(root, LEVELS * (LEVEL_W + GAP), ROW_1, LEVEL_W, TOUCH, PLAIN, SCREEN_ACT_CUBES);
    race.how_many = two_lines(race.cubes, LEVEL_W - 4, TEXT_21, "", &race.how);

    race.main = text_button(root, 0, ROW_2, MAIN_W, TOUCH, MAIN, SCREEN_ACT_RACE, WIDE_28, "");
    race.quiet = text_button(root, 0, ROW_2, MAIN_W, TOUCH, PLAIN, SCREEN_ACT_RACE, TEXT_21, "New scramble");
    int32_t w = PAGE_W - MAIN_W - GAP;
    race.yours = text_button(root, MAIN_W + GAP, ROW_2, w, TOUCH, PLAIN, SCREEN_ACT_OPEN_TIMES, TEXT_21, "Your times");
    /* While the machine still finishes its cube. */
    race.stop = text_button(root, MAIN_W + GAP, ROW_2, w, TOUCH, DANGER, SCREEN_ACT_STOP, WIDE_28, "STOP");
    return root;
}

void race_fill(const ScreenLook *look, bool lit) {
    static const Font TIME[] = {WIDE_58, WIDE_44, WIDE_36};
    static const Font WORDS[] = {TEXT_21, TEXT_SMALL};
    static const Font LEVEL[] = {WIDE_24, TEXT_21};
    (void)lit;
    bool armed = look->timer == SCREEN_TIMER_ARMED, resting = look->timer == SCREEN_TIMER_RESTING;
    bool holding = armed || resting;
    set_ground(race.pad, armed ? GOOD : resting ? TROUBLE : RAISED);
    set_color(race.pad, holding ? ON_ACCENT : INK);
    set_color(race.names[0], holding ? ON_ACCENT : MUTED);
    set_color(race.names[1], holding ? ON_ACCENT : MUTED);
    set_color(race.machine, holding ? ON_ACCENT : ACCENT);
    fit_text(race.words, armed ? "Let go to start" : resting ? "Hold" : str(look->race_words), PAD_W, 26, ARRAY(WORDS));
    fit_text(race.you, str(look->timer_digits), SIDE_W - 8, 70, ARRAY(TIME));
    fit_text(race.machine, str(look->timer_machine), SIDE_W - 8, 70, ARRAY(TIME));

    bool hint = look->race_hint[0];
    for (int i = 0; i < DOTS; i++) {
        set_shown(race.dots[i], !hint && i < look->races);
        set_ground(race.dots[i], look->won[i] ? GOOD : EDGE);
    }
    set_text(race.text, hint ? str(look->race_hint) : str(look->won_text));
    set_color(race.text, holding ? ON_ACCENT : MUTED);
    set_shown(race.last, !holding);

    /* What was chosen counts from the next race on. */
    for (int i = 0; i < LEVELS; i++) {
        fit_text(race.times[i], str(look->levels[i]), LEVEL_W - 8, 34, ARRAY(LEVEL));
        set_marked(race.levels[i], i == look->level);
        set_enabled(race.levels[i], !look->asking);
    }
    set_text(race.how_many, look->two_cubes ? "Two cubes" : "One cube");
    set_text(race.how, look->two_cubes ? "Both at once" : "Taking turns");
    set_enabled(race.cubes, !look->asking);

    /* A new scramble in the middle of a race is offered quietly, since the person is to solve now. */
    bool other = look->race == SCREEN_RACE_OTHER_CUBE, quiet = look->race == SCREEN_RACE_NEW_SCRAMBLE;
    set_shown(race.main, !quiet);
    set_shown(race.quiet, quiet);
    set_act(race.main, other ? SCREEN_ACT_OTHER_CUBE : SCREEN_ACT_RACE);
    set_text(lv_obj_get_child(race.main, 0),
             other ? "My other cube is in" : look->race == SCREEN_RACE_AGAIN ? "Race again" : "Race");
    set_enabled(race.main, (other ? look->can_start : look->can_race) && !look->asking);
    set_enabled(race.quiet, look->can_race && !look->asking);
    set_shown(race.stop, look->turns_beside);
    set_shown(race.yours, !look->turns_beside);
}
