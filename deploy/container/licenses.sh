#!/bin/bash
# Prints the notices for everything that is linked into the programs for the Pi, from the sources that they
# were built from. Usage: licenses.sh <chip>. Runs in the project's folder, after the build.
set -euo pipefail

arm=$1
here=$(cd "$(dirname "$0")" && pwd)
rust=$(rustc --print sysroot)/share/doc
notice() { printf '\n\n======== %s ========\n\n' "$1" && cat "${@:2}"; }

crates() {
    cargo tree --locked --target "$chip" --edges normal,no-proc-macro --prefix none --format '{p}|{l}' "$@" |
        grep -v '(/\|(\*)'
}

echo "Sir Twists-a-Lot contains the works below, each under the terms that follow it. Those in the"
echo "touchscreen's programs have a file of their own."
notice "Smart cubes: what they say is read after these projects" crates/smartcube/licenses/{gan,smartcube}*.txt
{
    chip=$arm
    crates -p twist-server --features bluetooth && crates -p twist-camera --features libcamera &&
        crates -p twist-startup
    chip=thumbv8m.main-none-eabihf
    crates --manifest-path firmware/Cargo.toml
} | sort -u |
    while IFS='|' read -r crate terms; do
        read -r name number _ <<< "$crate"
        folder=$(echo "$CARGO_HOME"/registry/src/*/"$name-${number#v}")
        mapfile -t texts < <(find "$folder" -maxdepth 2 -type f \( -iname '*licen[sc]e*' -o -ipath '*licenses/*' \
            -o -iname 'copying*' -o -iname 'copyright*' -o -iname 'notice*' \) | sort)
        # MIT where there is a choice. Anything that comes on top stays.
        if printf '%s\n' "${texts[@]}" | grep -qi 'mit[^/]*$'; then
            mapfile -t texts < <(printf '%s\n' "${texts[@]}" | grep -vi '\(apache\|unlicense\)[^/]*$')
        fi
        case $name in
            bluer) texts=(crates/smartcube/licenses/bluer.txt) ;;
            # These come without a text.
            ts-rs | drm-fourcc | void | embedded-storage | ioctl-sys) texts=("$here/licenses/$name.txt") ;;
            gpiocdev | gpiocdev-uapi) texts=("$here/licenses/gpiocdev.txt") ;;
            libcamera | libcamera-sys) texts=("$here/licenses/libcamera.txt") ;;
            embassy-*) [ -n "${texts[0]:-}" ] || texts=("$here/licenses/embassy.txt") ;;
            cortex-m | cortex-m-rt) texts=("$here/licenses/cortex-m.txt") ;;
            # Made from Raspberry Pi's own descriptions of the chip.
            rp-pac | rp2040-boot2) texts=("$here/licenses/raspberrypi-pico.txt") ;;
            custom_debug) texts=("$rust/rust/licenses/Apache-2.0.txt") ;;
        esac
        if [ -z "${texts[0]:-}" ]; then
            echo "No license found for $name. Add it in deploy/container/licenses.sh." >&2
            exit 1
        fi
        notice "$name ${number#v} ($terms)" "${texts[@]}"
    done
notice "Rust's standard library. rust-library.html beside this file lists its parts" "$rust/cargo/LICENSE-MIT"
notice "The GNU C library, in sirtwist-startup" /usr/share/doc/libc6-dev/copyright
notice "libcamera, which sirtwist-camera uses as a library of the system's" - <<< \
    "Under the LGPL 2.1 or later. Its notices are in /usr/share/doc/libcamera0.8/copyright."
notice "three.js, in the web page" web/public/licenses/three-MIT.txt
notice "Svelte, in the web page" web/public/licenses/svelte-MIT.txt
notice "uqr, in the web page" web/public/licenses/uqr-MIT.txt
notice "Archivo, the font of the web page" web/public/licenses/archivo-OFL.txt
