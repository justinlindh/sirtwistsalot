#!/bin/bash
# Tries the worker with the Pi's own camera library and made-up cameras, in a container. Needs Podman or Docker.
set -euo pipefail

cd "$(dirname "$0")/../.."
engine=${ENGINE:-$(command -v podman || command -v docker)}
work=$PWD/target/camera-test
mkdir -p "$work"
as=()
if ! "$engine" --version | grep -qi podman; then
    as=(--user "$(id -u):$(id -g)")
fi
"$engine" build --tag localhost/sirtwist-camera-test crates/camera/test
"$engine" run --rm "${as[@]}" --security-opt label=disable --env CARGO_HOME=/work/cargo \
    --env CARGO_TARGET_DIR=/work/target --env HOME=/work --volume "$PWD:/src:ro" --volume "$work:/work" \
    --volume "$PWD/crates/camera/test/virtual.yaml:/usr/share/libcamera/pipeline/virtual/virtual.yaml:ro" \
    --workdir /src localhost/sirtwist-camera-test bash crates/camera/test/inside.sh
