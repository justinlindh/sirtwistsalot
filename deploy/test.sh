#!/bin/bash
# Installs, updates, runs and removes the package in a container, with the real systemd.
# Usage: test.sh <package>. Needs Podman, whose containers can run systemd.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
deb=$(realpath "$1")
podman build --quiet --tag localhost/sirtwist-test --build-context build="$here/container" "$here/test"

folder=$(mktemp -d)
box=
end() {
    code=$?
    [ $code = 0 ] || in_box journalctl --unit sirtwist --no-pager --lines 40 || true
    [ -z "$box" ] || podman rm --force --time 0 "$box" > /dev/null
    rm -rf "$folder"
    if [ $code = 0 ]; then echo "Everything passed."; else echo "FAILED"; fi
}
trap end EXIT
in_box() { podman exec "$box" "$@"; }
step() { echo "== $*"; }
no() { if "$@"; then echo "this should have been refused: $*" >&2; exit 1; fi; }

cp "$deb" "$folder/first.deb"
cp "$here/on-pi.sh" "$here/test/flash.tcl" "$folder/"
# A newer version of the same package, for the update.
podman run --rm --volume "$folder:/test" localhost/sirtwist-test sh -ec '
    dpkg-deb --raw-extract /test/first.deb /newer
    sed -i "s/^Version: .*/&.newer/" /newer/DEBIAN/control
    dpkg-deb --root-owner-group -Zzstd --build /newer /test/newer.deb
    cp /newer/usr/lib/systemd/system/sirtwist.service /test/'

# Runs the Arm program through the emulator, which also makes it believe that it's on a Pi.
{
    printf '[Service]\nExecStart=\n'
    sed -n '/^ExecStart=/,/[^\\]$/p' "$folder/sirtwist.service" |
        sed 's|^ExecStart=|&/usr/bin/qemu-aarch64 -L /pretend |'
} > "$folder/emulate.conf"

box=$(podman run --detach --systemd=always --cap-add SYS_ADMIN --volume "$folder:/test:ro" \
    localhost/sirtwist-test)
in_box sh -c 'until systemctl is-system-running 2> /dev/null | grep -Eq "running|degraded"; do sleep 0.2; done'
in_box sh -c '
    mkdir -p /pretend/proc/device-tree/aliases /etc/systemd/system/sirtwist.service.d /boot/firmware
    printf "Raspberry Pi 5 Model B" > /pretend/proc/device-tree/model
    printf "/axi/pcie@1000120000/rp1/gpio@d0000" > /pretend/proc/device-tree/aliases/gpio0
    printf "#!/bin/sh\nexec /usr/bin/qemu-aarch64 -L /pretend /usr/bin/openocd \"\$@\"\n" > /usr/local/bin/openocd
    chmod +x /usr/local/bin/openocd
    cp /test/emulate.conf /etc/systemd/system/sirtwist.service.d/
    echo "arm_boost=1" > /boot/firmware/config.txt
    echo "console=serial0,115200 console=tty1 root=x rootwait" > /boot/firmware/cmdline.txt'

# shellcheck disable=SC2016
version() { in_box dpkg-query --show --showformat='${Version}' sirtwist; }
process() { in_box systemctl show --property MainPID --value sirtwist; }
api() { in_box curl --silent --show-error --max-time 20 --output /dev/null --write-out '%{http_code}' "$@"; }
new_process() {
    for _ in {1..120}; do
        now=$(process)
        if [ "$now" != 0 ] && [ "$now" != "$1" ] && in_box systemctl is-active --quiet sirtwist; then return; fi
        sleep 0.5
    done
    echo "the program didn't start again" >&2
    return 1
}

step "Install"
in_box bash /test/on-pi.sh install /test/first.deb
first=$(version)
no in_box bash /test/on-pi.sh rollback
in_box systemd-analyze verify sirtwist.service
no in_box sh -c 'journalctl --boot | grep "ordering cycle"'
in_box systemctl is-enabled sirtwist
in_box id sirtwist | grep bluetooth
# Only a build with Bluetooth needs this library.
# shellcheck disable=SC2016
in_box dpkg-query --show --showformat='${Depends}\n' sirtwist | grep libdbus
in_box ls -l /var/lib/sirtwist
in_box sirtwist-card status | grep 'Not protected' # A container has no memory card.
in_box grep -qx 'dtparam=uart0=on' /boot/firmware/config.txt
for port in 2 3 4; do in_box grep -qx "dtoverlay=uart$port-pi5" /boot/firmware/config.txt; done
no in_box grep -q serial0 /boot/firmware/cmdline.txt

