#!/bin/bash
# Builds the package. Runs inside the container, with the project in /src and a folder to keep
# between builds in /work. VERSION is the package's version, and PICO_VERSION that of the Pico's program. With SCREEN_BOARD=yes, the programs for the
# touchscreen are in target/screen-board.
set -euo pipefail

export HOME=/work/home CARGO_HOME=/work/cargo CARGO_TARGET_DIR=/work/target
src=/work/src
arm=aarch64-unknown-linux-gnu
mkdir -p "$HOME" "$src"

rsync --archive --delete --exclude=/.git --exclude=/.claude --exclude=/target --exclude=/data \
    --exclude=node_modules --exclude=/web/dist /src/ "$src/"

cd "$src/web"
npm ci --no-audit --no-fund
npm run build
test -s dist/index.html
[ ! -e ../screen/build.sh ] || test -s dist/screen/screen.js

cd "$src"
touch crates/server/src/web.rs # Picks up the new page.
cargo build --locked --release --target "$arm" -p twist-server --features bluetooth --bin sirtwist
cargo build --locked --release --target "$arm" -p twist-camera --features libcamera --bin sirtwist-camera

# This one also runs in the initramfs, where there are no libraries. Its flags would rebuild everything
# else, so it has a folder of its own.
RUSTFLAGS="-C target-feature=+crt-static" CARGO_TARGET_DIR=/work/target-static \
    cargo build --locked --release --target "$arm" -p twist-startup

# The Pico's. Its settings for the linker count only in its own folder.
(cd firmware && CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_STRIP=true cargo build --locked --release)
# In two parts, because the first 512 bytes are written last. See pico.cfg.
objcopy --input-target elf32-little --output-target binary \
    "$CARGO_TARGET_DIR/thumbv8m.main-none-eabihf/release/sirtwist-pico" /work/pico.bin
head --bytes 512 /work/pico.bin > /work/pico-start.bin
tail --bytes +513 /work/pico.bin > /work/pico-rest.bin
test -s /work/pico-rest.bin

# Made new each time, since a change to the solver may change them.
rm -rf /work/tables
cargo run --locked --release -p twist-solver --example tables -- /work/tables

rm -rf /work/package
mkdir -p /work/package/sirtwist
cd /work/package/sirtwist
cp -r "$src/deploy/debian" debian
cp "$src/deploy/files/"* "$src/deploy/initramfs/"* "$src/deploy/on-pi.sh" "$CARGO_TARGET_DIR/$arm/release/sirtwist" \
    "$CARGO_TARGET_DIR/$arm/release/sirtwist-camera" "/work/target-static/$arm/release/sirtwist-startup" \
    /work/tables/solver-tables.bin /work/pico-start.bin /work/pico-rest.bin .
echo "$PICO_VERSION" > pico.version
cp "$src/LICENSE" debian/copyright
(cd "$src" && deploy/container/licenses.sh "$arm") > licenses.txt
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" rust-library.html
echo "licenses.txt rust-library.html usr/share/doc/sirtwist" >> debian/install
if [ "$SCREEN_BOARD" = yes ]; then
    cp /src/target/screen-board/{screen-rev1.bin,screen-rev3.bin,screen-licenses.txt} .
    printf '%s\n' "screen-rev1.bin screen-rev3.bin usr/lib/sirtwist" \
        "screen-licenses.txt usr/share/doc/sirtwist" >> debian/install
fi
cat > debian/changelog <<EOF
sirtwist ($VERSION) trixie; urgency=medium

  * See https://github.com/justinlindh/sirtwistsalot

 -- Sir Twists-a-Lot <sirtwist@localhost>  $(date --rfc-email)
EOF
export DEB_BUILD_OPTIONS="noautodbgsym nocheck"
# The compilers aren't declared as needed, since they have done their work already.
dpkg-buildpackage --build=binary --host-arch arm64 --no-check-builddeps --unsigned-changes
