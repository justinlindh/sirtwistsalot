#!/bin/bash
# The part of install.sh that runs on the Pi, as root. Keeps two packages, the one in use and the
# one before it.
#
# What is to be installed is noted first. If the power is cut before it's done, the next start does
# it again, so the Pi ends up with a whole version.
# Usage: on-pi.sh install <package> | rollback | next | finish
set -uo pipefail

export DEBIAN_FRONTEND=noninteractive
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
kept=/var/lib/sirtwist-packages
! mountpoint --quiet /data || kept=/data/packages
# Tells install.sh to restart the Pi and ask again.
RESTART=10

say() { echo "$*" >&2; }
die() { say "$*"; exit 1; }
card() { [ ! -x /usr/sbin/sirtwist-card ] || /usr/sbin/sirtwist-card "$@"; }
is_protected() { [ -x /usr/sbin/sirtwist-card ] && sirtwist-card is-protected; }

put_in() {
    local covered=no result
    # The package can't replace a file that another lies over.
    if ! is_protected && mountpoint --quiet /etc/sirtwist.conf; then
        umount /etc/sirtwist.conf && covered=yes
    fi
    try_in "$1"
    result=$?
    [ $covered = no ] || mount --bind /data/sirtwist.conf /etc/sirtwist.conf
    return $result
}
try_in() {
    local options=(--yes --reinstall --allow-downgrades
        -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold)
    root dpkg --configure -a
    root apt-get install "${options[@]}" "$1" && return
    # A new Pi has no list of packages yet.
    root apt-get update && root apt-get install "${options[@]}" "$1" && return
    say "Trying without the network. If OpenOCD is missing then, the Pico can't be flashed."
    root apt-get install "${options[@]}" --no-install-recommends "$1"
}
root() { if is_protected; then sirtwist-card in-root "$@"; else "$@"; fi; }

# Points a name at a package, all at once.
point() { ln -s "$2" "$kept/$1.new" && mv -T "$kept/$1.new" "$kept/$1" && sync -f "$kept"; }
package() { readlink "$kept/$1.deb"; }
name_of() { echo "sirtwist_$(dpkg-deb --field "$1" Version).deb"; }

# Installs the package $1 of those that are kept.
change_to() {
    local before new=$1 file
    before=$(package current)
    echo "$new ${2:-0}" > "$kept/pending.new" && mv "$kept/pending.new" "$kept/pending" && sync -f "$kept"
    put_in "$kept/$new" || return 1
    root sirtwist-card initramfs || return 1
    if [ "$before" != "$new" ]; then
        [ -z "$before" ] || point previous.deb "$before"
        point current.deb "$new"
    fi
    rm "$kept/pending"
    for file in "$kept"/sirtwist_*.deb; do
        [ "${file##*/}" = "$(package current)" ] || [ "${file##*/}" = "$(package previous)" ] || rm "$file"
    done
    sync
}

# What is still to do until the machine runs and the card is protected.
next() {
    if ! is_protected && [ ! -s /boot/firmware/sirtwist-room.img ] && [ ! -e /var/lib/sirtwist-card/protected ]; then
        # Changes nothing by itself. It says why, if the card can't be protected.
        sirtwist-card setup && return $RESTART
    elif ! is_protected && [[ $(sirtwist-card status) != *"Making room: failed"* ]]; then
        return $RESTART
    fi
    for _ in {1..60}; do
        if systemctl is-active --quiet sirtwist; then
            say "$(dpkg-query --show --showformat='${Package} ${Version}' sirtwist) is running." \
                "Open http://$(hostname).local"
            sirtwist-card status | head -n 2 >&2
            return 0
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
    # Packages from before they had their versions as names
    for name in current previous; do
        if [ -f "$kept/$name.deb" ] && [ ! -L "$kept/$name.deb" ]; then
            to=$(name_of "$kept/$name.deb")
            mv "$kept/$name.deb" "$kept/$to" && point $name.deb "$to"
        fi
    done
    new=$(name_of "$2") || die "That isn't a package."
    cp "$2" "$kept/$new.part" && sync "$kept/$new.part" && mv "$kept/$new.part" "$kept/$new" ||
        die "There isn't enough room on the Pi."
    if [[ $(card status) == *"Making room: failed"* ]]; then
        rm /boot/firmware/sirtwist-room.img # Try again.
    fi
    was_protected=no
    ! is_protected || was_protected=yes
    if ! change_to "$new"; then
        say "Installing failed."
        [ -z "$(package current)" ] || { say "Putting the version from before back in."; change_to "$(package current)"; }
        rm -f "$kept/pending"
        exit 1
    fi
    card in-firmware /usr/lib/sirtwist/boot-settings ||
        say "Without the boot settings, the Pi can't reach the Pico or the cameras."
    [ $was_protected = no ] || exit $RESTART
    next
    ;;
rollback)
    [ -n "$(package previous)" ] || die "There is no earlier package on this Pi."
    change_to "$(package previous)" || die "Going back failed."
    ! is_protected || exit $RESTART
    next
    ;;
finish)
    # Called at the start of the Pi, for what a power cut has interrupted.
    read -r new tries < "$kept/pending"
    if [ "${tries:-0}" -ge 2 ]; then
        say "Finishing the update failed twice. Going back to the version from before."
        new=$(package current)
        rm "$kept/pending"
    fi
    if [ -n "$new" ] && change_to "$new" $((${tries:-0} + 1)); then
        say "The update is finished."
        # Tells the caller that the Pi is about to restart.
        ! is_protected || { systemctl --no-block reboot && exit 1; }
    fi
    exit 0
    ;;
next) next ;;
*)
    say "Usage: $0 install <package> | rollback | next"
    exit 2
    ;;
esac
