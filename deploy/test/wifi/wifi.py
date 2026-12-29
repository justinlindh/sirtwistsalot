"""Takes the machine from one Wi-Fi to another, on the real Raspberry Pi OS with simulated radios. See
test-wifi.sh."""

import base64
import json
import random
import re
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, "/deploy/test/power")
from pi import FAST, WORK, Pi, run  # noqa: E402
from power import PROTECTED, prepare, say  # noqa: E402

OWN = "Sir Twists-a-Lot"
SAVED = "/etc/NetworkManager/system-connections"
# As Raspberry Pi Imager writes it.
FROM_IMAGER = """network:
  version: 2
  wifis:
    wlan0:
      dhcp4: true
      regulatory-domain: "US"
      access-points:
        "Home":
          password: "home-password"
      optional: true
"""
# The option for the regions leaves the radios few channels. Listening on all would take the emulator longer than
# NetworkManager waits. The machine gets the first radio. The others belong to the neighborhood, and the cable is only for the test.
FILES = [
    ("/etc/modules-load.d/trial.conf", "mac80211_hwsim\n"),
    ("/etc/modprobe.d/trial.conf", "options mac80211_hwsim radios=4 regtest=5\n"),
    ("/etc/NetworkManager/conf.d/90-trial.conf",
     "[keyfile]\nunmanaged-devices=interface-name:usb0;interface-name:wlan1;interface-name:wlan2;interface-name:wlan3\n"),
]
NEEDED = " ".join(word for word in FAST.split() if not re.search("NetworkManager.service|wpa_supplicant", word)) + " "


class Machine:
    """The Pi in its neighborhood, which has to be set up again after every start."""

    def __init__(self):
        folder = Path(tempfile.mkdtemp(dir=WORK))
        run("cp", "--sparse=always", PROTECTED, folder / "card.img")
        self.pi = Pi(folder / "card.img", folder, NEEDED)
        self.air = {}

    def start(self):
        self.pi.start()
        # With them open, the mock draws pictures all the time, which is too much for the emulator.
        for part in ("lever", "lid"):
            self.pi.until(lambda: self.pi.api("/api/mock/actions", {"kind": part, "closed": True}))
        self.pi.until_ssh()
        script = base64.b64encode(Path("/deploy/test/wifi/neighborhood.sh").read_bytes()).decode()
        # Without its own name there, each sudo would ask a name server that doesn't exist.
        self.pi.ssh("grep -q sirtwist /etc/hosts || echo 127.0.1.1 sirtwist | sudo tee -a /etc/hosts")
        self.pi.ssh(f"echo {script} | base64 -d > /tmp/neighborhood.sh")
        # The newest first, or the machine would take an older one before that is there.
        for radio, network in reversed(self.air.items()):
            self.neighborhood("on", radio, *network)
        if self.air and not self.wifi()["own"]["chosen"]:
            # In the emulator the neighborhood comes so late that the machine may have opened its own.
            self.root(f"nmcli connection down \"{OWN}\"", check=False)
        return self

    def cut_power(self):
        self.pi.cut_power()
        time.sleep(1)

    def restart(self):
        self.cut_power()
        return self.start()

    def neighborhood(self, *words):
        return self.root("bash /tmp/neighborhood.sh " + " ".join(f"'{w}'" for w in words))

    def on(self, radio, *network):
        self.air[radio] = network
        self.neighborhood("on", radio, *network)

    def off(self, radio):
        del self.air[radio]
        self.neighborhood("off", radio)

    def root(self, command, check=True):
        quoted = command.replace("'", "'\\''")
        return self.pi.ssh(f"sudo bash -c '{quoted}'", check).strip()

    def wifi(self):
        return self.pi.api("/api/wifi")

    def until(self, what, limit=240):
        began = time.time()
        while True:
            try:
                now = self.wifi()
                if what(now):
                    return now, time.time() - began
            except OSError:
                now = "no answer"
            assert time.time() - began < limit, f"it never came: {now}"
            time.sleep(1)

    def until_in(self, name, limit=240):
        now, took = self.until(lambda w: w["now"]["kind"] == "joined" and w["now"]["name"] == name, limit)
        say(f"In {name} after {took:.0f} s, as {now['ip']}")
        return now

    def join(self, name, password=None, hidden=False):
        self.pi.api("/api/wifi/join", {"name": name, "password": password, "hidden": hidden})

    def refused(self, code, name, password=None, **more):
        """A try that has to fail, and to end where it began."""
        before = self.wifi()["now"]
        saved = self.saved()
        self.join(name, password, **more)
        now, took = self.until(lambda w: w["failed"] and w["now"]["kind"] == before["kind"])
        assert now["now"].get("name") == before.get("name"), now
        assert now["failed"]["problem"]["code"] == code, now["failed"]
        assert self.saved() == saved
        say(f"Back after {took:.0f} s: {now['failed']['problem']['message']}")

    def saved(self):
        """What is on the data partition: every file with its rights, and what it says about the network."""
        return self.root(f"cd /data/network && stat --format '%n %a %U' . * && grep -HE '^(ssid|psk|autoconnect-priority)=' *")

    def own_password(self):
        return self.root(f"sed -n s/^psk=//p \"{SAVED}/{OWN}.nmconnection\"")

    def phone_asks(self, host, path, body=None):
        """What a phone's browser would do. It looks the name up in the machine's network first."""
        address = host if host[0].isdigit() else \
            self.neighborhood("in-phone", 3, "busybox", "nslookup", "-type=a", host, "10.42.0.1").split()[-1]
        data = ["--header", "content-type: application/json", "--data", json.dumps(body)] if body else []
        return self.neighborhood("in-phone", 3, "curl", "--silent", "--show-error", "--max-time", 30, "--include",
                              "--resolve", f"{host}:80:{address}", *data, f"http://{host}{path}")


