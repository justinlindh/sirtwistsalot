/* The timer for solving by hand, and the times of the session. */
#include "pages.h"

#include <string.h>

/* The timer */

#define PAD_H 300
#define PAD_X 18
#define PAD_W (PAGE_W - 2 * PAD_X)
#define FOOT_Y 310
#define FOOT_H 102
/* The middle of the large area, between the session above and the averages below. */
#define MID_Y 58
#define MID_H 186
#define SIDE_W (PAD_W / 2)

#define BARS (int)(sizeof((ScreenLook *)0)->splits / sizeof *((ScreenLook *)0)->splits)
#define BARS_X 250
#define BARS_W (PAD_W - BARS_X)
#define BAR_GAP 10
#define BAR_NAME_W 130
#define KEY_H 26
#define RACE_H 30

static struct {
    lv_obj_t *pad, *session, *averages;
    lv_obj_t *single, *digits, *words, *how;
    lv_obj_t *sides, *you, *rival, *machine, *verdict;
    lv_obj_t *split, *split_time, *split_words, *key;
    struct {
        lv_obj_t *row, *name, *looking, *turning, *time;
    } bars[BARS];
    lv_obj_t *whole, *next, *times;
    /* While the time runs, it has the whole screen. */
    lv_obj_t *running, *running_session, *running_digits, *running_averages, *touch;
    /* How far the machine is, in a race. */
    lv_obj_t *race, *race_words, *race_track, *race_bar;
} timer;

static void on_rest(lv_event_t *event) {
    (void)event;
    screen_act(ui_now(), SCREEN_ACT_REST, 0, 0);
}

static lv_obj_t *centered(lv_obj_t *obj) {
    lv_obj_set_style_text_align(obj, LV_TEXT_ALIGN_CENTER, 0);
    return obj;
}

static lv_obj_t *bar(lv_obj_t *parent, lv_color_t color) {
    lv_obj_t *obj = box(parent, 0, 0, 0, 0);
    paint(obj, color, 3);
    return obj;
}

/* A column whose contents stand in its middle. */
static lv_obj_t *stack(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, int32_t h) {
    lv_obj_t *obj = box(parent, x, y, w, h);
    lv_obj_set_flex_flow(obj, LV_FLEX_FLOW_COLUMN);
    lv_obj_set_flex_align(obj, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER);
    lv_obj_set_style_pad_row(obj, 4, 0);
    return obj;
}

