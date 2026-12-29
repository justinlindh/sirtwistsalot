#!/bin/bash
# Makes room for the data partition on cards with the real Raspberry Pi OS, in a virtual PC, and takes the
# power away meanwhile. What the disk wasn't told to keep may be lost then, as on a memory card. Needs Podman
# and KVM, and about 10 GB for its files.
#
# Usage: test-room.sh <folder for the files> <image of Raspberry Pi OS Lite, .img.xz>
#            [sizes in GB] [fresh,updated,scattered] [cards of each kind] [power cuts for each card]
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
folder=$(realpath "$1")
image=$(realpath "$2")
mkdir -p "$folder"
podman build --quiet --tag localhost/sirtwist-room "$here/test/room" > /dev/null
exec podman run --rm --device /dev/kvm --volume "$folder:/work" --volume "$image:/image.img.xz:ro" \
    --volume "$here:/deploy:ro" localhost/sirtwist-room \
    python3 -u /deploy/test/room/room.py "${3:-8,16,32,64}" "${4:-fresh,updated,scattered}" "${5:-1}" "${6:-5}"
