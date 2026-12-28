#!/bin/bash
# Runs inside the container, with the project in /src and a folder to keep between builds in /work.
set -euo pipefail

export HOME=/work/home CARGO_HOME=/work/cargo CARGO_TARGET_DIR=/work/target EM_CACHE=/work/emscripten
mkdir -p "$HOME" /work/out
cd /src

core() {
    CARGO_PROFILE_RELEASE_PANIC=abort CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_PROFILE_RELEASE_LTO=true \
        cargo rustc --locked --release --package twist-screen-core --lib --crate-type staticlib \
        --features panic-handler --target "$1"
}
# The board's chip, so that the core keeps building for it.
core riscv32imafc-unknown-none-elf
core wasm32-unknown-emscripten

version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
make --no-print-directory --jobs "$(nproc)" --file screen/web/Makefile VERSION="$version" \
    CORE=/work/target/wasm32-unknown-emscripten/release/libtwist_screen_core.a
cp screen/web/screen.js /work/out/

# Everything that is linked in asks for its notice to come along.
{
    echo "The touchscreen program contains the works below, each under the terms that follow it."
    notice() { printf '\n\n======== %s ========\n\n' "$1" && cat "${@:2}"; }
    notice "LVGL $LVGL" /opt/lvgl/LICENCE.txt
    notice "QR Code generator, as part of LVGL" /opt/lvgl/src/libs/qrcode/LICENSE.txt
    notice "stb_truetype and tiny_ttf, as part of LVGL" /opt/lvgl/src/libs/tiny_ttf/LICENSE.txt
    notice "printf, as part of LVGL" <(sed -n 's|^// \?||p' /opt/lvgl/src/stdlib/builtin/lv_sprintf_builtin.c | head -n 23)
    notice "Archivo" web/public/licenses/archivo-OFL.txt
    notice "Emscripten" /emsdk/upstream/emscripten/LICENSE
    notice "musl, as part of Emscripten" /emsdk/upstream/emscripten/system/lib/libc/musl/COPYRIGHT
    notice "The core library of Rust" /usr/local/rustup/toolchains/*/share/doc/cargo/LICENSE-MIT
    cargo tree --locked --package twist-screen-core --edges normal,no-proc-macro --prefix none \
        --target wasm32-unknown-emscripten --format '{p}' | grep -v '(/\|(\*)' | sort -u |
        while read -r name number _; do
            folder=$(echo "$CARGO_HOME"/registry/src/*/"$name-${number#v}")
            # MIT where there is a choice.
            text=$(find "$folder" -maxdepth 2 -type f \( -ipath '*mit*' -o -iname 'license*' \) \
                -ipath '*license*' | awk '{ print (tolower($0) ~ /[-\/]mit/ ? 0 : 1), $0 }' | sort | head -n 1 | cut -d' ' -f2-)
            test -n "$text" || { echo "No license found for $name" >&2; exit 1; }
            notice "$name $number" "$text"
        done
} > /work/out/licenses.txt
