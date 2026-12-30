#!/bin/bash
# Tries the Pico's finished programs in an emulator. Needs Podman or Docker. What is given goes to `cargo test`.
set -euo pipefail

cd "$(dirname "$0")"
engine=${ENGINE:-$(command -v podman || command -v docker || true)}
if [ -z "$engine" ]; then
    echo "Podman or Docker is needed. Install one of them, then try again." >&2
    exit 1
fi
(cd .. && cargo build --release && cargo build --release --features bringup --bin bringup)
"$engine" build --quiet --tag localhost/sirtwist-pico-emulator . >&2
built=$(cd ../target/thumbv8m.main-none-eabihf/release && pwd)
in_emulator() {
    echo "$engine run --rm --interactive --network none --security-opt label=disable" \
        "--volume $built/$1:/pico.elf:ro localhost/sirtwist-pico-emulator /pico.elf"
}
# In two parts, as the Pi writes it.
objcopy --input-target elf32-little --output-target binary "$built/sirtwist-pico" "$built/sirtwist-pico.bin"
PICO_BINARY=$built/sirtwist-pico.bin
PICO_EMULATOR=$(in_emulator sirtwist-pico)
PICO_EMULATOR_BRINGUP=$(in_emulator bringup)
export PICO_BINARY PICO_EMULATOR PICO_EMULATOR_BRINGUP
cd ../..
exec cargo test -p twist-pico --test emulator -- --ignored --nocapture "$@"
