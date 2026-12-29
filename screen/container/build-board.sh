#!/bin/bash
# Runs inside the container, with the project in /src and a folder to keep between builds in /work.
# SCREEN_VERSION is the program's version, and VARIANTS says which ones to build. With TEST=yes it tries the
# program in the emulator instead.
set -euo pipefail

export HOME=/work/home CARGO_HOME=/work/cargo CARGO_TARGET_DIR=/work/target
export IDF_COMPONENT_CACHE_PATH=/work/components IDF_CCACHE_ENABLE=1 CCACHE_DIR=/work/ccache
mkdir -p "$HOME" /work/out
cd /src
source screen/container/common.sh

cc -Wall -Wextra -Werror -o /work/turn_test screen/board/test/turn_test.c
/work/turn_test
cc -Wall -Wextra -Werror -o /work/fingers_test screen/board/test/fingers_test.c screen/board/main/fingers.c
/work/fingers_test

set +u
source "$IDF_PATH/export.sh" > /dev/null
set -u

chip=riscv32imafc-unknown-none-elf
core "$chip"
# Rust adds a few helpers in C, built for chips that calculate without a floating point unit. ESP-IDF
# refuses to link those, and has the same ones itself.
SCREEN_CORE=/work/core/libscreen_core.a
mkdir -p /work/core
rm -rf /work/core/parts && mkdir /work/core/parts
cp "$(core_file "$chip")" "$SCREEN_CORE"
(cd /work/core/parts && riscv32-esp-elf-ar x "$SCREEN_CORE")
riscv32-esp-elf-readelf --file-header /work/core/parts/*.o |
    awk '/^File:/ { file = $2 } /Flags:/ && /soft-float/ { sub(/.*\//, "", file); print file }' > /work/core/unfit
test ! -s /work/core/unfit || xargs riscv32-esp-elf-ar d "$SCREEN_CORE" < /work/core/unfit
export SCREEN_CORE SCREEN_SOURCE=/src SCREEN_VERSION

# ESP-IDF writes into the project, which can't be written here.
project=/work/project
mkdir -p "$project"
rm -rf "${project:?}/main" "${project:?}/components"
cp -rp screen/board/. "$project/"
build() { # variant, version
    local variant=$1 build=/work/build-$1 defaults="sdkconfig.defaults" part
    # Such as rev3, or rev3-emulated.
    for part in ${variant//-/ }; do defaults="$defaults;sdkconfig.$part"; done
    # Made anew each time, so that nothing from before stays in it.
    rm -f "$build/sdkconfig"
    SCREEN_VERSION=$2 idf.py -B "$build" -D SDKCONFIG="$build/sdkconfig" -D SDKCONFIG_DEFAULTS="$defaults" build
    idf.py -B "$build" merge-bin --output "/work/out/first-load-$variant.bin"
    cp "$build/screen.bin" "/work/out/screen-$variant.bin"
}

cd "$project"
rm -rf /work/out /work/test
mkdir /work/out /work/test
if [ "${TEST:-no}" = yes ]; then
    # Two versions, to change from one to the other.
    build rev3-emulated new
    cp /work/out/screen-rev3-emulated.bin /work/test/new.bin
    build rev3-emulated old
    cp /work/out/*.bin /work/test/
    cd /src
    cargo build --locked --package twist-screen-core --example stand_in
    exec python3 screen/board/test/emulator.py /work/test "$CARGO_TARGET_DIR/debug/examples/stand_in"
fi
for variant in $VARIANTS; do
    build "$variant" "$SCREEN_VERSION"
    idf.py -B "/work/build-$variant" size
done
# The components have to be the ones that are noted in the project.
if ! cmp dependencies.lock /src/screen/board/dependencies.lock; then
    echo "dependencies.lock has changed. Copy it from target/screen-board/work/project into screen/board." >&2
    exit 1
fi

cd /src
{
    shared_notices "$project/managed_components/lvgl__lvgl" "$chip"
    notice "ESP-IDF" "$IDF_PATH/LICENSE"
    notice "Works that ESP-IDF contains" "$IDF_PATH/docs/en/COPYRIGHT.rst"
    notice "FreeRTOS, as part of ESP-IDF" "$IDF_PATH/components/freertos/FreeRTOS-Kernel/LICENSE.md"
    notice "Picolibc, as part of ESP-IDF" "$IDF_PATH/components/esp_libc/COPYING.picolibc"
    notice "Newlib, as part of ESP-IDF" "$IDF_PATH/components/esp_libc/COPYING.NEWLIB"
    notice "esp_lcd_st7701, and the panel's setup from Waveshare's board package" \
        "$project/managed_components/espressif__esp_lcd_st7701/license.txt"
} > /work/out/screen-licenses.txt
