/* Runs on the computer that builds the program. */
#undef NDEBUG
#include <assert.h>
#include <stdio.h>
#include <string.h>

#include "../main/fingers.h"

static char heard[200];

static void moved(uint64_t now, int finger, bool down, int x, int y) {
    (void)now;
    size_t at = strlen(heard);
    snprintf(heard + at, sizeof heard - at, "%d%s%d,%d ", finger, down ? "@" : "-", x, y);
}

/* Reports fingers as number, x, y. */
static void report(int count, const int (*fingers)[3], const char *expected) {
    uint8_t bytes[5 * REPORT] = {0};
    for (int i = 0; i < count; i++) {
        uint8_t *one = bytes + i * REPORT;
        one[0] = (uint8_t)fingers[i][0];
        one[1] = (uint8_t)fingers[i][1];
        one[2] = (uint8_t)(fingers[i][1] >> 8);
        one[3] = (uint8_t)fingers[i][2];
        one[4] = (uint8_t)(fingers[i][2] >> 8);
    }
    heard[0] = 0;
    fingers_follow(0, bytes, count, moved);
    if (strcmp(heard, expected) != 0) printf("heard \"%s\" instead of \"%s\"\n", heard, expected);
    assert(strcmp(heard, expected) == 0);
}

int main(void) {
    report(1, (const int[][3]){{0, 100, 700}}, "0@100,700 ");
    report(2, (const int[][3]){{0, 101, 700}, {1, 300, 20}}, "0@101,700 1@300,20 ");
    /* The first one lifts, and the other one stays the second. */
    report(1, (const int[][3]){{1, 301, 20}}, "0-101,700 1@301,20 ");
    /* Another finger with the same number as the first one had. */
    report(2, (const int[][3]){{0, 5, 6}, {1, 301, 20}}, "0@5,6 1@301,20 ");
    /* One lifts and another one comes down between two reports. */
    report(2, (const int[][3]){{0, 5, 6}, {2, 7, 8}}, "1-301,20 0@5,6 1@7,8 ");
    /* A third one means nothing. */
    report(3, (const int[][3]){{0, 5, 6}, {2, 7, 8}, {3, 9, 9}}, "0@5,6 1@7,8 ");
    assert(fingers_any());
    report(0, NULL, "0-5,6 1-7,8 ");
    assert(!fingers_any());
    report(0, NULL, "");
    report(1, (const int[][3]){{0, 1, 2}}, "0@1,2 ");
    fingers_forget();
    report(0, NULL, "");
    puts("fingers: ok");
    return 0;
}
