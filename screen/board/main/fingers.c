#include "fingers.h"

#include <string.h>

#define FINGERS 2

static struct {
    bool down;
    uint8_t number;
    int x, y;
} fingers[FINGERS];

/* The one with this number, or -1. */
static int find(uint8_t number) {
    for (int i = 0; i < FINGERS; i++) {
        if (fingers[i].down && fingers[i].number == number) return i;
    }
    return -1;
}

static int find_free(void) {
    for (int i = 0; i < FINGERS; i++) {
        if (!fingers[i].down) return i;
    }
    return -1;
}

void fingers_follow(uint64_t now, const uint8_t *reports, int count, FingerMoved moved) {
    /* First those that have lifted, since a new one may take their place. */
    for (int i = 0; i < FINGERS; i++) {
        bool there = false;
        for (int n = 0; n < count; n++) there |= reports[n * REPORT] == fingers[i].number;
        if (!fingers[i].down || there) continue;
        fingers[i].down = false;
        moved(now, i, false, fingers[i].x, fingers[i].y);
    }
    for (int n = 0; n < count; n++) {
        const uint8_t *one = reports + n * REPORT;
        int i = find(one[0]);
        if (i < 0) i = find_free();
        if (i < 0) continue;
        fingers[i].down = true;
        fingers[i].number = one[0];
        fingers[i].x = one[1] | one[2] << 8;
        fingers[i].y = one[3] | one[4] << 8;
        moved(now, i, true, fingers[i].x, fingers[i].y);
    }
}

bool fingers_any(void) {
    for (int i = 0; i < FINGERS; i++) {
        if (fingers[i].down) return true;
    }
    return false;
}

void fingers_forget(void) { memset(fingers, 0, sizeof fingers); }
