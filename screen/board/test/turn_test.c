/* Runs on the computer that builds the program. */
#undef NDEBUG
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

#include "../main/turn.h"

static uint16_t frame[PANEL_HEIGHT * PANEL_WIDTH];
static uint16_t part[800 * 48];

static uint16_t color(int x, int y) { return (uint16_t)(x * 31 + y * 7 + 1); }

int main(void) {
    for (int other = 0; other < 2; other++) {
        /* In pieces of odd sizes, as LVGL sends them. */
        for (int y = 0; y < 480; y += 47) {
            for (int x = 0; x < 800; x += 313) {
                int w = 800 - x < 313 ? 800 - x : 313, h = 480 - y < 47 ? 480 - y : 47;
                for (int j = 0; j < h; j++) {
                    for (int i = 0; i < w; i++) part[j * w + i] = color(x + i, y + j);
                }
                turn_part(frame, part, (Point){x, y}, w, h, other);
            }
        }
        for (int y = 0; y < 480; y++) {
            for (int x = 0; x < 800; x++) {
                Point p = to_panel((Point){x, y}, other);
                assert(p.x >= 0 && p.x < PANEL_WIDTH && p.y >= 0 && p.y < PANEL_HEIGHT);
                assert(frame[p.y * PANEL_WIDTH + p.x] == color(x, y));
                Point back = to_picture(p, other);
                assert(back.x == x && back.y == y);
            }
        }
    }
    /* The top left of the picture is at the panel's lower left, and its top right at the upper left. */
    Point left = to_panel((Point){0, 0}, false), right = to_panel((Point){799, 0}, false);
    assert(left.x == 0 && left.y == 799 && right.x == 0 && right.y == 0);
    puts("turn: ok");
    return 0;
}