def check_take_over(m):
    now = m.until_in("Home")
    assert now["known"] == ["Home"], now
    assert not now["cable"]
    saved = m.saved()
    assert ". 700 root" in saved and "Home.nmconnection 600 root" in saved and "psk=home-password" in saved, saved
    left = m.root("ls /run/NetworkManager/system-connections; grep -l wifis: /etc/netplan/*", check=False)
    assert "netplan-" not in left and "/etc/netplan" not in left, left
    assert "ordering cycle" not in m.root("journalctl --boot --no-pager")
    assert "Permission denied" in m.pi.ssh(f"cat {SAVED}/* /data/network/*", check=False)
    say("The Wi-Fi from Raspberry Pi Imager is on the data partition, for root only")


def check_going_back(m):
    m.on(2, "Shop", "shop-password")
    m.until(lambda w: any(n["name"] == "Shop" for n in w["nearby"]))
    m.refused("wifi_password", "Shop", "not-the-password")
    m.refused("wifi_out_of_reach", "Nowhere", "some-password")
    m.on(2, "Shop", "shop-password", "no-address")
    m.refused("wifi_no_address", "Shop", "shop-password")


def check_kinds(m):
    m.on(2, "Hidden one", "hidden-password", "hidden")
    m.join("Hidden one", "hidden-password", hidden=True)
    m.until_in("Hidden one")
    m.restart()
    m.until_in("Hidden one")
    m.join("Home")
    m.until_in("Home")
    m.on(2, "Third version", "wpa3-password", "wpa3")
    m.until(lambda w: any(n["name"] == "Third version" for n in w["nearby"]))
    m.join("Third version", "wpa3-password")
    m.until_in("Third version")
    m.join("Home")
    m.until_in("Home")
    for name in ("Hidden one", "Third version"):
        m.pi.api("/api/wifi/forget", {"name": name})
    assert m.wifi()["known"] == ["Home"]


