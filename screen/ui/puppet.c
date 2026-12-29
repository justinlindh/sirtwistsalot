/* Puppet: the cube in the hand, and the one that copies it. */
#include "pages.h"

#define CUBE 226
#define CUBE_Y 58
#define HALF (PAGE_W / 2)

static struct {
    lv_obj_t *words, *state, *begin, *let_go;
    CubeView hand, inside;
} puppet;

static lv_obj_t *caption(lv_obj_t *root, int32_t x, const char *text) {
    lv_obj_t *obj = label(root, x, CUBE_Y + CUBE, HALF, TEXT_21, INK, text);
    lv_obj_set_style_text_align(obj, LV_TEXT_ALIGN_CENTER, 0);
    return obj;
}

lv_obj_t *puppet_make(void) {
    lv_obj_t *root = page();
    label(root, 0, 0, 0, WIDE_28, INK, "Puppet");
    puppet.words = label(root, 0, 36, PAGE_W, TEXT_21, MUTED, "");
    cube_view_make(&puppet.hand, root, (HALF - CUBE) / 2, CUBE_Y, CUBE);
    cube_view_make(&puppet.inside, root, HALF + (HALF - CUBE) / 2, CUBE_Y, CUBE);
    /* The sides of both turn. */
    puppet.hand.scale = puppet.inside.scale = 0.93f;
    caption(root, 0, "In your hand");
    puppet.state = caption(root, HALF, "");
    puppet.begin = text_button(root, 0, PAGE_H - TOUCH, PAGE_W, TOUCH, MAIN, SCREEN_ACT_PUPPET, WIDE_28, "Copy my hands");
    puppet.let_go = text_button(root, 0, PAGE_H - TOUCH, PAGE_W, TOUCH, DANGER, SCREEN_ACT_STOP, WIDE_28, "Let go");
    return root;
}

void puppet_fill(const ScreenLook *look, bool lit) {
    (void)lit;
    bool on = look->puppet_is_on;
    set_text(puppet.words, str(look->puppet_words));
    cube_view_show(&puppet.hand, look->has_hand ? look->hand : NULL, look->hand_behind);
    cube_view_show(&puppet.inside, look->has_inside ? look->inside : NULL, look->inside_behind);
    set_text(puppet.state, on && look->puppet_state[0] ? str(look->puppet_state) : "In the machine");
    set_shown(puppet.begin, !on);
    set_shown(puppet.let_go, on);
    set_enabled(puppet.begin, look->can_start && !look->asking && look->has_hand);
}
