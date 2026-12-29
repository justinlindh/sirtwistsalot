#include "cube.h"

#include <math.h>
#include <stdbool.h>
#include <string.h>

/* The cube reaches from -1 to 1 on each axis: x to the right, y up, z to the viewer. */
#define EYE 6.5f
/* From above, more of the cube is below its middle than over it. */
#define ZOOM 1.935f
#define MIDDLE_Y 0.458f
/* Half a sticker, and what its round corners take off. */
#define STICKER 0.295f
#define ROUND 0.085f
#define CORNER_POINTS 3
#define MOST_POINTS (4 * CORNER_POINTS)

/* Each row of pixels is looked at this many times, for smooth edges. */
#define LOOKS 4
#define LOOKS_ALL (CUBE_SIZE * LOOKS)
/* Places in a row are counted in parts of a pixel. */
#define ONE 256

typedef struct {
    float x, y, z;
} Vec;

typedef struct {
    float x, y;
} Spot;

static Vec along(Vec a, Vec b, float by) { return (Vec){a.x + b.x * by, a.y + b.y * by, a.z + b.z * by}; }

static uint16_t to_565(uint32_t rgb, float light) {
    int r = (int)((float)(rgb >> 16 & 255) * light * 31 / 255 + 0.5f);
    int g = (int)((float)(rgb >> 8 & 255) * light * 63 / 255 + 0.5f);
    int b = (int)((float)(rgb & 255) * light * 31 / 255 + 0.5f);
    return (uint16_t)((r > 31 ? 31 : r) << 11 | (g > 63 ? 63 : g) << 5 | (b > 31 ? 31 : b));
}

/* `part` of `over` is from 0 to 32. */
static uint16_t blend(uint16_t under, uint16_t over, uint32_t part) {
    const uint32_t MASK = 0x07e0f81f;
    uint32_t u = (under | (uint32_t)under << 16) & MASK, o = (over | (uint32_t)over << 16) & MASK;
    uint32_t mixed = (u + ((o - u) * part >> 5)) & MASK;
    return (uint16_t)(mixed | mixed >> 16);
}

/* Two pixels at a time, since most of the work is here. */
static void paint(uint16_t *from, const uint16_t *end, uint16_t color) {
    typedef uint32_t __attribute__((may_alias)) Pair;
    if (from < end && (uintptr_t)from % sizeof(Pair) != 0) *from++ = color;
    Pair pair = color | (uint32_t)color << 16;
    for (; end - from >= 8; from += 8) {
        Pair *pairs = (Pair *)from;
        pairs[0] = pair;
        pairs[1] = pair;
        pairs[2] = pair;
        pairs[3] = pair;
    }
    while (from < end) *from++ = color;
}