# This container leaves out all documents.
in_box dpkg-deb --contents /test/first.deb | grep usr/share/doc/sirtwist/licenses.txt
in_box grep -q rfkill /usr/lib/systemd/system/bluetooth.service.d/sirtwist.conf

step "Writing the Pico's program: a power cut never leaves half of it"
# shellcheck disable=SC2016
in_box sh -c 'sed -n "/^proc flash_pico/,\$p" /usr/lib/sirtwist/pico.cfg > /tmp/flash.cfg'
in_box env FOLDER=/usr/lib/sirtwist openocd -f /tmp/flash.cfg -f /test/flash.tcl > "$folder/flash.log" 2>&1 ||
    { tail "$folder/flash.log"; exit 1; }
grep "no half program" "$folder/flash.log"
# The whole file, as far as it goes without pins.
no in_box openocd -f /usr/lib/sirtwist/pico.cfg -c 'flash_pico /usr/lib/sirtwist' > "$folder/flash.log" 2>&1
grep "Cannot open LinuxGPIOD chip" "$folder/flash.log"

step "The web page, on port 80 and by name"
in_box curl --silent http://localhost/ | grep -i '<title>'
sent=(--request POST --header 'Host: sirtwist.local' http://localhost/api/stop)
test "$(api --header 'Origin: http://sirtwist.local' "${sent[@]}")" = 204
test "$(api --header 'Origin: http://evil.example' "${sent[@]}")" = 403

if [ -e "$here/../screen/build.sh" ]; then
    test "$(api http://localhost/screen/screen.js)" = 200
fi

step "Shipped tables are used"
no in_box sh -c 'ls /var/lib/sirtwist/*/tables'

step "Restart from the page"
old=$(process)
test "$(api --request POST http://localhost/api/system/restart)" = 202
new_process "$old"

step "Restart after a crash, and after getting stuck"
old=$(process)
in_box kill -ABRT "$old"
new_process "$old"
old=$(process)
in_box kill -STOP "$old"
new_process "$old"
in_box journalctl --unit sirtwist --no-pager | grep -i 'watchdog timeout'

step "The program's user can do nothing else to the system"
as_user() { in_box systemd-run --quiet --wait --pipe -p User=sirtwist -p NoNewPrivileges=yes "$@"; }
no as_user systemctl stop sirtwist.service
no as_user systemctl restart sirtwist.service
no as_user systemctl restart dbus.service
no as_user systemctl halt
may() { in_box pkcheck --action-id "org.freedesktop.$1" --process "$(process)"; }
for order in reboot power-off; do
    may login1.$order
    may login1.$order-multiple-sessions
    no may login1.$order-ignore-inhibit
done
no may systemd1.manage-units
for action in settings.modify.system network-control wifi.scan wifi.share.protected enable-disable-wifi; do
    may NetworkManager.$action
done
for action in enable-disable-network reload settings.modify.hostname settings.modify.global-dns checkpoint-rollback; do
    no may NetworkManager.$action
done

step "Without a radio, the page says so and everything else works"
# It says so only after a minute, since the program is often ready before NetworkManager is.
timeout 90 bash -c "until podman exec '$box' curl --silent http://localhost/api/wifi |
    grep '\"now\":{\"kind\":\"missing\"}'; do sleep 1; done"

step "Update, keeping the choice of hardware"
in_box sed -i 's/^# The two cameras.*/&, kept/' /etc/sirtwist.conf
in_box bash /test/on-pi.sh install /test/newer.deb
test "$(version)" = "$first.newer"
in_box grep -q ', kept' /etc/sirtwist.conf

step "Installing the same again keeps the earlier package. Then back, and forth"
in_box bash /test/on-pi.sh install /test/newer.deb
in_box bash /test/on-pi.sh rollback
test "$(version)" = "$first"
in_box grep -q ', kept' /etc/sirtwist.conf
in_box bash /test/on-pi.sh rollback
test "$(version)" = "$first.newer"

step "A machine with nothing connected starts, and the page says what's missing"
in_box sed -i 's/=mock$/=real/' /etc/sirtwist.conf
in_box systemctl restart sirtwist
sleep 3
test "$(api http://localhost/api/state)" = 200
in_box curl --silent http://localhost/api/state | grep '"link_up":false' | grep --only-matching '"code":"link_down"'
# Then it has tried to restart the Pico and to write its program.
in_box sh -c 'until curl --silent http://localhost/api/state | grep --only-matching pico_unreachable; do sleep 0.5; done'
said=$(in_box journalctl --unit sirtwist --no-pager "_PID=$(process)" | grep -c "The port to the Pico, /dev/ttyAMA0, can't be opened")
test "$said" = 1
in_box ls /var/lib/sirtwist/motion-real-cameras-real
in_box sed -i 's/=real$/=mock/' /etc/sirtwist.conf
in_box systemctl restart sirtwist

step "Real cameras that are missing hold nothing up, and the page says so"
in_box sed -i 's/^CAMERAS=.*/CAMERAS=real/' /etc/sirtwist.conf
in_box systemctl restart sirtwist
sleep 5
test "$(api http://localhost/api/state)" = 200
in_box curl --silent http://localhost/api/state | grep '"top_camera_up":false,"lower_camera_up":false'
in_box systemctl is-active sirtwist
in_box ls /var/lib/sirtwist/motion-mock-cameras-real/camera-tuning.json
in_box sed -i 's/^CAMERAS=.*/CAMERAS=mock/' /etc/sirtwist.conf
in_box systemctl restart sirtwist
# The emulator only takes the program itself, so the one for the cameras is started by hand.
camera() { in_box qemu-aarch64 -L / /usr/lib/sirtwist/sirtwist-camera "$@"; }
camera list | grep 'libcamera v0.* 0 cameras'

step "A missing touchscreen holds nothing up"
in_box sed -i 's/^SCREEN=.*/SCREEN=real/' /etc/sirtwist.conf
in_box systemctl restart sirtwist
sleep 5
test "$(api http://localhost/api/state)" = 200
in_box curl --silent http://localhost/api/system | grep '"screen":null'
said=$(in_box journalctl --unit sirtwist --no-pager "_PID=$(process)" | grep -c 'No touchscreen: /dev/ttyAMA4')
test "$said" = 1

step "Looking for famous solves can be switched off, and needs no line in the file"
updates() { in_box sh -c "tr '\\0' ' ' < /proc/$(process)/cmdline" | grep -q -- "--famous-updates $1 "; }
updates auto
in_box sed -i 's/^FAMOUS_UPDATES=.*/FAMOUS_UPDATES=off/' /etc/sirtwist.conf
in_box systemctl restart sirtwist
updates off
in_box sed -i '/^FAMOUS_UPDATES=/d' /etc/sirtwist.conf
in_box systemctl restart sirtwist
updates auto
test "$(api http://localhost/api/famous)" = 200

step "Real mats and smart cubes are looked for by themselves, and missing ones hold nothing up"
receivers() { in_box curl --silent http://localhost/api/system | grep --only-matching '"receivers":.*'; }
again() { in_box systemctl restart sirtwist && sleep 8 && test "$(api http://localhost/api/state)" = 200; }
in_box sed -i '/^MATS=/d; /^SMART_CUBES=/d' /etc/sirtwist.conf # A file from an earlier version.
again
receivers | grep 'Mat 1.*ttyAMA2.*Mat 2.*ttyAMA3.*there is no Bluetooth'
said=$(in_box journalctl --unit sirtwist --no-pager "_PID=$(process)" | grep -c 'No speed mat\|No real smart cubes')
test "$said" = 3
in_box sh -c 'printf "MATS=off\nSMART_CUBES=off\n" >> /etc/sirtwist.conf'
again
receivers | grep '"receivers":\[\]'

step "Remove, then purge"
in_box apt-get remove --yes sirtwist > /dev/null
no in_box test -e /usr/bin/sirtwist
in_box test -e /etc/sirtwist.conf
in_box sh -c 'ls /var/lib/sirtwist/*/sirtwist.db'
in_box apt-get purge --yes sirtwist > /dev/null
no in_box test -e /etc/sirtwist.conf
no in_box test -e /var/lib/sirtwist

step "Shut down from the page"
in_box apt-get install --yes /test/first.deb > /dev/null
in_box systemctl is-active sirtwist
test "$(api --request POST http://localhost/api/system/shutdown)" = 202
timeout 60 podman wait "$box"
