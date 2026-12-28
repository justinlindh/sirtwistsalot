# The touchscreen's program for its board. screen/build-board.sh builds it in a container, and says where
# things are.
cmake_minimum_required(VERSION 3.22)

set(PROJECT_VER "$ENV{SCREEN_VERSION}")
include($ENV{IDF_PATH}/tools/cmake/project.cmake)
# Only what this program uses.
idf_build_set_property(MINIMAL_BUILD ON)
project(screen C)

# LVGL is set up in the same file as for the browser.
idf_component_get_property(lvgl lvgl__lvgl COMPONENT_LIB)
target_include_directories(${lvgl} PUBLIC "$ENV{SCREEN_SOURCE}/screen/ui")
target_compile_definitions(${lvgl} PUBLIC LV_CONF_INCLUDE_SIMPLE)
