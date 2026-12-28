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

/* Bright, or turned down. Changes slowly. */
void panel_light(bool bright);

#endif