/* Fills a shape without dents. */
static void fill(uint16_t *picture, int size, const Spot *points, int n, uint16_t color) {
    static int32_t left[LOOKS_ALL], right[LOOKS_ALL];
    float top = points[0].y, bottom = top;
    for (int i = 1; i < n; i++) {
        top = fminf(top, points[i].y);
        bottom = fmaxf(bottom, points[i].y);
    }
    int first = (int)fmaxf(ceilf(top * LOOKS - 0.5f), 0);
    int end = (int)fminf(ceilf(bottom * LOOKS - 0.5f), (float)(size * LOOKS));
    if (first >= end) return;
    int first_row = first / LOOKS, end_row = (end + LOOKS - 1) / LOOKS;
    for (int look = first_row * LOOKS; look < end_row * LOOKS; look++) {
        left[look] = size * ONE;
        right[look] = 0;
    }
    for (int i = 0; i < n; i++) {
        Spot a = points[i], b = points[(i + 1) % n];
        if (a.y > b.y) {
            Spot other = a;
            a = b;
            b = other;
        }
        int from = (int)fmaxf(ceilf(a.y * LOOKS - 0.5f), 0);
        int to = (int)fminf(ceilf(b.y * LOOKS - 0.5f), (float)(size * LOOKS));
        if (from >= to) continue;
        float slope = (b.x - a.x) / (b.y - a.y);
        /* With 8 more bits, since the steps add up. */
        int32_t x = (int32_t)((a.x + (((float)from + 0.5f) / LOOKS - a.y) * slope) * ONE * 256);
        int32_t step = (int32_t)(slope * ONE * 256 / LOOKS);
        for (int look = from; look < to; look++, x += step) {
            int32_t at = x >> 8;
            if (at < left[look]) left[look] = at < 0 ? 0 : at;
            if (at > right[look]) right[look] = at > size * ONE ? size * ONE : at;
        }
    }
    for (int row = first_row; row < end_row; row++) {
        const int32_t *l = left + row * LOOKS, *r = right + row * LOOKS;
        int32_t outer_left = l[0], inner_left = l[0], outer_right = r[0], inner_right = r[0];
        for (int i = 1; i < LOOKS; i++) {
            if (l[i] < outer_left) outer_left = l[i];
            if (l[i] > inner_left) inner_left = l[i];
            if (r[i] > outer_right) outer_right = r[i];
            if (r[i] < inner_right) inner_right = r[i];
        }
        uint16_t *pixels = picture + row * size;
        int x = outer_left / ONE, stop = (outer_right + ONE - 1) / ONE;
        int full = (inner_left + ONE - 1) / ONE, full_end = inner_right / ONE;
        while (x < stop) {
            if (x == full && full < full_end) {
                paint(pixels + x, pixels + full_end, color);
                x = full_end;
                continue;
            }
            int32_t covered = 0;
            for (int i = 0; i < LOOKS; i++) {
                int32_t a = l[i] > x * ONE ? l[i] : x * ONE, b = r[i] < (x + 1) * ONE ? r[i] : (x + 1) * ONE;
                if (b > a) covered += b - a;
            }
            pixels[x] = blend(pixels[x], color, (uint32_t)(covered * 32 / (LOOKS * ONE)));
            x++;
        }
    }
}

typedef struct {
    float sin_turn, cos_turn, sin_tilt, cos_tilt, size, zoom;
} View;

static Vec turned(const View *v, Vec p) {
    float x = p.x * v->cos_turn + p.z * v->sin_turn, z = p.z * v->cos_turn - p.x * v->sin_turn;
    return (Vec){x, p.y * v->cos_tilt - z * v->sin_tilt, p.y * v->sin_tilt + z * v->cos_tilt};
}

static Spot seen(const View *v, Vec p) {
    float scale = v->zoom / (EYE - p.z);
    return (Spot){v->size * 0.5f + p.x * scale, v->size * MIDDLE_Y - p.y * scale};
}

/* Which way each face looks, and where its columns and its rows go. */
static const struct {
    Vec out, columns, rows;
} FACES[6] = {
    {{0, 1, 0}, {1, 0, 0}, {0, 0, 1}},   {{1, 0, 0}, {0, 0, -1}, {0, -1, 0}},  {{0, 0, 1}, {1, 0, 0}, {0, -1, 0}},
    {{0, -1, 0}, {1, 0, 0}, {0, 0, -1}}, {{-1, 0, 0}, {0, 0, 1}, {0, -1, 0}}, {{0, 0, -1}, {-1, 0, 0}, {0, -1, 0}},
};
static const Spot CORNERS[4] = {{-1, -1}, {1, -1}, {1, 1}, {-1, 1}};

static float dot(Vec a, Vec b) { return a.x * b.x + a.y * b.y + a.z * b.z; }

/* Around `axis`, which has a length of 1, counterclockwise for whoever looks against it. */
static Vec around(Vec p, Vec axis, float sine, float cosine) {
    Vec across = {axis.y * p.z - axis.z * p.y, axis.z * p.x - axis.x * p.z, axis.x * p.y - axis.y * p.x};
    Vec still = {axis.x * dot(axis, p), axis.y * dot(axis, p), axis.z * dot(axis, p)};
    return along(along(still, along(p, still, -1), cosine), across, sine);
}

/* A slice of the cube, from `low` to `high` along `axis`, turned around that. The whole cube is one from -1 to 1. */
typedef struct {
    const View *view;
    Vec axis;
    float low, high, sine, cosine;
} Slice;

static Vec placed(const Slice *s, Vec p) { return turned(s->view, around(p, s->axis, s->sine, s->cosine)); }

