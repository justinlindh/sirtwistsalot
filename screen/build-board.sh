#!/bin/bash
# Builds the touchscreen's program for its board in a container, once for each kind of chip, into
# target/screen-board. screen-*.bin go into the package for the Pi, and first-load-*.bin over USB.
# With --test it tries the program in an emulator instead. Set ENGINE to podman or docker to choose one.
set -euo pipefail

cd "$(dirname "$0")/.."
engine=${ENGINE:-$(command -v podman || command -v docker || true)}
if [ -z "$engine" ]; then
    echo "Podman or Docker is needed. Install one of them, then try again." >&2
    exit 1
fi

# The Pi replaces a program of another version, so it only changes when the program does.
sources=(screen/ui screen/board screen/container screen/build-board.sh Cargo.toml Cargo.lock
    crates/screen-core/src crates/screen-core/Cargo.toml crates/screen/src crates/protocol/src/frame.rs
    crates/types/src ':!screen/board/test' ':!crates/screen-core/src/tests.rs' ':!crates/screen-core/src/tests')
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
version="$version+g$(git log -1 --format=%h --abbrev=8 -- "${sources[@]}")"
if [ -n "$(git status --porcelain -- "${sources[@]}")" ]; then
    version="$version.changed"
fi

test=no
if [ "${1:-}" = --test ]; then test=yes; fi

out=$PWD/target/screen-board
work=$out/work
mkdir -p "$work"
# In Podman without root, root inside is the user outside. In Docker it's the real root.
as=()
if ! "$engine" --version | grep -qi podman; then
    as=(--user "$(id -u):$(id -g)")
fi

"$engine" build --tag localhost/sirtwist-screen-board --file screen/container/board.Dockerfile screen/container
"$engine" run --rm "${as[@]}" --security-opt label=disable \
    --env SCREEN_VERSION="$version" --env VARIANTS="rev1 rev3" --env TEST="$test" \
    --volume "$PWD:/src:ro" --volume "$work:/work" --entrypoint bash \
    localhost/sirtwist-screen-board /src/screen/container/build-board.sh

if [ "$test" = yes ]; then exit; fi
cp "$work"/out/* "$out/"
echo "Version $version"
ls -l "$out"/*.*
