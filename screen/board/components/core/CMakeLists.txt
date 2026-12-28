# crates/screen-core, built by Cargo beforehand.
idf_component_register(INCLUDE_DIRS "$ENV{SCREEN_SOURCE}/crates/screen-core/include")
add_prebuilt_library(screen_core "$ENV{SCREEN_CORE}")
target_link_libraries(${COMPONENT_LIB} INTERFACE screen_core)
