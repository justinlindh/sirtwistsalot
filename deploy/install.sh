#!/bin/bash
# Builds the package and installs it on the Pi over SSH, or goes back to the earlier one. Restarts
# the Pi as often as it takes, and ends when the machine runs again.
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
if [ $job = install ]; then
    package=$("$here/build.sh" | tee /dev/stderr | tail -n 1)
    files+=("$package")
fi

folder=$(ssh "$pi" mktemp -d /tmp/sirtwist.XXXXXX)
scp "${files[@]}" "$pi:$folder/"
arguments=$job
if [ $job = install ]; then
    arguments="install $folder/$(basename "$package")"
    echo "The first time takes several restarts. If the power goes in between, run this again."
fi

# A terminal, in case sudo asks for a password.
result=0
ssh -t "$pi" "sudo bash $folder/on-pi.sh $arguments" || result=$?
for _ in 1 2 3 4; do
    [ $result = 10 ] || break
    before=$(ssh "$pi" cat /proc/sys/kernel/random/boot_id)
    echo "Restarting the Pi."
    ssh -t "$pi" sudo systemctl reboot || true
    now=
    for _ in {1..120}; do
        sleep 5
        now=$(ssh -o ConnectTimeout=5 -o BatchMode=no "$pi" cat /proc/sys/kernel/random/boot_id 2> /dev/null) || now=
        [ -z "$now" ] || [ "$now" = "$before" ] || break
    done
    if [ -z "$now" ] || [ "$now" = "$before" ]; then
        echo "The Pi didn't come back within ten minutes. Switch it off and on, then try again." >&2
        exit 1
    fi
    result=0
    ssh -t "$pi" sudo /usr/lib/sirtwist/on-pi next || result=$?
done
exit "$result"
