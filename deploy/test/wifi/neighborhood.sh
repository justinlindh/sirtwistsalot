#!/bin/bash
# Other people's Wi-Fi, made of the kernel's simulated radios. Each one is in a network namespace of its own, so
# it has nothing to do with the Pi but what goes through the air.
# Usage: neighborhood.sh on <radio 1-3> <name> <password> [no-address|hidden|wpa3]... | off <radio>
#        neighborhood.sh phone <radio> <name> <password> | in-phone <radio> <command>...
set -euo pipefail

what=$1 n=$2 radio=wlan$2 space=air$2 run=/run/air$2

inside() { ip netns exec "$space" "$@"; }
prepare() {
    if [ ! -e "/run/netns/$space" ]; then
        ip netns add "$space"
        iw phy "phy$n" set netns name "$space"
        inside ip link set lo up
    fi
    rm -rf "$run" && mkdir "$run"
}
off() {
    for pid in "$run"/*.pid; do [ ! -e "$pid" ] || kill "$(cat "$pid")" 2> /dev/null || true; done
    rm -rf "$run"
    [ ! -e "/run/netns/$space" ] || inside ip addr flush dev "$radio"
    sleep 1
}
supplicant() {
    { echo "ctrl_interface=$run/control"; cat; } > "$run/supplicant.conf"
    inside wpa_supplicant -B -P "$run/supplicant.pid" -i "$radio" -c "$run/supplicant.conf" > /dev/null
}

case $what in
on)
    off
    prepare
    key="key_mgmt=WPA-PSK" more="" address=yes
    for option in "${@:5}"; do
        case $option in
        no-address) address=no ;;
        hidden) more="ignore_broadcast_ssid=1" ;;
        wpa3) key=$'key_mgmt=SAE\nieee80211w=2' ;;
        esac
    done
    supplicant <<END
network={
ssid="$3"
psk="$4"
mode=2
frequency=$((2407 + 25 * n))
proto=RSN
pairwise=CCMP
$key
$more
}
END
    inside ip addr add "192.168.5$n.1/24" dev "$radio"
    [ $address = no ] || inside dnsmasq --interface="$radio" --bind-interfaces --port=0 --conf-file=/dev/null \
        --dhcp-range="192.168.5$n.10,192.168.5$n.99,1h" --pid-file="$run/dhcp.pid" --dhcp-leasefile="$run/leases"
    ;;
off) off ;;
phone)
    off
    prepare
    supplicant <<END
network={
ssid="$3"
psk="$4"
}
END
    printf '#!/bin/sh\n[ "$1" != bound ] || { ip addr flush dev $interface; ip addr add $ip/$mask dev $interface;
        ip route add default via $router; echo "$ip $router $dns" > %s/address; }\n' "$run" > "/tmp/$space"
    chmod +x "/tmp/$space" # Not in /run, where nothing may be executed.
    ip netns exec "$space" busybox udhcpc -f -i "$radio" -s "/tmp/$space" -t 30 -T 2 > /dev/null 2>&1 &
    echo $! > "$run/dhcp.pid"
    ;;
in-phone) inside "${@:3}" ;;
esac