static void draw_slice(uint16_t *picture, int size, const CubeColors *colors, const Slice *s) {
    /* From above, a little from the left. */
    static const Vec LIGHT = {-0.36f, 0.62f, 0.70f};
    /* A round corner, as parts of what it takes off. */
    static const Spot BEND[CORNER_POINTS] = {{1, 0}, {0.29f, 0.29f}, {0, 1}};

    for (int f = 0; f < 6; f++) {
        Vec out = FACES[f].out, columns = FACES[f].columns, rows = FACES[f].rows;
        float facing = dot(out, s->axis);
        /* Faces across the axis lie at one of the slice's ends. Of the others only a strip belongs to it. */
        float end = facing > 0.5f ? s->high : facing < -0.5f ? -s->low : 1;
        Vec middle = along((Vec){0, 0, 0}, out, end);
        float by_column = 1, by_row = 1;
        if (end == 1 && fabsf(facing) < 0.5f) {
            middle = along(middle, s->axis, (s->low + s->high) / 2);
            float half = (s->high - s->low) / 2;
            if (fabsf(dot(columns, s->axis)) > 0.5f) by_column = half;
            else by_row = half;
        }
        Vec looks = placed(s, out), at = placed(s, middle);
        if (looks.z * EYE - dot(looks, at) <= 0) continue;

        Spot points[MOST_POINTS];
        for (int i = 0; i < 4; i++) {
            Vec corner = along(along(middle, columns, CORNERS[i].x * by_column), rows, CORNERS[i].y * by_row);
            points[i] = seen(s->view, placed(s, corner));
        }
        fill(picture, size, points, 4, to_565(colors->body, 1));
        /* Inside there are no stickers. */
        if (end < 1) continue;
        float shine = dot(looks, LIGHT);
        float light = 0.70f + 0.34f * (shine > 0 ? shine : 0);
        for (int n = 0; n < 9; n++) {
            Vec spot = along(along(out, columns, (float)(n % 3 - 1) * 2 / 3), rows, (float)(n / 3 - 1) * 2 / 3);
            float where = dot(spot, s->axis);
            if (where < s->low - 0.01f || where > s->high + 0.01f) continue;
            for (int i = 0; i < MOST_POINTS; i++) {
                Spot corner = CORNERS[i / CORNER_POINTS];
                /* Every second corner is gone round the other way, so that the points follow each other. */
                int k = i % CORNER_POINTS;
                Spot bend = BEND[i / CORNER_POINTS % 2 ? k : CORNER_POINTS - 1 - k];
                Vec point = along(along(spot, columns, corner.x * (STICKER - bend.x * ROUND)), rows,
                                  corner.y * (STICKER - bend.y * ROUND));
                points[i] = seen(s->view, placed(s, point));
            }
            fill(picture, size, points, MOST_POINTS, to_565(colors->stickers[f * 9 + n], light));
        }
    }
}

void cube_draw(uint16_t *picture, int size, const CubeColors *colors, float turn, float tilt, const int16_t behind[6]) {
    paint(picture, picture + size * size, to_565(colors->ground, 1));
    View view = {sinf(turn), cosf(turn), sinf(tilt), cosf(tilt), (float)size, (float)size * ZOOM * colors->scale};
    int face = 0;
    while (behind && face < 6 && behind[face] == 0) face++;
    if (!behind || face == 6) {
        Slice whole = {&view, FACES[0].out, -1, 1, 0, 1};
        draw_slice(picture, size, colors, &whole);
        return;
    }
    /* Three slices along the axis. What is farther from the eye comes first. */
    Vec axis = FACES[face % 3].out;
    float eye = turned(&view, axis).z * EYE;
    static const int8_t ORDERS[3][3] = {{-1, 0, 1}, {1, 0, -1}, {-1, 1, 0}};
    const int8_t *order = ORDERS[eye > 1.0f / 3 ? 0 : eye < -1.0f / 3 ? 1 : 2];
    for (int i = 0; i < 3; i++) {
        int k = order[i];
        /* Around the other end of the axis it goes the other way. */
        float degrees = k > 0 ? behind[face % 3] : k < 0 ? -behind[face % 3 + 3] : 0;
        float angle = degrees * 0.017453293f;
        Slice slice = {&view, axis, (float)(2 * k - 1) / 3, (float)(2 * k + 1) / 3, sinf(angle), cosf(angle)};
        draw_slice(picture, size, colors, &slice);
    }
}
