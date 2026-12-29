/* The touchscreen's pages. The board and the browser each bring a display, and pass on touches and time.
 *
 * Everything here runs in one task, which also calls the core in screen_core.h. `now` is in milliseconds and
 * must not go back. */
#ifndef UI_H
#define UI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define UI_WIDTH 800
#define UI_HEIGHT 480

/* How tall the smallest letters are, in pixels. Another size counts if it's set before ui_start. */
extern int32_t ui_small_letters;

/* Each program brings this. Room for a large picture that stays, or NULL if there is none to spare. The page then
 * goes without the picture. */
void *ui_picture(size_t bytes);

/* Call this once, after lv_init and after creating the display. See screen_start for the rest. */
void ui_start(uint64_t now, const char *version, uint16_t chip);

/* Call this often, about as often as pictures are to change. It runs the core and LVGL. */
void ui_run(uint64_t now);

/* So many fingers count at the same time. All but the first only mean something in a duel. */
#define UI_FINGERS 2

/* Whenever a finger comes down, moves or lifts, in pixels of the page as it is read. The first one is 0. */
void ui_touch(uint64_t now, int finger, bool down, int32_t x, int32_t y);

/* The fingers are gone without having lifted, so nothing counts as tapped. */
void ui_touch_lost(uint64_t now);

/* How bright the panel is to look, from 0 to 100. */
int ui_light(void);

#endif