def check_lasting(m, times=3):
    """Cuts the power around the moment at which the new network is saved."""
    m.on(2, "Shop", "shop-password")
    found = []
    for _ in range(times):
        m.until(lambda w: any(n["name"] == "Shop" for n in w["nearby"]))
        m.join("Shop", "shop-password")
        m.until(lambda w: w["now"].get("name") == "Shop" and w["now"]["kind"] == "joining", 20)
        log = "journalctl --boot --unit NetworkManager --no-pager | grep -c 'wlan0.*Activation: successful'"
        before = int(m.root(log, check=False))
        m.root(f"until [ $({log}) -gt {before} ]; do sleep 0.02; done")
        time.sleep(random.uniform(0, 1.5))
        m.restart()
        now = m.until(lambda w: w["now"]["kind"] == "joined")[0]
        found.append(now["known"][0])
        assert "Home" in now["known"] and now["now"]["name"] in now["known"], now
        broken = m.root("find /data/network -size 0; ls /data/network", check=False)
        say(f"After a cut in the moment of saving, {found[-1]} comes first. Files: {broken.splitlines()}")
        if found[-1] == "Shop":
            m.join("Home")
            m.until_in("Home")
            m.pi.api("/api/wifi/forget", {"name": "Shop"})
    m.join("Shop", "shop-password")
    m.until_in("Shop")
    m.restart()
    m.until_in("Shop")
    m.pi.api("/api/wifi/forget", {"name": "Home"})
    m.restart()
    now = m.until_in("Shop")
    assert now["known"] == ["Shop"], now
    say("What was forgotten stays forgotten, though Raspberry Pi Imager had set it up")


def check_own_network(m):
    m.air.clear()
    m.restart()
    began = m.pi.until(lambda: m.pi.api("/api/system"))["uptime_s"]
    now, took = m.until(lambda w: w["now"]["kind"] == "own")
    say(f"Its own network opened {began + took:.0f} s after the program's start")
    password = m.own_password()
    assert re.fullmatch("[a-z2-9]{10}", password), password

    def join_as_phone():
        m.neighborhood("phone", 3, OWN, password)
        m.root("for i in {1..60}; do [ ! -e /run/air3/address ] || exit 0; sleep 1; done; exit 1")
        address = m.root("cat /run/air3/address")
        say(f"A phone joined it, and got {address}")
        assert address.startswith("10.42.0.") and address.endswith(" 10.42.0.1 10.42.0.1"), address

    join_as_phone()
    asked = m.phone_asks("captive.apple.com", "/hotspot-detect.html")
    assert "302 Found" in asked and "location: http://10.42.0.1/#/wifi" in asked, asked
    assert "Sir Twists-a-Lot" in m.phone_asks("10.42.0.1", "/")
    say("Whatever it asks for leads to the Wi-Fi page")

    m.on(2, "New place", "new-password")
    m.phone_asks("10.42.0.1", "/api/wifi/join", {"name": "New place", "password": "not this one"})
    now = m.until(lambda w: w["failed"] and w["now"]["kind"] == "own")[0]
    assert now["failed"]["problem"]["code"] == "wifi_password", now
    say("A wrong password brings its own network back")
    join_as_phone()
    m.phone_asks("10.42.0.1", "/api/wifi/join", {"name": "New place", "password": "new-password"})
    m.until_in("New place")
    assert m.root("iw dev wlan0 info").count("type managed") == 1
    m.neighborhood("off", 3)


def check_late_router(m):
    m.air.clear()
    password = m.own_password()
    m.restart()
    m.until(lambda w: w["now"]["kind"] == "own")
    assert m.own_password() == password, "its password has changed"
    m.on(2, "New place", "new-password")
    # Asking the program would count as somebody using the page.
    began = time.time()
    m.root("for i in {1..500}; do nmcli -t -f NAME con show --active | grep -qx \"New place\" && exit 0; sleep 1; done; exit 1")
    say(f"A router that started late was found after {time.time() - began:.0f} s")
    m.until_in("New place")


