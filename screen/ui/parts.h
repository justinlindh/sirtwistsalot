/* Colors, fonts and the few kinds of things that all pages are made of. */
#ifndef PARTS_H
#define PARTS_H

#include "lvgl.h"
#include "screen_core.h"

/* The nearest color that the panel can show. LVGL alone rounds down, which gives dark grays a green tint. */
lv_color_t tone(uint32_t rgb);

/* The web page's colors. */
#define GROUND tone(0x1a1917)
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
#define WARNING tone(0xf7d02c)

/* The stickers as up, right, front, down, left and back, and one that isn't known. */
extern const uint32_t STICKERS[7];

/* A button's smallest side. 12 mm are just under 102 pixels here. */
#define TOUCH 104
#define MARGIN 16
#define GAP 12

/* Wide and heavy like the web page's titles, or plain. The numbers are heights in pixels. */
typedef enum {
    WIDE_160,
    WIDE_104,
    WIDE_72,
    WIDE_60,
    WIDE_44,
    WIDE_36,
    WIDE_30,
    WIDE_26,
    TEXT_30,
    TEXT_26,
    TEXT_24,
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
/* Does `act` when tapped. */
lv_obj_t *button(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, int32_t h, Kind kind, ScreenAct act);
/* The same with a text in the middle. */
lv_obj_t *text_button(lv_obj_t *parent, int32_t x, int32_t y, int32_t w, int32_t h, Kind kind, ScreenAct act,
                      Font f, const char *text);
/* The entry of a list that a button stands for. */
void set_entry(lv_obj_t *button, uint16_t revision, uint8_t index);
void logo(lv_obj_t *parent, int32_t x, int32_t y, bool large);

/* These change only what is different, so that nothing is drawn in vain. */
void set_text(lv_obj_t *label, const char *text);
void set_font(lv_obj_t *label, Font f);
void set_shown(lv_obj_t *obj, bool shown);
void set_enabled(lv_obj_t *button, bool enabled);
/* The one that is in use, among several to choose from. */
void set_marked(lv_obj_t *obj, bool marked);
/* Takes the first of `n` fonts, from large to small, with which the text isn't taller than `height`. */
void fit_text(lv_obj_t *label, const char *text, int32_t width, int32_t height, const Font *fonts, int n);

lv_color_t ring_color(const ScreenLook *look, bool lit);

static inline const char *str(const uint8_t *text) { return (const char *)text; }

#endif
