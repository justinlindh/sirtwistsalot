/* The picture and its light. */
#ifndef PANEL_H
#define PANEL_H

#include <stdbool.h>

#include "sdkconfig.h"

#ifdef CONFIG_SCREEN_TURNED
#define TURNED true
#else
#define TURNED false
#endif

/* Switches the panel on, still dark, and gives LVGL a display on it. */
void panel_start(void);

/* How bright it is to look, from 0 to 100. Changes slowly. */
void panel_light(int percent);

#endif
