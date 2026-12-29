#!/bin/bash
# Tests what sirtwist-card can do without a memory card. Changes nothing on this computer.
set -euo pipefail

here=$(cd "$(dirname "$0")/.." && pwd)
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
part() { sed -n "/^$1() {/,/^}/p" "$here/files/sirtwist-card"; }
eval "$(part is_choice)"
fail() { echo "FAILED: $*" >&2; exit 1; }

# The file that the package brings, whatever kinds of values it has by now
shipped=$here/files/sirtwist.conf
is_choice "$shipped" || fail "the shipped sirtwist.conf isn't recognized"
sed 's/=mock$/=real/; s/=auto$/=off/' "$shipped" > "$folder/other"
is_choice "$folder/other" || fail "other choices aren't recognized"
printf 'MOTION=real\nCAMERAS=mock\n' > "$folder/old"
is_choice "$folder/old" || fail "a file from before the touchscreen isn't recognized"

# What power cuts and worn cards leave
refused() { ! is_choice "$folder/bad" || fail "$1 passes for a whole file"; }
: > "$folder/bad" && refused "an empty file"
head -c -3 "$shipped" > "$folder/bad" && refused "a file without its end"
head -n 6 "$shipped" > "$folder/bad" && refused "a file without the cameras"
{ cat "$shipped" && head -c 300 /dev/zero && echo; } > "$folder/bad" && refused "a file with zeros in it"
{ cat "$shipped" && printf '\377\001\n'; } > "$folder/bad" && refused "a file with other bytes in it"
sed 's/^MOTION=.*/MOTION=mo/' "$shipped" > "$folder/bad" && refused "half a word"
rm "$folder/bad" && refused "a missing file"

# How much would have to move
eval "$(part used_beyond)"
sync() { :; }
dumpe2fs() {
    printf '%s\n' 'Block count:              1000' 'Group 0: (Blocks 0-499)' '  Free blocks: 100-199, 450' \
        'Group 1: (Blocks 500-999)' '  Free blocks: 700-709, 720, 990-999' '  Free inodes: 1-600'
}
[ "$(used_beyond x 500)" = 479 ] || fail "$(used_beyond x 500) blocks beyond instead of 479"
[ "$(used_beyond x 705)" = 279 ] || fail "$(used_beyond x 705) blocks beyond instead of 279"
echo "The card's script is fine."