lv_obj_t *timer_make(void) {
    lv_obj_t *whole = whole_page(), *root = box(whole, PAGE_X, PAGE_Y, PAGE_W, PAGE_H);
    timer.pad = box(root, 0, 0, PAGE_W, PAD_H);
    paint(timer.pad, RAISED, 10);
    lv_obj_set_style_text_color(timer.pad, INK, 0);
    lv_obj_set_clickable(timer.pad, true);
    lv_obj_add_event_cb(timer.pad, on_rest, LV_EVENT_PRESSED, NULL);

    /* Beside the handle of the open lever, since the cube comes out for this. */
    timer.session = words(timer.pad, PAD_X, 14, HANDLE_X - PAD_X - 8, TEXT_21, "");
    lv_label_set_long_mode(timer.session, LV_LABEL_LONG_MODE_DOTS);
    lv_obj_set_height(timer.session, 28);
    timer.averages = centered(words(timer.pad, PAD_X, PAD_H - 42, PAD_W, TEXT_21, ""));

    timer.single = stack(timer.pad, PAD_X, MID_Y, PAD_W, MID_H);
    timer.digits = words(timer.single, 0, 0, 0, WIDE_112, "");
    timer.words = centered(words(timer.single, 0, 0, PAD_W, TEXT_26, ""));
    timer.how = centered(words(timer.single, 0, 0, PAD_W, TEXT_21, ""));

    timer.sides = box(timer.pad, PAD_X, MID_Y, PAD_W, MID_H);
    for (int i = 0; i < 2; i++) {
        lv_obj_t *side = stack(timer.sides, i * SIDE_W, 0, SIDE_W, 130);
        lv_obj_t *name = centered(label(side, 0, 0, SIDE_W - 16, TEXT_21, MUTED, "You"));
        if (i) timer.rival = name;
        lv_obj_t *time = label(side, 0, 0, 0, WIDE_84, i ? ACCENT : INK, "");
        if (i) timer.machine = time;
        else timer.you = time;
    }
    timer.verdict = centered(label(timer.sides, 0, 134, PAD_W, TEXT_21, INK, ""));

    timer.split = box(timer.pad, PAD_X, MID_Y, PAD_W, MID_H);
    lv_obj_t *left = stack(timer.split, 0, 0, BARS_X - 20, MID_H);
    timer.split_time = label(left, 0, 0, 0, WIDE_84, INK, "");
    timer.split_words = centered(label(left, 0, 0, BARS_X - 24, TEXT_SMALL, MUTED, ""));
    for (int i = 0; i < BARS; i++) {
        lv_obj_t *row = box(timer.split, BARS_X, 0, BARS_W, 0);
        timer.bars[i].row = row;
        timer.bars[i].name = label(row, 0, 0, 0, TEXT_21, INK, "");
        timer.bars[i].looking = bar(row, EDGE);
        timer.bars[i].turning = bar(row, ACCENT);
        timer.bars[i].time = label(row, 0, 0, 0, TEXT_21, INK, "");
        lv_obj_align(timer.bars[i].time, LV_ALIGN_RIGHT_MID, 0, 0);
        lv_obj_align(timer.bars[i].name, LV_ALIGN_LEFT_MID, 0, 0);
        lv_label_set_long_mode(timer.bars[i].name, LV_LABEL_LONG_MODE_CLIP);
    }
    timer.key = label(timer.split, BARS_X, 0, 0, TEXT_SMALL, MUTED, "Grey is looking, orange is turning");

    timer.next =
        text_button(root, 0, FOOT_Y, 434, FOOT_H, MAIN, SCREEN_ACT_SCRAMBLE, WIDE_28, "Next scramble");
    timer.times = text_button(root, 446, FOOT_Y, 210, FOOT_H, PLAIN, SCREEN_ACT_OPEN_TIMES, TEXT_21, "Your times");

    int32_t w = UI_WIDTH - 2 * EDGE_X;
    timer.running = box(whole, EDGE_X, PAGE_Y, w, UI_HEIGHT - 2 * PAGE_Y);
    paint(timer.running, RAISED, 10);
    timer.running_session = label(timer.running, PAD_X, 14, 360, TEXT_21, MUTED, "");
    lv_obj_t *middle = stack(timer.running, 0, 60, w, 250);
    timer.running_digits = label(middle, 0, 0, 0, WIDE_160, INK, "");
    timer.touch = label(middle, 0, 0, 0, TEXT_21, MUTED, "");
    timer.race = box(timer.running, PAD_X + 10, 318, w - 2 * PAD_X - 20, 80);
    timer.race_words = label(timer.race, 0, 0, 0, TEXT_26, INK, "");
    timer.race_track = box(timer.race, 0, 44, w - 2 * PAD_X - 20, RACE_H);
    paint(timer.race_track, PRESSED, RACE_H / 2);
    lv_obj_set_style_clip_corner(timer.race_track, true, 0);
    timer.race_bar = box(timer.race_track, 0, 0, 0, RACE_H);
    paint(timer.race_bar, ACCENT, 0);
    timer.running_averages = centered(label(timer.running, 0, UI_HEIGHT - 2 * PAGE_Y - 42, w, TEXT_21, MUTED, ""));
    return timer.whole = whole;
}

lv_obj_t *beat_make(void) { return timer.whole; }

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

/* As many as there are share the height. */
static void bars_fill(const ScreenLook *look) {
    int parts = look->parts;
    int32_t step = LV_MIN((MID_H - KEY_H) / LV_MAX(parts, 1), 36);
    int32_t top = (MID_H - KEY_H - step * parts) / 2, thick = LV_MIN(step - 6, 22);
    int32_t name_w = LV_MIN(widest(look, false), BAR_NAME_W), x = name_w + BAR_GAP;
    int32_t w = LV_MAX(BARS_W - x - BAR_GAP - widest(look, true), 0);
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
    lv_obj_set_y(timer.key, top + step * parts + 2);
}

