/* Which finger is which, from what the GT911 touch controller reports. */
#ifndef FINGERS_H
#define FINGERS_H

#include <stdbool.h>
#include <stdint.h>

/* The controller's report of one finger: a number that it keeps until it lifts, then x and y with the low byte
 * first, and three bytes that say nothing here. */
#define REPORT 8

/* `finger` counts from 0, in the order in which they came down. The place is in the panel's own pixels. */
typedef void (*FingerMoved)(uint64_t now, int finger, bool down, int x, int y);

/* The controller reports these `count` fingers now, and no others. */
void fingers_follow(uint64_t now, const uint8_t *reports, int count, FingerMoved moved);
bool fingers_any(void);
/* All are gone, and nobody hears of it. */
void fingers_forget(void);

#endif
