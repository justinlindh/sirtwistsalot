# For build.sh and build-board.sh.

# The core for one kind of chip, and where it is afterwards.
core() {
    CARGO_PROFILE_RELEASE_PANIC=abort CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_PROFILE_RELEASE_LTO=true \
        cargo rustc --locked --release --package twist-screen-core --lib --crate-type staticlib \
        --features panic-handler --target "$1"
}
core_file() { echo "$CARGO_TARGET_DIR/$1/release/libtwist_screen_core.a"; }

workspace_version() { sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml; }

# What is linked in asks for its notice to come along.
notice() { printf '\n\n======== %s ========\n\n' "$1" && cat "${@:2}"; }

# The notices for what the pages and the core contain, with LVGL in folder $1 and the core for chip $2.
shared_notices() {
    echo "The touchscreen program contains the works below, each under the terms that follow it."
    notice "LVGL" "$1/LICENCE.txt"
    notice "QR Code generator, as part of LVGL" "$1/src/libs/qrcode/LICENSE.txt"
    notice "stb_truetype and tiny_ttf, as part of LVGL" "$1/src/libs/tiny_ttf/LICENSE.txt"
    notice "printf, as part of LVGL" <(sed -n 's|^// \?||p' "$1/src/stdlib/builtin/lv_sprintf_builtin.c" | head -n 23)
    notice "Archivo" web/public/licenses/archivo-OFL.txt
    notice "The core library of Rust" /usr/local/rustup/toolchains/*/share/doc/cargo/LICENSE-MIT
    cargo tree --locked --package twist-screen-core --edges normal,no-proc-macro --prefix none \
        --target "$2" --format '{p}' | grep -v '(/\|(\*)' | sort -u |
        while read -r name number _; do
            folder=$(echo "$CARGO_HOME"/registry/src/*/"$name-${number#v}")
            # MIT where there is a choice.
            text=$(find "$folder" -maxdepth 2 -type f \( -ipath '*mit*' -o -iname 'license*' \) \
                -ipath '*license*' | awk '{ print (tolower($0) ~ /[-\/]mit/ ? 0 : 1), $0 }' | sort | head -n 1 | cut -d' ' -f2-)
            test -n "$text" || { echo "No license found for $name" >&2; exit 1; }
            notice "$name $number" "$text"
        done
}
