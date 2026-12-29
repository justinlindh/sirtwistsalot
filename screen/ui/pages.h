/* One function per page makes its parts, and one fills them in. */
#ifndef PAGES_H
#define PAGES_H

#include "parts.h"
#include "ui.h"
#include "ui_state.h"

#define ARRAY(a) (a), (int)(sizeof(a) / sizeof *(a))

/* The strip of places is at the left edge, and the one for messages at the bottom. A page has the rest. */
#define EDGE_X 12
#define RAIL_W 108
#define PAGE_X 132
#define PAGE_Y 10
#define PAGE_W 656
#define PAGE_H 412
#define STRIP_Y 428
#define STRIP_H 46
#define GAP 10

/* With the lever open, its handle hangs over the top 60 pixels from 400 to 640 across. Pages for a cube that comes
 * out keep their texts out of it. In pixels of a page: */
#define HANDLE_X (400 - PAGE_X)
#define HANDLE_BOTTOM (60 - PAGE_Y)

/* Covers everything. */
lv_obj_t *whole_page(void);
/* Leaves room for the two strips. */
lv_obj_t *page(void);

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

lv_obj_t *home_make(void);
void home_fill(const ScreenLook *look, bool lit);
lv_obj_t *settings_make(void);
void settings_fill(const ScreenLook *look, bool lit);
lv_obj_t *wifi_make(void);
void wifi_fill(const ScreenLook *look, bool lit);
lv_obj_t *part_make(void);
void part_fill(const ScreenLook *look, bool lit);
lv_obj_t *practice_make(void);
void practice_fill(const ScreenLook *look, bool lit);
lv_obj_t *pick_make(void);
void pick_fill(const ScreenLook *look, bool lit);
lv_obj_t *timer_make(void);
void timer_fill(const ScreenLook *look, bool lit);
lv_obj_t *times_make(void);
void times_fill(const ScreenLook *look, bool lit);
lv_obj_t *play_make(void);
void play_fill(const ScreenLook *look, bool lit);
lv_obj_t *patterns_make(void);
void patterns_fill(const ScreenLook *look, bool lit);
lv_obj_t *famous_make(void);
void famous_fill(const ScreenLook *look, bool lit);
lv_obj_t *shown_make(void);
void shown_fill(const ScreenLook *look, bool lit);
/* The timer's page as well, against somebody's solve. */
lv_obj_t *beat_make(void);
lv_obj_t *race_make(void);
void race_fill(const ScreenLook *look, bool lit);
lv_obj_t *puppet_make(void);
void puppet_fill(const ScreenLook *look, bool lit);
lv_obj_t *yourself_make(void);
void yourself_fill(const ScreenLook *look, bool lit);
lv_obj_t *duel_make(void);
void duel_fill(const ScreenLook *look, bool lit);
/* Which player's half of the screen this is, and whether it's on the area with their time. */
uint8_t duel_half(int32_t x);
bool duel_on_clock(int32_t x, int32_t y);
lv_obj_t *idle_make(void);
void idle_fill(const ScreenLook *look, bool lit);
void idle_move(uint64_t now);

/* The two strips, around every page that has a place. */
void frame_make(lv_obj_t *parent);
void frame_fill(const ScreenLook *look);

/* A bar for each part of a solve, from the splits of the look. */
#define BARS_H 186
void bars_fill(const ScreenLook *look, lv_obj_t *parent, int32_t left, int32_t width);

/* A list of any length. It has only as many items as fit into its area and a few more, and gives each of them the
 * next row that comes into view. */
#define MOST_ITEMS 20
typedef struct {
    /* Which list, and whether it goes sideways instead of down. */
    ScreenList list;
    bool sideways;
    /* So many items side by side, each of this size. */
    int32_t lanes, w, h;
    /* Items after the last one of the list, such as a button for a new one. */
    int32_t extra;
    /* Something after all of them, or NULL. It has to be made in `area`, for a list that goes down. */
    lv_obj_t *tail;
    lv_obj_t *(*make)(lv_obj_t *parent);
    /* `row` is NULL while it isn't here, and for an extra item. */
    void (*fill)(lv_obj_t *item, const ScreenRow *row, uint16_t index, const ScreenLook *look);

    lv_obj_t *area, *end;
    /* Of the area, along the list. */
    int32_t room;
    /* How many are in use, of those that were made. */
    int items, made;
    lv_obj_t *item[MOST_ITEMS];
    /* What the page showed last. */
    ScreenListState shown;
    const ScreenLook *look;
} Shelf;

void shelf_make(Shelf *s, lv_obj_t *root, int32_t x, int32_t y, int32_t w, int32_t h);
/* Changes the lanes of a list that goes down, and starts it from the top. The items keep their size. */
void shelf_arrange(Shelf *s, int32_t lanes, int32_t w, int32_t y, int32_t h);
void shelf_fill(Shelf *s, ScreenListState now, const ScreenLook *look);

#endif
