# Links LVGL, the pages and the core into one file for the browser. Runs inside the container.
OUT := /work/out/screen.wasm
OBJ := /work/objects
UI := /src/screen/ui

LVGL_C := $(shell find /opt/lvgl/src -name '*.c')
UI_C := $(wildcard $(UI)/*.c) /src/screen/web/main.c /src/screen/web/tight.c
OBJECTS := $(LVGL_C:/%.c=$(OBJ)/%.o) $(UI_C:/%.c=$(OBJ)/%.o) $(OBJ)/assets.o

CFLAGS := -std=gnu11 -Oz -flto -DNDEBUG -DLV_CONF_INCLUDE_SIMPLE -DVERSION='"$(VERSION)"' \
	-I$(UI) -I/opt/lvgl/include/lvgl -I/opt/lvgl -I/src/crates/screen-core/include
# No JavaScript of Emscripten's, since screen.js needs only a few functions.
LDFLAGS := -Oz -flto --no-entry -sSTANDALONE_WASM -sMALLOC=emmalloc -sINITIAL_MEMORY=8MB -sSTACK_SIZE=128KB

$(OUT): $(OBJECTS) $(CORE)
	emcc $(LDFLAGS) -o $@ $(OBJECTS) $(CORE)

$(OBJ)/src/%.o: CFLAGS += -Wall -Wextra -Werror
$(OBJ)/%.o: /%.c $(UI)/lv_conf.h $(firstword $(MAKEFILE_LIST))
	@mkdir -p $(@D)
	@emcc $(CFLAGS) -MMD -MP -c -o $@ $<

$(OBJ)/assets.c: $(wildcard $(UI)/assets/*)
	@mkdir -p $(@D)
	python3 $(UI)/assets/embed.py $@
$(OBJ)/assets.o: $(OBJ)/assets.c
	emcc $(CFLAGS) -c -o $@ $<

-include $(OBJECTS:.o=.d)
