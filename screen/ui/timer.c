/* The timer for solving by hand, the list of the last times, and the sessions. */
#include "pages.h"

#include <string.h>

/* The timer */

#define PAD_H 206
#define HALF ((BODY_W - 40) / 2)
/* Room for the hint at the bottom of the large area. */
#define HOW_H 40
/* The session is under the way back, and reaches down to the buttons. */
#define SESSION_Y (MARGIN + TOUCH + GAP)
#define SESSION_H (UI_HEIGHT - MARGIN - TOUCH - GAP - SESSION_Y)
#define SESSION_W (BODY_X - GAP - MARGIN)
#define SESSION_ROOM (SESSION_H - 60)

#define BARS (int)(sizeof((ScreenLook *)0)->splits / sizeof *((ScreenLook *)0)->splits)
#define BARS_H (PAD_H - 20)
#define BAR_GAP 10
#define BAR_NAME_W 146
#define WORDS_Y 124
/* Beside bars the words need more lines. */
#define WORDS_BY_BARS_Y 114

static struct {
    lv_obj_t *controls, *about, *averages, *session;
    lv_obj_t *ready, *zero, *invitation;
    lv_obj_t *solved, *you, *machine_name, *machine, *words;
    struct {
        lv_obj_t *row, *name, *looking, *turning, *time;
    } bars[BARS];
    lv_obj_t *race, *delete, *undo, *yours, *how;
    /* Over all of it while a finger rests or the time runs. */
    lv_obj_t *running, *digits, *hint;
} timer;

static void on_rest(lv_event_t *event) {
    (void)event;
    screen_act(ui_now(), SCREEN_ACT_REST, 0, 0);
}

