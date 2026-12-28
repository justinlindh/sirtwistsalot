/* The panel stands upright, with its lower edge at the USB sockets. The picture lies on its side, with the
 * 40-pin socket at the top, so the panel's lower edge is on the left. */
#ifndef TURN_H
#define TURN_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define PANEL_WIDTH 480
#define PANEL_HEIGHT 800

typedef struct {
    int32_t x, y;
} Point;

/* Where a point of the picture is on the panel. `other` is for a panel mounted the other way up. */
static inline Point to_panel(Point p, bool other) {
    return other ? (Point){PANEL_WIDTH - 1 - p.y, p.x} : (Point){p.y, PANEL_HEIGHT - 1 - p.x};
}

/* Where a point of the panel is in the picture. */
static inline Point to_picture(Point p, bool other) {
    return other ? (Point){p.y, PANEL_WIDTH - 1 - p.x} : (Point){PANEL_HEIGHT - 1 - p.y, p.x};
}

/* Copies a part of the picture, `w` by `h` with its corner at `at`, to its place in a frame of the panel. */
static inline void turn_part(uint16_t *frame, const uint16_t *part, Point at, int32_t w, int32_t h, bool other) {
    for (int32_t x = 0; x < w; x++) {
        /* A column of the picture is a row of the panel, so the frame is written in order. */
        Point start = to_panel((Point){at.x + x, at.y}, other);
        uint16_t *to = frame + (size_t)start.y * PANEL_WIDTH + start.x;
        const uint16_t *from = part + x;
        int step = other ? -1 : 1;
        for (int32_t y = 0; y < h; y++, to += step, from += w) *to = *from;
    }
}

#endif
