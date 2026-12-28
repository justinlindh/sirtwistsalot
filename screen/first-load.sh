#!/bin/bash
# Puts the first program on the touchscreen, over its socket called USB TO UART. Finds out by itself which
# chip it has. README.md says what to do before.
set -euo pipefail

files=$(cd "$(dirname "$0")/.." && pwd)/target/screen-board
if command -v uvx > /dev/null; then
    tool=(uvx esptool==5.6.0)
elif command -v esptool > /dev/null; then
    tool=(esptool)
else
    echo "Install uv first. See https://docs.astral.sh/uv/getting-started/installation." >&2
    exit 1
fi

port=${1:-}
if [ -z "$port" ]; then
    shopt -s nullglob
    ports=(/dev/ttyACM* /dev/ttyUSB* /dev/cu.usbmodem* /dev/cu.wchusbserial*)
    case ${#ports[@]} in
        0) echo "No screen found. Plug it into the socket called USB TO UART, and try another cable." >&2; exit 1 ;;
        1) port=${ports[0]} ;;
        *) echo "There is more than one device: ${ports[*]}. Unplug the others, or name the right one: $0 ${ports[0]}" >&2; exit 1 ;;
    esac
fi

echo "Asking the chip on $port."
said=$("${tool[@]}" --chip esp32p4 --port "$port" ${ESPTOOL_OPTIONS:-} read-mac) || {
    echo "$said"
    echo "No answer. Hold BOOT, press RESET, let go of BOOT, and run this again. If the port can't be opened, see README.md." >&2
    exit 1
}
revision=$(sed -n 's/.*ESP32-P4.*revision v\([0-9]*\)\.\([0-9]*\).*/\1.\2/p' <<< "$said" | head -n 1)
case $revision in
    1.*) kind=rev1 ;;
    3.*) kind=rev3 ;;
    *) echo "$said"; echo "There is no program for a chip of revision \"$revision\"." >&2; exit 1 ;;
esac

file=$files/first-load-$kind.bin
if [ ! -s "$file" ]; then
    echo "$file is missing. Run \`make screen-board\` first." >&2
    exit 1
fi
echo "The chip has revision $revision, so it gets $(basename "$file")."
"${tool[@]}" --chip esp32p4 --port "$port" --baud 921600 ${ESPTOOL_OPTIONS:-} write-flash 0x0 "$file"
echo "Done. The screen now says that it is connecting. Unplug it from USB before it goes back into the machine."
