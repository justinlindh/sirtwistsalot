/* A duel. Each half has a clock of its own, for whoever has no other. The cubes come out for it, so what has to be
 * read is clear of the lever's handle. */
#include "pages.h"

#define PAD_Y HANDLE_BOTTOM
#define PAD_H 176
#define PAD_W ((PAGE_W - GAP) / 2)
#define TEXT_W (PAD_W - 24)
#define WORDS_Y (PAD_Y + PAD_H + 6)
#define SCORE_X 96
#define MAIN_W 434

static struct {
    struct {
        lv_obj_t *pad, *time, *name, *hint;
    } sides[2];
    lv_obj_t *score, *words, *scramble, *main, *over, *leave, *stop;
} duel;

uint8_t duel_half(int32_t x) { return x >= PAGE_X + PAD_W + GAP / 2; }

bool duel_on_clock(int32_t x, int32_t y) {
    return x >= PAGE_X && x < PAGE_X + PAGE_W && y >= PAGE_Y + PAD_Y && y < PAGE_Y + PAD_Y + PAD_H;
}

static lv_obj_t *line(lv_obj_t *pad, int32_t y, Font f) {
    lv_obj_t *obj = words(pad, 12, y, TEXT_W, f, "");
    lv_obj_set_style_text_align(obj, LV_TEXT_ALIGN_CENTER, 0);
    return obj;
}

lv_obj_t *duel_make(void) {
    lv_obj_t *root = page();
    label(root, 0, 0, 0, WIDE_28, INK, "Duel");
    duel.score = label(root, SCORE_X, 0, HANDLE_X - SCORE_X - 8, WIDE_28, ACCENT, "");
    for (int i = 0; i < 2; i++) {
        lv_obj_t *pad = duel.sides[i].pad = box(root, i * (PAD_W + GAP), PAD_Y, PAD_W, PAD_H);
        paint(pad, RAISED, 10);
        duel.sides[i].time = line(pad, 6, WIDE_84);
        duel.sides[i].name = line(pad, 104, TEXT_26);
        lv_label_set_long_mode(duel.sides[i].name, LV_LABEL_LONG_MODE_DOTS);
        lv_obj_set_height(duel.sides[i].name, 34);
        duel.sides[i].hint = line(pad, 142, TEXT_21);
    }
    lv_obj_t *lines = column(root, 0, WORDS_Y, PAGE_W, 0);
    duel.words = label(lines, 0, 0, PAGE_W, TEXT_21, INK, "");
    duel.scramble = label(lines, 0, 0, PAGE_W, TEXT_SMALL, MUTED, "");
    int32_t y = PAGE_H - TOUCH, w = PAGE_W - MAIN_W - GAP;
    duel.main = text_button(root, 0, y, MAIN_W, TOUCH, MAIN, SCREEN_ACT_DUEL, WIDE_28, "");
    duel.over = text_button(root, 0, y, MAIN_W, TOUCH, PLAIN, SCREEN_ACT_DUEL, TEXT_21, "Start over");
    duel.leave = text_button(root, MAIN_W + GAP, y, w, TOUCH, PLAIN, SCREEN_ACT_LEAVE_DUEL, TEXT_21, "End the duel");
    duel.stop = text_button(root, 0, y, PAGE_W, TOUCH, DANGER, SCREEN_ACT_STOP, WIDE_28, "STOP");
    return root;
}

void duel_fill(const ScreenLook *look, bool lit) {
    static const Font TIME[] = {WIDE_84, WIDE_58, WIDE_44, WIDE_36};
    static const Font WORDS[] = {TEXT_21, TEXT_SMALL};
    (void)lit;
    for (int i = 0; i < 2; i++) {
        const ScreenDuelLook *side = &look->duelists[i];
        bool armed = side->clock == SCREEN_TIMER_ARMED, resting = side->clock == SCREEN_TIMER_RESTING;
        bool holding = armed || resting;
        set_ground(duel.sides[i].pad, armed ? GOOD : resting ? TROUBLE : RAISED);
        set_color(duel.sides[i].pad, holding ? ON_ACCENT : INK);
        set_color(duel.sides[i].hint, holding ? ON_ACCENT : MUTED);
        set_color(duel.sides[i].time, holding ? ON_ACCENT : side->has_won ? GOOD : INK);
        fit_text(duel.sides[i].time, str(side->time), TEXT_W, 100, ARRAY(TIME));
        set_text(duel.sides[i].name, str(side->name));
        set_text(duel.sides[i].hint, str(side->hint));
    }
    static const Font SCORE[] = {WIDE_28, WIDE_24, TEXT_21, TEXT_SMALL};
    fit_text(duel.score, str(look->duel_score), HANDLE_X - SCORE_X - 8, 40, ARRAY(SCORE));
    bool scramble = look->duel_scramble[0];
    fit_text(duel.words, str(look->duel_words), PAGE_W, scramble ? 27 : 54, ARRAY(WORDS));
    set_text(duel.scramble, str(look->duel_scramble));
    set_shown(duel.scramble, scramble);

    ScreenDuel now = look->duel;
    bool begin = now == SCREEN_DUEL_BEGIN, again = now == SCREEN_DUEL_AGAIN, second = now == SCREEN_DUEL_SECOND_CUBE;
    /* While somebody solves, nothing here is to be hit by accident. */
    set_shown(duel.main, begin || again || second);
    set_shown(duel.over, now == SCREEN_DUEL_READY);
    set_shown(duel.leave, again || second || now == SCREEN_DUEL_READY);
    set_shown(duel.stop, now == SCREEN_DUEL_TURNING);
    set_act(duel.main, second ? SCREEN_ACT_SECOND_CUBE : SCREEN_ACT_DUEL);
    set_text(lv_obj_get_child(duel.main, 0), second ? "Scramble the second" : again ? "Again" : "Scramble the first");
    set_enabled(duel.main, look->can_start && !look->asking);
    set_enabled(duel.over, look->can_start && !look->asking);
    set_enabled(duel.leave, !look->asking);
}
