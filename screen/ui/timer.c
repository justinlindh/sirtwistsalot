/* The timer for solving by hand, and the list of the last times. */
#include "pages.h"

#include <string.h>

/* The timer */

#define PAD_H 242
#define HALF ((BODY_W - 40) / 2)

static struct {
    lv_obj_t *controls, *about;
    lv_obj_t *ready, *zero, *invitation;
    lv_obj_t *solved, *you, *machine_name, *machine, *words;
    lv_obj_t *race, *delete, *undo, *yours;
    /* Over all of it while a finger rests or the time runs. */
    lv_obj_t *running, *digits, *hint;
} timer;

static void on_rest(lv_event_t *event) {
    (void)event;
    screen_act(ui_now(), SCREEN_ACT_REST, 0, 0);
}

lv_obj_t *timer_make(void) {
    lv_obj_t *root = page();
    timer.controls = sub_page("Timer");
    lv_obj_set_parent(timer.controls, root);

    lv_obj_t *pad = box(timer.controls, BODY_X, BODY_Y, BODY_W, PAD_H);
    lv_obj_set_clickable(pad, true);
    lv_obj_set_style_radius(pad, 16, 0);
    lv_obj_set_style_bg_color(pad, RAISED, 0);
    lv_obj_set_style_bg_opa(pad, LV_OPA_COVER, 0);
    lv_obj_add_event_cb(pad, on_rest, LV_EVENT_PRESSED, NULL);

    timer.ready = box(pad, 0, 0, BODY_W, PAD_H - 40);
    lv_obj_set_flex_flow(timer.ready, LV_FLEX_FLOW_COLUMN);
    lv_obj_set_flex_align(timer.ready, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER);
    lv_obj_set_style_pad_row(timer.ready, 8, 0);
    timer.zero = label(timer.ready, 0, 0, 0, WIDE_104, INK, "0.00");
    timer.invitation = label(timer.ready, 0, 0, BODY_W - 60, TEXT_30, INK, "");
    lv_obj_set_style_text_align(timer.invitation, LV_TEXT_ALIGN_CENTER, 0);

    timer.solved = box(pad, 0, 0, BODY_W, PAD_H - 40);
    label(timer.solved, 20, 12, 0, TEXT_26, MUTED, "You");
    timer.you = label(timer.solved, 20, 44, HALF, WIDE_72, INK, "");
    timer.machine_name = label(timer.solved, 20 + HALF, 12, HALF, TEXT_26, MUTED, "");
    timer.machine = label(timer.solved, 20 + HALF, 44, HALF, WIDE_72, ACCENT, "");
    timer.words = label(timer.solved, 20, 128, BODY_W - 40, TEXT_30, INK, "");

    lv_obj_t *how = label(pad, 0, PAD_H - 38, BODY_W, TEXT_24, MUTED, "Hold until it turns green. Let go to start.");
    lv_obj_set_style_text_align(how, LV_TEXT_ALIGN_CENTER, 0);

    int32_t y = UI_HEIGHT - MARGIN - TOUCH, w = (BODY_W - 2 * GAP) / 3;
    timer.race = text_button(timer.controls, BODY_X, y, w, TOUCH, MAIN, SCREEN_ACT_RACE, WIDE_36, "Race");
    int32_t x = BODY_X + w + GAP;
    timer.delete = text_button(timer.controls, x, y, w, TOUCH, PLAIN, SCREEN_ACT_DELETE_LAST, TEXT_30, "Delete");
    timer.undo = text_button(timer.controls, x, y, w, TOUCH, PLAIN, SCREEN_ACT_UNDO, TEXT_30, "Undo");
    x += w + GAP;
    timer.yours = text_button(timer.controls, x, y, w, TOUCH, PLAIN, SCREEN_ACT_OPEN_YOURS, TEXT_30, "Your times");

    /* Right above the button that it is about. */
    timer.about = label(timer.controls, BODY_X, y - 36, BODY_W, TEXT_24, MUTED, "");
    lv_label_set_long_mode(timer.about, LV_LABEL_LONG_MODE_DOTS);
    lv_obj_set_height(timer.about, 32);

    timer.running = box(root, 0, 0, UI_WIDTH, UI_HEIGHT);
    lv_obj_set_style_bg_opa(timer.running, LV_OPA_COVER, 0);
    timer.digits = label(timer.running, 0, 128, UI_WIDTH, WIDE_160, INK, "");
    lv_obj_set_style_text_align(timer.digits, LV_TEXT_ALIGN_CENTER, 0);
    timer.hint = label(timer.running, 0, 350, UI_WIDTH, TEXT_30, INK, "");
    lv_obj_set_style_text_align(timer.hint, LV_TEXT_ALIGN_CENTER, 0);
    return root;
}

static void set_color(lv_obj_t *obj, lv_color_t back, lv_color_t text) {
    if (!lv_color_eq(lv_obj_get_style_bg_color(obj, LV_PART_MAIN), back)) lv_obj_set_style_bg_color(obj, back, 0);
    for (int i = 0; i < 2; i++) {
        lv_obj_t *words = lv_obj_get_child(obj, i);
        if (!lv_color_eq(lv_obj_get_style_text_color(words, LV_PART_MAIN), text)) {
            lv_obj_set_style_text_color(words, text, 0);
        }
    }
}

