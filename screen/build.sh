#!/bin/bash
# Builds the touchscreen for the browser in a container, into web/public/screen.
# Set ENGINE to podman or docker to choose one.
set -euo pipefail

cd "$(dirname "$0")/.."
engine=${ENGINE:-$(command -v podman || command -v docker || true)}
if [ -z "$engine" ]; then
    echo "Podman or Docker is needed. Install one of them, then try again." >&2
    exit 1
fi

work=$PWD/target/screen
out=$PWD/web/public/screen
mkdir -p "$work" "$out"
# In Podman without root, root inside is the user outside. In Docker it's the real root.
as=()
if ! "$engine" --version | grep -qi podman; then
    as=(--user "$(id -u):$(id -g)")
fi

"$engine" build --tag localhost/sirtwist-screen screen/container
"$engine" run --rm "${as[@]}" --security-opt label=disable \
    --volume "$PWD:/src:ro" --volume "$work:/work" \
    localhost/sirtwist-screen bash /src/screen/container/build.sh

cp "$work/out/screen.js" "$work/out/screen.wasm" "$work/out/licenses.txt" "$out/"
ls -l "$out"
