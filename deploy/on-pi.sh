#!/bin/bash
# The part of install.sh that runs on the Pi, as root. Keeps two packages, the one in use and the
# one before it.
# Usage: on-pi.sh install <package> | on-pi.sh rollback
set -euo pipefail

kept=/var/lib/sirtwist-packages
export DEBIAN_FRONTEND=noninteractive
current=$kept/current.deb
previous=$kept/previous.deb

say() { echo "$*" >&2; }

put_in() {
    apt-get install --yes --reinstall --allow-downgrades \
        -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold "$1"
}

check() {
    for _ in {1..60}; do
        if systemctl is-active --quiet sirtwist; then
            say "$(dpkg-query --show --showformat='${Package} ${Version}' sirtwist) is running." \
                "Open http://$(hostname).local"
            return
        fi
        sleep 1
    done
    say "The program is installed, but it doesn't start. The end of its log:"
    journalctl --unit sirtwist --lines 20 --no-pager >&2
    return 1
}

case ${1:-} in
install)
    mkdir -p "$kept"
    cp "$2" "$kept/new.deb"
    # A new Pi has no list of packages yet. Without a network, what is already there may do.
    apt-get update || say "The list of packages couldn't be renewed. Trying without."
    if ! put_in "$kept/new.deb"; then
        rm "$kept/new.deb"
        say "Installing failed."
        if [ -e "$current" ]; then
            say "Putting the version from before back in."
            put_in "$current"
        fi
        exit 1
    fi
    # Installing the same package twice mustn't push out the earlier one.
    if [ -e "$current" ] && ! cmp -s "$current" "$kept/new.deb"; then
        mv "$current" "$previous"
    fi
    mv "$kept/new.deb" "$current"
    sync
    /usr/lib/sirtwist/boot-settings || say "Without them, the Pi can't reach the Pico or the cameras."
    check
    ;;
rollback)
    if [ ! -e "$previous" ]; then
        say "There is no earlier package on this Pi."
        exit 1
    fi
    put_in "$previous"
    mv "$current" "$kept/new.deb"
    mv "$previous" "$current"
    mv "$kept/new.deb" "$previous"
    sync
    check
    ;;
*)
    say "Usage: $0 install <package> | $0 rollback"
    exit 2
    ;;
esac
