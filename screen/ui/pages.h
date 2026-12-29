/* One function per page makes its parts, and one fills them in. */
#ifndef PAGES_H
#define PAGES_H

#include "parts.h"
#include "ui.h"
#include "ui_state.h"

#define ARRAY(a) (a), (int)(sizeof(a) / sizeof *(a))

/* With the lever open, its handle hangs over the top 60 pixels from 400 to 640 across. So pages keep their
 * names short of it, and begin below it. */
#define BODY_X (MARGIN + TOUCH + 28)
#define BODY_Y 72
#define BODY_W (UI_WIDTH - MARGIN - BODY_X)
#define BODY_H (UI_HEIGHT - BODY_Y)

lv_obj_t *page(void);
/* A page that a touch opened, with its name and the way back. */
lv_obj_t *sub_page(const char *name);

typedef struct {
    lv_obj_t *(*make)(void);
    /* `lit` is false in the dark half of a blink. May be NULL if nothing on the page changes. */
    void (*fill)(const ScreenLook *look, bool lit);
    /* For what moves by itself. Called all the time while the page is up. May be NULL. */
    void (*move)(uint64_t now);
} Page;

/* The pages by number, up to and with SCREEN_PAGE_IDLE. */
#define PAGES (SCREEN_PAGE_IDLE + 1)
extern const Page pages[PAGES];

/* These have files of their own. */
lv_obj_t *timer_make(void);
void timer_fill(const ScreenLook *look, bool lit);
lv_obj_t *yours_make(void);
void yours_fill(const ScreenLook *look, bool lit);
lv_obj_t *sessions_make(void);
void sessions_fill(const ScreenLook *look, bool lit);
lv_obj_t *health_make(void);
void health_fill(const ScreenLook *look, bool lit);
lv_obj_t *idle_make(void);
void idle_fill(const ScreenLook *look, bool lit);
void idle_move(uint64_t now);

/* A list to choose from. */
typedef struct {
    ScreenList list;
    ScreenAct act;
    int32_t columns, width;
    lv_obj_t *area, *empty;
    ScreenListState drawn;
    /* The entry marked as the present one, or -1. */
    int32_t marked;
} Choices;

void choices_make(Choices *c, lv_obj_t *root, int32_t x, int32_t y, int32_t w);
void choices_fill(Choices *c, ScreenListState now, int32_t marked, bool enabled);

/* What is connected, in the corner of every page, and the notice about it. The top left has room for a notice
 * on every page, with nothing to tap below it. */
lv_obj_t *signs_make(lv_obj_t *parent);
void signs_fill(lv_obj_t *signs, const ScreenLook *look);
lv_obj_t *news_make(lv_obj_t *parent);
void news_fill(lv_obj_t *news, const ScreenLook *look);

/* Covers any page. */
lv_obj_t *notice_make(lv_obj_t *parent);
void notice_fill(const ScreenLook *look);

#endif