void timer_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    static const Font RUNNING[] = {WIDE_160, WIDE_112};
    static const Font DIGITS[] = {WIDE_112, WIDE_84, WIDE_58};
    static const Font SIDES[] = {WIDE_84, WIDE_58, WIDE_44};
    static const Font SPLIT[] = {WIDE_84, WIDE_58, WIDE_44, WIDE_36};
    const char *how = look->cube_is_ready ? "Just begin. Your cube starts the clock."
                                          : "Hold until it turns green. Let go to start.";
    ScreenTimer now = look->timer;
    bool beat = look->page == SCREEN_PAGE_BEAT;
    bool running = now == SCREEN_TIMER_SOLVING, solved = now == SCREEN_TIMER_SOLVED;
    bool resting = now == SCREEN_TIMER_RESTING, armed = now == SCREEN_TIMER_ARMED;
    set_shown(timer.running, running);
    if (running) {
        fit_text(timer.running_digits, str(look->timer_digits), UI_WIDTH - 60, 200, ARRAY(RUNNING));
        set_text(timer.touch, look->stops_by_itself ? "Stops with your last turn" : look->runs_elsewhere ? "Another clock runs" : "Touch to stop");
        set_text(timer.running_session, str(look->session_name));
        bool race = look->bar_words[0];
        set_shown(timer.race, race);
        set_shown(timer.running_averages, !race);
        set_text(timer.race_words, str(look->bar_words));
        set_shown(timer.race_track, look->has_bar);
        lv_obj_set_width(timer.race_bar, lv_obj_get_width(timer.race_track) * look->bar / 1000);
        set_text(timer.running_averages, str(look->your_averages));
        return;
    }
    set_ground(timer.pad, armed ? GOOD : resting ? TROUBLE : RAISED);
    lv_color_t quiet = armed || resting ? ON_ACCENT : MUTED;
    set_color(timer.pad, armed || resting ? ON_ACCENT : INK);
    set_color(timer.session, quiet);
    set_color(timer.averages, quiet);
    set_color(timer.how, quiet);
    set_text(timer.session, str(look->session_name));
    /* The hint is on the page itself otherwise. */
    bool hint = beat && look->timer != SCREEN_TIMER_SOLVED;
    set_text(timer.averages, hint ? how : look->your_averages[0] ? str(look->your_averages) : "No times yet");

    /* In a race both times stand side by side, and with a smart cube the bars are beside the time. */
    bool holding = armed || resting;
    bool sides = !holding && look->timer_machine[0];
    bool split = !holding && !sides && solved && look->parts > 0;
    set_shown(timer.sides, sides);
    set_shown(timer.split, split);
    set_shown(timer.single, !sides && !split);
    if (sides) {
        set_text(timer.rival, look->rival[0] ? str(look->rival) : "The machine");
        fit_text(timer.you, str(look->timer_digits), SIDE_W - 16, 100, ARRAY(SIDES));
        fit_text(timer.machine, str(look->timer_machine), SIDE_W - 16, 100, ARRAY(SIDES));
        set_text(timer.verdict, str(look->timer_words));
    } else if (split) {
        fit_text(timer.split_time, str(look->timer_digits), BARS_X - 24, 100, ARRAY(SPLIT));
        set_text(timer.split_words, str(look->timer_words));
        bars_fill(look);
    } else {
        fit_text(timer.digits, str(look->timer_digits), PAD_W, 130, ARRAY(DIGITS));
        set_text(timer.words, holding ? "" : str(look->timer_words));
        set_shown(timer.words, !holding && look->timer_words[0]);
        set_text(timer.how, armed ? "Let go to start" : resting ? "Hold" : beat ? "" : how);
    }
    set_text(lv_obj_get_child(timer.next, 0), beat ? "Same again" : "Next scramble");
    set_act(timer.next, beat ? SCREEN_ACT_AGAIN : SCREEN_ACT_SCRAMBLE);
    set_enabled(timer.next, look->can_start && !look->asking && (!beat || look->can_beat_again));
    set_text(lv_obj_get_child(timer.times, 0), beat ? "All solves" : "Your times");
    set_act(timer.times, beat ? SCREEN_ACT_OPEN_FAMOUS : SCREEN_ACT_OPEN_TIMES);
}

/* The times */

#define SESSION_W 156
#define NUMBERS_Y 110
#define LIST_Y 176
#define TIME_H 98
#define DELETE_W 130

static lv_obj_t *session_make(lv_obj_t *parent) {
    lv_obj_t *obj = button(parent, 0, 0, SESSION_W, TOUCH, PLAIN, SCREEN_ACT_SESSION);
    lv_obj_t *lines = column(obj, 0, 0, SESSION_W - 16, 2);
    lv_obj_center(lines);
    lv_obj_set_style_text_align(lines, LV_TEXT_ALIGN_CENTER, 0);
    lv_obj_t *name = words(lines, 0, 0, SESSION_W - 16, TEXT_21, "");
    lv_label_set_long_mode(name, LV_LABEL_LONG_MODE_DOTS);
    lv_obj_set_style_max_height(name, 52, 0);
    words(lines, 0, 0, SESSION_W - 16, TEXT_SMALL, "");
    return obj;
}

