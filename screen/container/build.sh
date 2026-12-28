#!/bin/bash
# Runs inside the container, with the project in /src and a folder to keep between builds in /work.
set -euo pipefail

export HOME=/work/home CARGO_HOME=/work/cargo CARGO_TARGET_DIR=/work/target EM_CACHE=/work/emscripten
mkdir -p "$HOME" /work/out
cd /src
source screen/container/common.sh

chip=wasm32-unknown-emscripten
core "$chip"
make --no-print-directory --jobs "$(nproc)" --file screen/web/Makefile VERSION="$(workspace_version)" \
    CORE="$(core_file "$chip")"
cp screen/web/screen.js /work/out/
{
    shared_notices /opt/lvgl "$chip"
    notice "Emscripten" /emsdk/upstream/emscripten/LICENSE
    notice "musl, as part of Emscripten" /emsdk/upstream/emscripten/system/lib/libc/musl/COPYRIGHT
} > /work/out/licenses.txt
