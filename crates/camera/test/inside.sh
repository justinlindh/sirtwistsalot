#!/bin/bash
# Runs in the container of test.sh.
set -euo pipefail

cargo clippy --locked --jobs 10 -p twist-camera --features libcamera --all-targets -- -D warnings
cargo build --locked --jobs 10 -p twist-camera --features libcamera
program=$CARGO_TARGET_DIR/debug/sirtwist-camera
mkdir -p "$HOME/folder"

echo "== No cameras"
export LIBCAMERA_PIPELINES_MATCH_LIST=vimc
"$program" list
if "$program" measure --count 1 --folder "$HOME/folder"; then
    echo "this should have failed" >&2
    exit 1
fi

echo "== Two made-up cameras at once"
export LIBCAMERA_PIPELINES_MATCH_LIST=virtual
"$program" list
"$program" measure --count 40 --folder "$HOME/folder" --sockets "Virtual top" "Virtual lower"
cargo test --locked --jobs 10 -p twist-camera --features libcamera --test library -- --include-ignored
