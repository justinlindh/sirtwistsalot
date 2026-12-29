#!/bin/bash
# Tries the Wi-Fi of the package on the real Raspberry Pi OS in an emulated Pi, whose kernel simulates the
# radios: the machine's own, those of the networks around it, and a phone's. Nothing of this computer's own
# network is touched. Takes an hour or two, and 20 GB for its files.
#
# Usage: test-wifi.sh <folder for the files> <image of Raspberry Pi OS Lite, .img.xz> <package>
#        test-wifi.sh <folder for the files> [number of the check to begin with]
# The first form prepares and installs. The second then runs as often as you like.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
folder=$(realpath "$1")
shift
mkdir -p "$folder"
podman build --quiet --tag localhost/sirtwist-power "$here/test/power" > /dev/null
mounts=()
job=(story "$@")
if [ $# = 2 ]; then
    mounts=(--volume "$(realpath "$1"):/image.img.xz:ro" --volume "$(realpath "$2"):/package.deb:ro")
    job=(prepare)
fi
exec podman run --rm "${mounts[@]}" --volume "$folder:/work" --volume "$here:/deploy:ro" \
    localhost/sirtwist-power python3 -u /deploy/test/wifi/wifi.py "${job[@]}"