void timer_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    static const Font DIGITS[] = {WIDE_160, WIDE_104};
    static const Font TIMES[] = {WIDE_72, WIDE_60, WIDE_44};
    bool solved = look->timer == SCREEN_TIMER_SOLVED;
    bool running = !solved && look->timer != SCREEN_TIMER_READY;
    set_shown(timer.controls, !running);
    set_shown(timer.running, running);
    if (running) {
        bool armed = look->timer == SCREEN_TIMER_ARMED, solving = look->timer == SCREEN_TIMER_SOLVING;
        set_color(timer.running, armed ? GOOD : solving ? GROUND : ACCENT, solving ? INK : ON_ACCENT);
        fit_text(timer.digits, str(look->timer_digits), UI_WIDTH - 2 * MARGIN, 200, ARRAY(DIGITS));
        set_text(timer.hint, armed ? "Let go to start" : solving ? "Touch anywhere to stop" : "Keep holding");
        return;
    }
    set_shown(timer.ready, !solved);
    set_shown(timer.solved, solved);
    if (solved) {
        fit_text(timer.you, str(look->timer_digits), HALF - 12, 90, ARRAY(TIMES));
        fit_text(timer.machine, str(look->timer_machine), HALF - 12, 90, ARRAY(TIMES));
        set_text(timer.machine_name, str(look->timer_machine_name));
        set_text(timer.words, str(look->timer_words));
    } else {
        set_text(timer.invitation, str(look->timer_words));
        set_shown(timer.invitation, look->timer_words[0]);
        set_shown(timer.zero, !look->timer_words[0]);
    }
    set_enabled(timer.race, look->can_start && !look->asking);
    set_shown(timer.undo, look->can_undo);
    set_shown(timer.delete, solved && !look->can_undo);
    set_enabled(timer.delete, look->can_delete);
    set_shown(timer.yours, look->yours.count > 0);
    bool blocked = look->timer_why[0];
    set_text(timer.about, blocked ? str(look->timer_why) : "The machine goes first. Then you get the same scramble.");
    /* Once it is the person's turn, there is nothing left to explain. */
    set_shown(timer.about, blocked || solved || !look->timer_words[0]);
}

/* The last times */

static struct {
    lv_obj_t *all, *list, *none, *undo;
    ScreenListState drawn;
} yours;

#define YOURS_Y (BODY_Y + 44)
#define DELETE_W 160

lv_obj_t *yours_make(void) {
    lv_obj_t *root = sub_page("Your times");
    yours.undo = text_button(root, MARGIN, MARGIN + TOUCH + GAP, TOUCH, TOUCH, PLAIN, SCREEN_ACT_UNDO, TEXT_30, "Undo");
    yours.all = label(root, BODY_X, BODY_Y, BODY_W, TEXT_26, MUTED, "");
    yours.list = column(root, BODY_X, YOURS_Y, BODY_W, 0);
    lv_obj_set_height(yours.list, UI_HEIGHT - YOURS_Y);
    lv_obj_set_scrollable(yours.list, true);
    lv_obj_set_clickable(yours.list, true); /* Or a finger between the buttons couldn't scroll it. */
    lv_obj_set_scroll_dir(yours.list, LV_DIR_VER);
    lv_obj_set_style_pad_bottom(yours.list, MARGIN, 0);
    yours.none = label(root, BODY_X, BODY_Y, BODY_W, TEXT_30, MUTED, "There are none yet.");
    return root;
}

void yours_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    ScreenListState now = look->yours;
    set_shown(yours.undo, look->can_undo);
    set_shown(yours.none, now.count == 0);
    set_shown(yours.all, now.count > 0);
    char text[96];
    lv_snprintf(text, sizeof text, "Best %s, average of five %s", str(look->your_best), str(look->your_average));
    set_text(yours.all, text);
    if (now.count == yours.drawn.count && now.revision == yours.drawn.revision) return;
    yours.drawn = now;

    int32_t scrolled = lv_obj_get_scroll_y(yours.list);
    lv_obj_clean(yours.list);
    for (uint8_t i = 0; i < now.count; i++) {
        ScreenSolve solve;
        if (!screen_solve(i, &solve)) break;
        lv_obj_t *row = box(yours.list, 0, 0, BODY_W, TOUCH + 12);
        lv_obj_set_style_border_width(row, 2, 0);
        lv_obj_set_style_border_color(row, LINE, 0);
        lv_obj_set_style_border_side(row, LV_BORDER_SIDE_TOP, 0);
        bool raced = solve.machine[0];
        lv_obj_t *time = label(row, 0, 0, 0, WIDE_36, INK, str(solve.time));
        lv_obj_align(time, LV_ALIGN_LEFT_MID, 0, raced ? -18 : 0);
        if (raced) lv_obj_align(label(row, 0, 0, 0, TEXT_24, MUTED, str(solve.machine)), LV_ALIGN_LEFT_MID, 0, 24);
        lv_obj_t *delete = text_button(row, BODY_W - DELETE_W, 4, DELETE_W, TOUCH, PLAIN, SCREEN_ACT_DELETE, TEXT_30,
                                       "Delete");
        set_entry(delete, now.revision, i);
    }
    lv_obj_update_layout(yours.list);
    lv_obj_scroll_to_y(yours.list, LV_MIN(scrolled, lv_obj_get_scroll_y(yours.list) + lv_obj_get_scroll_bottom(yours.list)),
                       LV_ANIM_OFF);
}
