#!/bin/bash
# Builds the package for the Pi in a container. The last line printed is its path.
# Set ENGINE to podman or docker to choose one, and SCREEN_PROGRAM=no to leave out the program for the
# touchscreen itself, which takes a large download to build.
set -euo pipefail

cd "$(dirname "$0")/.."
engine=${ENGINE:-$(command -v podman || command -v docker || true)}
if [ -z "$engine" ]; then
    echo "Podman or Docker is needed. Install one of them, then try again." >&2
    exit 1
fi

# Each commit counts as newer than the one before.
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
version="$version+$(git rev-list --count HEAD).g$(git rev-parse --short HEAD)"
if [ -n "$(git status --porcelain)" ]; then
    version="$version.changed"
fi

# The Pico's program has a version of its own. The machine writes another one to the Pico by itself, and may ask
# for the lid afterwards, so it only changes with the files that the program is made of.
pico=(firmware/src firmware/Cargo.toml firmware/Cargo.lock firmware/pico.x firmware/build.rs firmware/.cargo
    ':!firmware/src/bin')
for crate in pico controller motion protocol types; do
    pico+=("crates/$crate/src" "crates/$crate/Cargo.toml")
done
pico+=(':!crates/pico/src/bringup.rs')
pico_version=$(git log -1 --format=g%h -- "${pico[@]}")
if [ -n "$(git status --porcelain -- "${pico[@]}")" ]; then
    pico_version="$pico_version.changed"
fi

# The touchscreen's program for the mock panel. It has a container of its own.
if [ -e screen/build.sh ]; then
    ENGINE=$engine screen/build.sh >&2
fi
# The one for the touchscreen itself.
board=no
if [ "${SCREEN_PROGRAM:-yes}" != no ] && [ -e screen/build-board.sh ]; then
    ENGINE=$engine screen/build-board.sh >&2
    board=yes
fi

work=$PWD/target/deploy
mkdir -p "$work"
# In Podman without root, root inside is the user outside. In Docker it's the real root.
as=()
if ! "$engine" --version | grep -qi podman; then
    as=(--user "$(id -u):$(id -g)")
fi

"$engine" build --tag localhost/sirtwist-build deploy/container
"$engine" run --rm "${as[@]}" --security-opt label=disable --env VERSION="$version" --env PICO_VERSION="$pico_version" \
    --env SCREEN_BOARD=$board \
    --volume "$PWD:/src:ro" --volume "$work:/work" \
    localhost/sirtwist-build bash /src/deploy/container/package.sh

package=$work/package/sirtwist_${version}_arm64.deb
test -s "$package"
echo "$package"