static void session_fill(lv_obj_t *item, const ScreenRow *row, uint16_t index, const ScreenLook *look) {
    static const Font SIZES[] = {TEXT_21, TEXT_SMALL};
    lv_obj_t *lines = lv_obj_get_child(item, 0), *note = lv_obj_get_child(lines, 1);
    bool is_new = index == look->sessions.count, now = !is_new && index == look->sessions.chosen;
    set_act(item, is_new ? SCREEN_ACT_NEW_SESSION : SCREEN_ACT_SESSION);
    set_entry(item, look->sessions.revision, index);
    fit_text(lv_obj_get_child(lines, 0), is_new ? "New session" : row ? str(row->name) : "", SESSION_W - 16, 52,
             ARRAY(SIZES));
    set_text(note, row ? str(row->note) : "");
    set_shown(note, !is_new);
    set_marked(item, now);
    set_enabled(item, !look->asking);
}

static lv_obj_t *time_make(lv_obj_t *parent) {
    lv_obj_t *obj = box(parent, 0, 0, PAGE_W, TIME_H + GAP);
    lv_obj_set_style_border_width(obj, 1, 0);
    lv_obj_set_style_border_color(obj, LINE, 0);
    lv_obj_set_style_border_side(obj, LV_BORDER_SIDE_TOP, 0);
    lv_obj_t *line = box(obj, 2, 0, PAGE_W - DELETE_W - 20, TIME_H + GAP);
    lv_obj_set_flex_flow(line, LV_FLEX_FLOW_ROW);
    lv_obj_set_flex_align(line, LV_FLEX_ALIGN_START, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER);
    lv_obj_set_style_pad_column(line, 12, 0);
    label(line, 0, 0, 0, WIDE_28, INK, "");
    lv_obj_t *about = column(line, 0, 0, 320, 0);
    label(about, 0, 0, 0, TEXT_21, MUTED, "");
    label(about, 0, 0, 0, TEXT_SMALL, MUTED, "");
    text_button(obj, PAGE_W - DELETE_W, 4, DELETE_W, TOUCH, PLAIN, SCREEN_ACT_DELETE, TEXT_21, "Delete");
    return obj;
}

static void time_fill(lv_obj_t *item, const ScreenRow *row, uint16_t index, const ScreenLook *look) {
    lv_obj_t *line = lv_obj_get_child(item, 0), *act = lv_obj_get_child(item, 1);
    lv_obj_t *time = lv_obj_get_child(line, 0), *about = lv_obj_get_child(line, 1);
    lv_obj_t *name = lv_obj_get_child(about, 0), *note = lv_obj_get_child(about, 1);
    bool deleted = row && row->deleted;
    set_shown(act, row);
    set_text(time, row ? str(row->time) : "");
    set_color(time, deleted ? MUTED : INK);
    set_text(name, deleted ? "is deleted" : row ? str(row->name) : "");
    set_text(note, row && !deleted ? str(row->note) : "");
    set_shown(note, lv_label_get_text(note)[0]);
    set_act(act, deleted ? SCREEN_ACT_UNDO : SCREEN_ACT_DELETE);
    set_text(lv_obj_get_child(act, 0), deleted ? "Undo" : "Delete");
    set_entry(act, look->times.revision, index);
}

static Shelf sessions = {.list = SCREEN_LIST_SESSIONS, .sideways = true, .lanes = 1, .w = SESSION_W, .h = TOUCH,
                         .extra = 1, .make = session_make, .fill = session_fill};
static Shelf times = {.list = SCREEN_LIST_TIMES, .lanes = 1, .w = PAGE_W, .h = TIME_H, .make = time_make,
                      .fill = time_fill};

static lv_obj_t *numbers[3], *none;

lv_obj_t *times_make(void) {
    static const char *const NAMES[3] = {"Best", "Average of 5", "Average of 12"};
    lv_obj_t *root = page();
    shelf_make(&sessions, root, 0, 0, PAGE_W, TOUCH);
    for (int i = 0; i < 3; i++) {
        int32_t x = i * (PAGE_W + 12) / 3;
        label(root, x, NUMBERS_Y, 0, TEXT_21, MUTED, NAMES[i]);
        numbers[i] = label(root, x, NUMBERS_Y + 26, 0, WIDE_28, INK, "");
    }
    shelf_make(&times, root, 0, LIST_Y, PAGE_W, PAGE_H - LIST_Y);
    none = label(root, 0, LIST_Y + 16, PAGE_W, TEXT_21, MUTED, "No times yet. Every time you take lands here.");
    return root;
}

void times_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    shelf_fill(&sessions, look->sessions, look);
    for (int i = 0; i < 3; i++) set_text(numbers[i], str(look->your_numbers[i]));
    shelf_fill(&times, look->times, look);
    set_shown(none, look->times.is_known && look->times.count == 0);
}
