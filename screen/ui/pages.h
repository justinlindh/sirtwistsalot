/* One function per page makes its parts, and one fills them in. */
#ifndef PAGES_H
#define PAGES_H

#include "parts.h"

typedef struct {
    lv_obj_t *(*make)(void);
    /* `lit` is false in the dark half of a blink. May be NULL if nothing on the page changes. */
    void (*fill)(const ScreenLook *look, bool lit);
    /* For what moves by itself. Called all the time while the page is up. May be NULL. */
    void (*move)(uint64_t now);
} Page;

/* The pages by number, up to and with SCREEN_PAGE_CONNECT. */
#define PAGES (SCREEN_PAGE_CONNECT + 1)
extern const Page pages[PAGES];

/* Covers any page. */
lv_obj_t *notice_make(lv_obj_t *parent);
void notice_fill(const ScreenLook *look);

#endif
