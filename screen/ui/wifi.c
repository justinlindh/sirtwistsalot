/* The Wi-Fi: which one the machine is in, or how to join its own. */
#include "pages.h"

#include <string.h>

#define PAPER 262
#define CODE 230
#define TEXT_W (PAGE_W - PAPER - 24)
#define CODE_ROOM (sizeof((ScreenLook *)0)->own_code)

static struct {
    lv_obj_t *title, *text, *own, *net, *password, *failed, *use, *paper, *code, *caption;
    uint8_t shown[CODE_ROOM];
} wifi;

lv_obj_t *wifi_make(void) {
    lv_obj_t *root = page();
    lv_obj_t *lines = column(root, 0, 0, TEXT_W, 8);
    wifi.title = label(lines, 0, 0, TEXT_W, WIDE_28, INK, "");
    wifi.text = label(lines, 0, 0, TEXT_W, TEXT_21, MUTED, "");
    wifi.own = column(lines, 0, 0, TEXT_W, 0);
    label(wifi.own, 0, 0, 0, TEXT_SMALL, MUTED, "Network");
    wifi.net = label(wifi.own, 0, 0, TEXT_W, TEXT_26, INK, "");
    label(wifi.own, 0, 0, 0, TEXT_SMALL, MUTED, "Password");
    wifi.password = label(wifi.own, 0, 0, TEXT_W, TEXT_26, INK, "");
    wifi.failed = label(lines, 0, 0, TEXT_W, TEXT_21, WARNING, "");
    wifi.use = text_button(root, 0, PAGE_H - TOUCH, TEXT_W, TOUCH, PLAIN, SCREEN_ACT_USE_OWN_NET, TEXT_21,
                           "Use its own network here");
    /* Phones read dark on light best, with a light edge around it. */
    wifi.paper = box(root, PAGE_W - PAPER, 0, PAPER, PAPER);
    paint(wifi.paper, lv_color_white(), 10);
    wifi.code = lv_qrcode_create(wifi.paper);
    lv_qrcode_set_size(wifi.code, CODE);
    lv_qrcode_set_dark_color(wifi.code, lv_color_black());
    lv_qrcode_set_light_color(wifi.code, lv_color_white());
    lv_obj_center(wifi.code);
    wifi.caption = label(root, PAGE_W - PAPER, PAPER + 8, PAPER, TEXT_SMALL, MUTED, "");
    lv_obj_set_style_text_align(wifi.caption, LV_TEXT_ALIGN_CENTER, 0);
    return root;
}

void wifi_fill(const ScreenLook *look, bool lit) {
    static const Font TITLE[] = {WIDE_28, WIDE_24, TEXT_26, TEXT_21};
    static const Font WORDS[] = {TEXT_26, TEXT_21, TEXT_SMALL};
    (void)lit;
    bool open = look->own_net_open;
    fit_text(wifi.title, str(look->wifi_title), TEXT_W, 74, ARRAY(TITLE));
    set_text(wifi.text, str(look->wifi_text));
    set_shown(wifi.own, open);
    fit_text(wifi.net, str(look->own_net), TEXT_W, 34, ARRAY(WORDS));
    fit_text(wifi.password, str(look->own_password), TEXT_W, 34, ARRAY(WORDS));
    set_text(wifi.failed, str(look->wifi_failed));
    set_shown(wifi.failed, look->wifi_failed[0]);
    /* Without its own network open, the way to its page is what helps. */
    const char *code = open ? str(look->own_code) : look->is_reachable ? str(look->address) : "";
    set_shown(wifi.paper, code[0]);
    set_shown(wifi.caption, code[0]);
    set_text(wifi.caption, open ? "Joins this network" : "Opens the web page");
    if (code[0] && strcmp(code, str(wifi.shown)) != 0) {
        lv_snprintf((char *)wifi.shown, sizeof wifi.shown, "%s", code);
        set_shown(wifi.code, lv_qrcode_update(wifi.code, wifi.shown, (uint32_t)strlen(code)) == LV_RESULT_OK);
    }
    set_shown(wifi.use, look->can_open_own_net);
    set_enabled(wifi.use, !look->asking);
}
