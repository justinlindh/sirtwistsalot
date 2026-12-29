#!/bin/bash
# Tries the package on the real Raspberry Pi OS in an emulated Pi, and takes the power away again and
# again: idle, in the middle of a solve or of saving settings, right after switching on, while the
# data partition is made, and during updates. Takes hours, and 20 GB for its files.
#
# Usage: test-power.sh <folder for the files> <image of Raspberry Pi OS Lite, .img.xz> <package>
#        test-power.sh <folder for the files> cuts|room|update <times>
#        test-power.sh <folder for the files> damage [number of the case to begin with]
# The first form prepares and installs. The others then run as often as you like, several at once.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
folder=$(realpath "$1")
shift
mkdir -p "$folder"
podman build --quiet --tag localhost/sirtwist-power "$here/test/power" > /dev/null
arguments=("$@")
mounts=()
if [ -f "$1" ]; then
    mounts=(--volume "$(realpath "$1"):/image.img.xz:ro" --volume "$(realpath "$2"):/package.deb:ro")
    arguments=(prepare)
fi
exec podman run --rm "${mounts[@]}" --volume "$folder:/work" --volume "$here:/deploy:ro" \
    localhost/sirtwist-power python3 -u /deploy/test/power/power.py "${arguments[@]}"