static lv_obj_t *bar(lv_obj_t *parent, lv_color_t color) {
    lv_obj_t *obj = box(parent, 0, 0, 0, 0);
    lv_obj_set_style_radius(obj, 3, 0);
    lv_obj_set_style_bg_color(obj, color, 0);
    lv_obj_set_style_bg_opa(obj, LV_OPA_COVER, 0);
    return obj;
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

    timer.ready = box(pad, 0, 0, BODY_W, PAD_H - HOW_H);
    lv_obj_set_flex_flow(timer.ready, LV_FLEX_FLOW_COLUMN);
    lv_obj_set_flex_align(timer.ready, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER);
    lv_obj_set_style_pad_row(timer.ready, 8, 0);
    timer.zero = label(timer.ready, 0, 0, 0, WIDE_104, INK, "0.00");
    timer.invitation = label(timer.ready, 0, 0, BODY_W - 60, TEXT_30, INK, "");
    lv_obj_set_style_text_align(timer.invitation, LV_TEXT_ALIGN_CENTER, 0);

    timer.solved = box(pad, 0, 0, BODY_W, PAD_H);
    label(timer.solved, 20, 12, 0, TEXT_26, MUTED, "You");
    timer.you = label(timer.solved, 20, 44, HALF, WIDE_72, INK, "");
    timer.machine_name = label(timer.solved, 20 + HALF, 12, HALF, TEXT_26, MUTED, "");
    timer.machine = label(timer.solved, 20 + HALF, 44, HALF, WIDE_72, ACCENT, "");
    timer.words = label(timer.solved, 20, WORDS_Y, BODY_W - 40, TEXT_30, INK, "");
    for (int i = 0; i < BARS; i++) {
        lv_obj_t *row = box(timer.solved, 20 + HALF, 0, HALF, 0);
        timer.bars[i].row = row;
        timer.bars[i].name = label(row, 0, 0, 0, TEXT_24, MUTED, "");
        timer.bars[i].looking = bar(row, EDGE);
        timer.bars[i].turning = bar(row, ACCENT);
        timer.bars[i].time = label(row, 0, 0, 0, TEXT_24, INK, "");
        lv_obj_align(timer.bars[i].time, LV_ALIGN_RIGHT_MID, 0, 0);
        lv_obj_align(timer.bars[i].name, LV_ALIGN_LEFT_MID, 0, 0);
        lv_label_set_long_mode(timer.bars[i].name, LV_LABEL_LONG_MODE_CLIP);
    }

    timer.how = label(pad, 0, PAD_H - HOW_H, BODY_W, TEXT_24, MUTED, "Hold until it turns green. Let go to start.");
    lv_obj_set_style_text_align(timer.how, LV_TEXT_ALIGN_CENTER, 0);
    timer.averages = label(timer.controls, BODY_X, BODY_Y + PAD_H + 6, BODY_W, TEXT_26, INK, "");

    lv_obj_t *session = button(timer.controls, MARGIN, SESSION_Y, SESSION_W, SESSION_H, PLAIN, SCREEN_ACT_OPEN_SESSIONS);
    label(session, 7, 8, 0, TEXT_24, MUTED, "Session");
    timer.session = label(session, 7, 44, SESSION_W - 20, TEXT_24, INK, "");
    lv_label_set_long_mode(timer.session, LV_LABEL_LONG_MODE_DOTS);
    lv_obj_set_height(timer.session, SESSION_ROOM);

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

/* The width that the widest of these texts needs. */
static int32_t widest(const ScreenLook *look, bool times) {
    const lv_font_t *font = lv_obj_get_style_text_font(timer.bars[0].name, LV_PART_MAIN);
    int32_t most = 0;
    for (int i = 0; i < look->parts; i++) {
        lv_point_t size;
        const char *text = str(times ? look->splits[i].time : look->splits[i].name);
        lv_text_get_size(&size, text, font, 0, 0, LV_COORD_MAX, LV_TEXT_FLAG_NONE);
        most = LV_MAX(most, size.x);
    }
    return most;
}

/* As many as there are share the height. Returns whether there are any. */
static bool bars_fill(const ScreenLook *look) {
    int parts = look->parts;
    int32_t step = parts > 0 ? LV_MIN(BARS_H / parts, 44) : 0;
    int32_t top = (PAD_H - step * parts) / 2, thick = LV_MIN(step - 6, 24);
    int32_t name_w = LV_MIN(widest(look, false), BAR_NAME_W), x = name_w + BAR_GAP;
    int32_t w = LV_MAX(HALF - x - BAR_GAP - widest(look, true), 0);
    for (int i = 0; i < BARS; i++) {
        set_shown(timer.bars[i].row, i < parts);
        if (i >= parts) continue;
        const ScreenSplitRow *part = &look->splits[i];
        int32_t looking = w * part->looking / 100, turning = w * part->turning / 100;
        lv_obj_set_y(timer.bars[i].row, top + i * step);
        lv_obj_set_height(timer.bars[i].row, step);
        set_text(timer.bars[i].name, str(part->name));
        lv_obj_set_width(timer.bars[i].name, name_w);
        set_text(timer.bars[i].time, str(part->time));
        lv_obj_set_pos(timer.bars[i].looking, x, (step - thick) / 2);
        lv_obj_set_size(timer.bars[i].looking, LV_MAX(looking - 2, 0), thick);
        lv_obj_set_pos(timer.bars[i].turning, x + looking, (step - thick) / 2);
        lv_obj_set_size(timer.bars[i].turning, turning, thick);
    }
    return parts > 0;
}

void timer_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    static const Font DIGITS[] = {WIDE_160, WIDE_104};
    static const Font TIMES[] = {WIDE_72, WIDE_60, WIDE_44};
    static const Font WORDS[] = {TEXT_30, TEXT_26, TEXT_24};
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
        /* Bars take the place of the machine's time, and the words keep to their side. */
        bool bars = bars_fill(look);
        set_shown(timer.machine, !bars);
        set_shown(timer.machine_name, !bars);
        int32_t w = bars ? HALF - 12 : BODY_W - 40, y = bars ? WORDS_BY_BARS_Y : WORDS_Y;
        lv_obj_set_width(timer.words, w);
        lv_obj_set_y(timer.words, y);
        fit_text(timer.words, str(look->timer_words), w, PAD_H - y, ARRAY(WORDS));
    } else {
        set_text(timer.invitation, str(look->timer_words));
        set_shown(timer.invitation, look->timer_words[0]);
        set_shown(timer.zero, !look->timer_words[0]);
    }
    set_shown(timer.how, !solved);
    fit_text(timer.averages, str(look->your_averages), BODY_W, 34, WORDS + 1, 2);
    set_text(timer.session, str(look->session_name));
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
    static const Font SIZES[] = {TEXT_26, TEXT_24};
    fit_text(yours.all, str(look->your_averages), BODY_W, 34, ARRAY(SIZES));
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
        bool more = solve.about[0];
        lv_obj_t *time = label(row, 0, 0, 0, WIDE_36, INK, str(solve.time));
        lv_obj_align(time, LV_ALIGN_LEFT_MID, 0, more ? -18 : 0);
        if (more) lv_obj_align(label(row, 0, 0, 0, TEXT_24, MUTED, str(solve.about)), LV_ALIGN_LEFT_MID, 0, 24);
        lv_obj_t *delete = text_button(row, BODY_W - DELETE_W, 4, DELETE_W, TOUCH, PLAIN, SCREEN_ACT_DELETE, TEXT_30,
                                       "Delete");
        set_entry(delete, now.revision, i);
    }
    lv_obj_update_layout(yours.list);
    lv_obj_scroll_to_y(yours.list, LV_MIN(scrolled, lv_obj_get_scroll_y(yours.list) + lv_obj_get_scroll_bottom(yours.list)),
                       LV_ANIM_OFF);
}

/* The sessions */

static Choices sessions = {.list = SCREEN_LIST_SESSIONS, .act = SCREEN_ACT_SESSION, .columns = 2};

lv_obj_t *sessions_make(void) {
    lv_obj_t *root = sub_page("Session");
    choices_make(&sessions, root, BODY_X, BODY_Y, BODY_W);
    return root;
}

void sessions_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    choices_fill(&sessions, look->sessions, look->session, !look->asking);
}
