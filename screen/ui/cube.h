/* A cube in three dimensions, drawn into a picture in memory. It knows nothing of LVGL. */
#ifndef CUBE_H
#define CUBE_H

#include <stdbool.h>
#include <stdint.h>

/* The picture is a square, of this many pixels at most on each side. The cube just fits into it at any turn,
 * while it tilts from the low to the high limit. */
#define CUBE_SIZE 344
#define CUBE_TILT_LOW 0.29f
#define CUBE_TILT_HIGH 0.63f

typedef struct {
    /* As red, green and blue from 0 to 255 each. */
    uint32_t ground, body;
    /* With 1 the cube fills the picture. A side that turns needs more room, so then it's less. */
    float scale;
    /* Of each sticker, face by face in the usual order: up, right, front, down, left, back. */
    uint32_t stickers[54];
} CubeColors;

/* Draws all of the picture, `size` pixels wide and high, in RGB565. `turn` is around the upright axis, `tilt` towards the viewer, both in
 * radians. Each side may still have to turn clockwise by so many degrees, until its stickers are where `colors` has
 * them. That is for one side, or for two opposite ones. NULL if all stand still. */
void cube_draw(uint16_t *picture, int size, const CubeColors *colors, float turn, float tilt, const int16_t behind[6]);

#endif