def check_chosen(m):
    """Its own network on purpose, though a known one is near."""
    m.air = {1: ("Home", "home-password")}
    m.restart()
    m.until_in("Home")
    m.pi.api("/api/wifi/own", {})
    m.until(lambda w: w["now"]["kind"] == "own" and w["own"]["chosen"])
    assert m.wifi()["own"]["password"] == m.own_password()
    for _ in range(2):
        m.restart()
        now, took = m.until(lambda w: w["now"]["kind"] == "own")
        assert now["own"]["chosen"]
        time.sleep(90)
        assert m.wifi()["now"]["kind"] == "own"
    say(f"Chosen on purpose, its own network is back after a restart, after {took:.0f} s")
    m.join("Home")
    m.until_in("Home")
    m.restart()
    m.until_in("Home")
    assert not m.wifi()["own"]["chosen"]


def check_cable(m):
    m.air.clear()
    m.restart()
    m.until(lambda w: w["now"]["kind"] == "own")
    # From now on the test's own cable is one that the machine knows of.
    m.root("sed -i s/interface-name:usb0.// /etc/NetworkManager/conf.d/90-trial.conf")
    m.root("nmcli general reload && nmcli device set usb0 managed yes")
    now, took = m.until(lambda w: w["cable"] and w["now"]["kind"] == "alone")
    say(f"With a cable its own network ended after {took:.0f} s. The address is {now['ip']}")
    time.sleep(90)
    assert m.wifi()["now"]["kind"] == "alone"


def check_rights(m):
    """The program's user can do nothing else to the network."""
    def may(action):
        pid = m.root("systemctl show --property MainPID --value sirtwist")
        return m.root(f"pkcheck --action-id org.freedesktop.NetworkManager.{action} --process {pid} && echo yes", check=False).endswith("yes")
    for action in ("settings.modify.system", "network-control", "wifi.scan", "wifi.share.protected", "enable-disable-wifi"):
        assert may(action), action
    for action in ("enable-disable-network", "reload", "sleep-wake", "wifi.share.open", "settings.modify.hostname",
                   "settings.modify.global-dns", "checkpoint-rollback", "enable-disable-connectivity-check"):
        assert not may(action), action
    say("The program may do no more than it needs")


def check_lost_data(m):
    """The data partition is beyond repair, so the networks have to come from their copy."""
    m.air = {1: ("Home", "home-password"), 2: ("Shop", "shop-password")}
    m.restart()
    m.until(lambda w: any(n["name"] == "Shop" for n in w["nearby"]))
    m.join("Shop", "shop-password")
    m.until_in("Shop")
    before = m.saved()
    time.sleep(20)  # Until it's copied
    m.root("dd if=/dev/zero of=$(findmnt -no SOURCE /data) bs=1M count=300 conv=fsync 2> /dev/null", check=False)
    m.restart()
    m.until_in("Shop")
    assert "data=remade" in m.root("cat /run/sirtwist-storage")
    assert m.saved() == before
    say("After the data partition was made anew, every network is back")


def check_secrets(m):
    secrets = ["home-password", "shop-password", "not-the-password", m.own_password()]
    # Without what sudo writes about the commands of this test
    log = m.root("journalctl --no-pager | grep -v sudo") + m.root("cat /data/sirtwist/*/log.txt", check=False)
    report = m.pi.api("/api/system/report").decode(errors="replace") + json.dumps(m.pi.api("/api/system/backup"))
    assert "NetworkManager" in log and "state.json" in report
    for secret in secrets:
        for line in (log + report).splitlines():
            assert secret not in line, f"{secret} got out: {line[:300]}"
    say("No password is in the log, the bug report or the backup")


CHECKS = [check_take_over, check_rights, check_going_back, check_secrets, check_kinds, check_lasting,
          check_own_network, check_late_router, check_chosen, check_cable, check_lost_data]


def story(first=0):
    m = Machine()
    m.air = {1: ("Home", "home-password")}
    m.start()
    for number, check in enumerate(CHECKS[first:], first):
        say(f"── {number}. {check.__name__}")
        check(m)
    m.cut_power()
    say("Everything passed.")


if __name__ == "__main__":
    if sys.argv[1] == "prepare":
        # The data partition takes a smaller part of a large card, so making room moves less.
        prepare(FROM_IMAGER, FILES, NEEDED, gigabytes=64)
    else:
        story(*(int(a) for a in sys.argv[2:3]))
