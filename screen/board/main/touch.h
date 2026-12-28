/* The GT911 touch controller. Without it the pages still show. */
#ifndef TOUCH_H
#define TOUCH_H

#include <stdint.h>

void touch_start(void);

/* Looks for a finger and tells the pages. Call it about every 10 ms. */
void touch_run(uint64_t now);

#endif
