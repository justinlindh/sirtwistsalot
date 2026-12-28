#!/bin/bash
# Builds the package and installs it on the Pi over SSH, or goes back to the earlier one.
# Usage: install.sh [--rollback] <user@host>
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
job=install
if [ "${1:-}" = --rollback ]; then
    job=rollback
    shift
fi
if [ $# -ne 1 ] || [[ $1 == -* ]]; then
    echo "Usage: $0 [--rollback] <user@host>" >&2
    exit 2
fi
pi=$1

files=("$here/on-pi.sh")
arguments=
if [ $job = install ]; then
    package=$("$here/build.sh" | tee /dev/stderr | tail -n 1)
    files+=("$package")
fi

folder=$(ssh "$pi" mktemp -d /tmp/sirtwist.XXXXXX)
trap 'ssh "$pi" rm -rf "$folder"' EXIT
scp "${files[@]}" "$pi:$folder/"
if [ $job = install ]; then
    arguments="$folder/$(basename "$package")"
fi
# A terminal, in case sudo asks for a password.
ssh -t "$pi" sudo bash "$folder/on-pi.sh" $job "$arguments"
