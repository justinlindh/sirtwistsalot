/* The place for a new program, and the way back to the old one. */
#ifndef PROGRAM_H
#define PROGRAM_H

#include <stdint.h>

/* Lets the Pi update this program. Call it after ui_start. */
void program_start(uint64_t now);

#endif
