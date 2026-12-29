/* Speed mats and smart cubes: a small sign for each, and the notice when one comes or is lost. */
#include "pages.h"

#define SIGN 30
#define NEWS_X (MARGIN + TOUCH + GAP)
#define NEWS_Y 5
#define NEWS_W 262
#define NEWS_H 62
#define NEWS_HOME_H 70
#define NEWS_SIGN_W 52

static void fill(lv_obj_t *obj, lv_color_t color, int32_t radius) {
    lv_obj_set_style_bg_color(obj, color, 0);
    lv_obj_set_style_bg_opa(obj, LV_OPA_COVER, 0);
    lv_obj_set_style_radius(obj, radius, 0);
}

/* A mat from above: two pads with the display between them. */
static lv_obj_t *mat_sign(lv_obj_t *parent) {
    lv_obj_t *sign = box(parent, 0, 0, 40, SIGN);
    lv_obj_t *mat = box(sign, 0, 5, 40, 20);
    fill(mat, tone(0x2f6db0), 5);
    fill(box(mat, 3, 4, 10, 12), WARNING, 3);
    fill(box(mat, 27, 4, 10, 12), WARNING, 3);
    fill(box(mat, 16, 6, 8, 8), INK, 1);
    return sign;
}

/* One side of a cube. */
static lv_obj_t *cube_sign(lv_obj_t *parent) {
    static const uint8_t COLORS[9] = {1, 0, 2, 3, 2, 5, 0, 4, 1};
    lv_obj_t *sign = box(parent, 0, 0, SIGN, SIGN);
    fill(sign, BASE, 3);
    for (int i = 0; i < 9; i++) fill(box(sign, 1 + i % 3 * 10, 1 + i / 3 * 10, 8, 8), tone(STICKERS[COLORS[i]]), 2);
    return sign;
}

static struct {
    lv_obj_t *mats[2], *cube, *battery;
} signs;

lv_obj_t *signs_make(lv_obj_t *parent) {
    lv_obj_t *root = box(parent, UI_WIDTH - MARGIN - 144, 0, 144, SIGN);
    lv_obj_set_flex_flow(root, LV_FLEX_FLOW_ROW);
    lv_obj_set_flex_align(root, LV_FLEX_ALIGN_END, LV_FLEX_ALIGN_CENTER, LV_FLEX_ALIGN_CENTER);
    lv_obj_set_style_pad_column(root, 6, 0);
    for (int i = 0; i < 2; i++) signs.mats[i] = mat_sign(root);
    signs.cube = cube_sign(root);
    signs.battery = label(root, 0, 0, 0, TEXT_24, MUTED, "");
    return root;
}

void signs_fill(lv_obj_t *root, const ScreenLook *look) {
    bool any = look->mats > 0 || look->has_smart_cube;
    set_shown(root, look->signs && any);
    if (!look->signs || !any) return;
    /* The mark of the mock is in the same corner of Home. */
    lv_obj_set_y(root, look->page == SCREEN_PAGE_HOME && look->mock ? 62 : 18);
    for (int i = 0; i < 2; i++) set_shown(signs.mats[i], i < look->mats);
    set_shown(signs.cube, look->has_smart_cube);
    char text[8] = "";
    /* With two mats there is only room for the battery if it's worth a look. */
    bool room = look->mats < 2 || look->cube_battery_low;
    if (look->has_smart_cube && look->cube_battery >= 0 && room) {
        lv_snprintf(text, sizeof text, "%d%%", look->cube_battery);
    }
    set_shown(signs.mats[1], look->mats > 1 && !(look->has_smart_cube && look->cube_battery_low));
    set_text(signs.battery, text);
    set_shown(signs.battery, text[0]);
    lv_color_t color = look->cube_battery_low ? WARNING : MUTED;
    if (!lv_color_eq(lv_obj_get_style_text_color(signs.battery, LV_PART_MAIN), color)) {
        lv_obj_set_style_text_color(signs.battery, color, 0);
    }
}

static struct {
    lv_obj_t *mat, *cube, *name, *text;
} news;

static void on_news(lv_event_t *event) {
    (void)event;
    screen_act(ui_now(), SCREEN_ACT_NEWS, 0, 0);
}

lv_obj_t *news_make(lv_obj_t *parent) {
    /* Lower than a button, since it needs no tap. */
    lv_obj_t *root = box(parent, NEWS_X, NEWS_Y, NEWS_W, NEWS_H);
    fill(root, INK, 10);
    lv_obj_set_clickable(root, true);
    lv_obj_add_event_cb(root, on_news, LV_EVENT_CLICKED, NULL);
    news.mat = mat_sign(root);
    news.cube = cube_sign(root);
    lv_obj_align(news.mat, LV_ALIGN_LEFT_MID, 8, 0);
    lv_obj_align(news.cube, LV_ALIGN_LEFT_MID, 12, 0);
    news.name = label(root, NEWS_SIGN_W + 4, 3, 0, WIDE_26, BASE, "");
    news.text = label(root, NEWS_SIGN_W + 4, 31, 0, TEXT_24, BASE, "");
    return root;
}

void news_fill(lv_obj_t *root, const ScreenLook *look) {
    set_shown(root, look->news);
    if (!look->news) return;
    /* On Home it takes the place of the name plate, rather than half of it. */
    bool home = look->page == SCREEN_PAGE_HOME;
    lv_obj_set_x(root, home ? MARGIN : NEWS_X);
    lv_obj_set_height(root, home ? NEWS_HOME_H : NEWS_H);
    static const Font NAMES[] = {WIDE_26, TEXT_26, TEXT_24};
    set_shown(news.mat, look->news_about == SCREEN_GADGET_MAT);
    set_shown(news.cube, look->news_about == SCREEN_GADGET_SMART_CUBE);
    fit_text(news.name, str(look->news_name), NEWS_W - NEWS_SIGN_W - 10, 32, ARRAY(NAMES));
    set_text(news.text, str(look->news_text));
}
