set(ui "$ENV{SCREEN_SOURCE}/screen/ui")
idf_component_register(
    SRCS "${ui}/ui.c" "${ui}/pages.c" "${ui}/parts.c" "${ui}/frame.c" "${ui}/shelf.c" "${ui}/home.c" "${ui}/duel.c" "${ui}/bars.c" "${ui}/yourself.c" "${ui}/wifi.c" "${ui}/practice.c" "${ui}/timer.c" "${ui}/play.c" "${ui}/famous.c" "${ui}/race.c" "${ui}/puppet.c" "${ui}/idle.c" "${ui}/cube.c" "${CMAKE_CURRENT_BINARY_DIR}/assets.c"
    INCLUDE_DIRS "${ui}"
    REQUIRES core lvgl)

file(GLOB assets "${ui}/assets/*")
add_custom_command(
    OUTPUT "${CMAKE_CURRENT_BINARY_DIR}/assets.c"
    COMMAND ${PYTHON} "${ui}/assets/embed.py" "${CMAKE_CURRENT_BINARY_DIR}/assets.c"
    DEPENDS ${assets})
