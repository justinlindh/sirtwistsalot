/* Colors, fonts and the few kinds of things that all pages are made of. */
#ifndef PARTS_H
#define PARTS_H

#include "lvgl.h"
#include "screen_core.h"

/* The nearest color that the panel can show. LVGL alone rounds down, which gives dark grays a green tint. */
lv_color_t tone(uint32_t rgb);

/* The web page's colors. */
#define GROUND_RGB 0x1a1917
#define GROUND tone(GROUND_RGB)
#define BASE tone(0x100f0e)
#define RAISED tone(0x262421)
#define PRESSED tone(0x33302f)
#define LINE tone(0x3b3939)
#define EDGE tone(0x7d766b)
#define INK tone(0xf3eee4)
#define MUTED tone(0xb5aea2)
#define OFF tone(0x918a7e)
#define ACCENT tone(0xf0752b)
#define ACCENT_PRESSED tone(0xff8a42)
#define ON_ACCENT tone(0x17110b)
#define TROUBLE tone(0xff6a5e)
#define STOP tone(0xc62a21)
#define STOP_PRESSED tone(0xd93a30)
#define GOOD tone(0x45d287)
#define WARNING tone(0xffc247)
/* On a light ground. */
#define ACCENT_DARK tone(0xa8430c)

/* The stickers as up, right, front, down, left and back, and one that isn't known. */
extern const uint32_t STICKERS[7];

/* A button's smallest side, just under 12 mm. */
#define TOUCH 100

/* The height of the smallest letters. Every page works with up to 22, which the tests try. */
#define SMALL_LETTERS 18

/* Wide and heavy like the web page's titles, or plain. The numbers are heights in pixels. */
typedef enum {
    WIDE_160,
    WIDE_112,
    WIDE_84,
    WIDE_58,
    WIDE_44,
    WIDE_36,
    WIDE_28,
    WIDE_24,
    TEXT_30,
    TEXT_26,
    TEXT_21,
    TEXT_SMALL,
    FONTS,
} Font;

typedef enum { PLAIN, MAIN, DANGER } Kind;

void parts_start(void);

/* An empty box. It takes no touches and doesn't scroll. */
lv_obj_t *box(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, int32_t h);
/* A column as tall as its contents, `gap` apart. */
lv_obj_t *column(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, int32_t gap);
/* Text that wraps at width `w`, or stays in one line if that is 0. */
lv_obj_t *label(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, Font f, lv_color_t color, const char *text);
/* The same in the color of what it is in, for buttons, whose color changes. */
lv_obj_t *words(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, Font f, const char *text);
/* Does `act` when tapped. */
lv_obj_t *button(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, int32_t h, Kind kind, ScreenAct act);
/* The same with a text in the middle. */
lv_obj_t *text_button(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, int32_t h, Kind kind, ScreenAct act,
                      Font f, const char *text);
/* The entry of a list that a button stands for. */
void set_entry(lv_obj_t *button, uint16_t revision, uint16_t index);
void set_act(lv_obj_t *button, ScreenAct act);
void logo(lv_obj_t *parent, int32_t x, int32_t y, bool large);
/* Fills it with a color. */
void paint(lv_obj_t *obj, lv_color_t color, int32_t radius);

/* Drawn with lines, in the text color of what they are in. */
typedef enum { ICON_HOME, ICON_PRACTICE, ICON_TIMER, ICON_PLAY, ICON_SETTINGS, ICON_CUBE, ICON_MAT, ICON_BACK, ICON_SHOWS } Icon;
lv_obj_t *icon(lv_obj_t *parent, int32_t x, int32_t y, int32_t size, Icon which);

/* The cube in three dimensions, as it stands. */
typedef struct {
    lv_obj_t *canvas;
    uint16_t *picture;
    int32_t size;
    uint32_t ground;
    float scale;
    uint8_t shown[54];
    int16_t behind[6];
    bool drawn;
} CubeView;
void cube_view_make(CubeView *v, lv_obj_t *parent, int32_t x, int32_t y, int32_t size);
/* `known` is NULL if the cube isn't. For `behind` see the look. */
void cube_view_show(CubeView *v, const uint8_t known[54], const int16_t behind[6]);
/* The cube that the page is about. */
void cube_view_fill(CubeView *v, const ScreenLook *look);

/* One side of a cube, flat, with colors as in STICKERS. */
lv_obj_t *stickers_make(lv_obj_t *parent, int32_t size);
void stickers_show(lv_obj_t *obj, const uint8_t colors[9]);

/* These change only what is different, so that nothing is drawn in vain. */
void set_text(lv_obj_t *label, const char *text);
void set_font(lv_obj_t *label, Font f);
void set_shown(lv_obj_t *obj, bool shown);
void set_enabled(lv_obj_t *button, bool enabled);
void set_color(lv_obj_t *obj, lv_color_t color);
void set_ground(lv_obj_t *obj, lv_color_t color);
/* The one that is in use, among several to choose from. */
void set_marked(lv_obj_t *button, bool marked);
/* Takes the first of `n` fonts, from large to small, with which the text isn't taller than `height`. */
void fit_text(lv_obj_t *label, const char *text, int32_t width, int32_t height, const Font *fonts, int n);

lv_color_t ring_color(const ScreenLook *look, bool lit);

static inline const char *str(const uint8_t *text) { return (const char *)text; }

#endif
