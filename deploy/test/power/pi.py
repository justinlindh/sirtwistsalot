"""An emulated Raspberry Pi with a card image. Stands in for the Pi's firmware, which QEMU lacks."""

import base64
import json
import os
import re
import subprocess
import time
import urllib.request
from pathlib import Path

os.environ["MTOOLS_SKIP_CHECK"] = "1"
WORK = Path("/work")
KEY = WORK / "key"
SSH = ["-q", "-i", str(KEY), "-o", "StrictHostKeyChecking=no", "-o", "UserKnownHostsFile=/dev/null",
       "-o", "ConnectTimeout=20", "-o", "BatchMode=yes"]
DTB = "bcm2710-rpi-3-b.dtb"

# The network would otherwise wait for services that take minutes in the emulator.
NETWORK = """[Unit]
DefaultDependencies=no
After=sysinit.target
Before=ssh.service
[Service]
ExecStart=/bin/sh -c 'modprobe cdc_ether; until ip link set usb0 up; do sleep 1; done; \
ip addr add 10.0.2.15/24 dev usb0; ip route add default via 10.0.2.2'
"""
# The emulated watchdog restarts the Pi as soon as anything touches it, and erasing takes forever.
QUIRKS = ("earlycon=pl011,mmio32,0x3f201000 console=ttyAMA1,115200 coherent_pool=1M loglevel=7 "
          "dwc_otg.fiq_enable=0 dwc_otg.fiq_fsm_enable=0 watchdog_disarm=0 systemd.watchdog_sec=0 "
          "systemd.mask=fstrim.service systemd.mask=fstrim.timer "
          "systemd.set_credential_binary=systemd.extra-unit.trial-network.service:"
          + base64.b64encode(NETWORK.encode()).decode() + " systemd.wants=trial-network.service ")
# Has nothing to do with the machine, and slows the emulator down.
FAST = "cloud-init=disabled " + "".join(f"systemd.mask={unit} " for unit in """
    NetworkManager.service NetworkManager-wait-online.service NetworkManager-dispatcher.service
    wpa_supplicant.service udisks2.service rpi-eeprom-update.service e2scrub_reap.service
    console-setup.service keyboard-setup.service avahi-daemon.service avahi-daemon.socket
    bluetooth.service hciuart.service apt-daily.timer apt-daily-upgrade.timer man-db.timer
    dpkg-db-backup.timer logrotate.timer sshswitch.service userconfig.service systemd-rfkill.socket
    getty@tty1.service serial-getty@ttyAMA1.service""".split())


def run(*command, **options):
    return subprocess.run([str(c) for c in command], check=True, **options)


def output(*command):
    return run(*command, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL).stdout


def partitions(image):
    return json.loads(output("sfdisk", "-J", image))["partitiontable"]["partitions"]


def layer_over(base, card):
    """An image that holds only what differs from `base`."""
    Path(card).unlink(missing_ok=True)
    run("qemu-img", "create", "-q", "-f", "qcow2", "-b", base, "-F", "raw", card)
    return card


class Pi:
    def __init__(self, card, folder, less=FAST):
        """`less` are words for the kernel that leave out what a test doesn't need."""
        self.card, self.folder, self.less = Path(card), Path(folder), less
        self.port = 2222
        self.folder.mkdir(exist_ok=True)
        self.serial = self.folder / "serial.log"

    def boot_files(self, *names):
        """Reads files of the boot partition, as the firmware does at each start."""
        start = self.folder / "start"
        kind = "qcow2" if self.card.suffix == ".qcow2" else "raw"
        run("qemu-img", "dd", "-U", "-f", kind, "-O", "raw", f"if={self.card}", f"of={start}", "bs=1M",
            "count=520", stderr=subprocess.DEVNULL)
        offset = partitions(start)[0]["start"] * 512
        for name in names:
            run("mcopy", "-n", "-o", "-i", f"{start}@@{offset}", f"::{name}", self.folder / name)

    def start(self):
        self.boot_files("kernel8.img", "initramfs8", DTB, "cmdline.txt")
        # Bluetooth would take the only serial port that the emulator shows.
        run("fdtput", "-r", self.folder / DTB, "/soc/serial@7e201000/bluetooth")
        # The Pi 3's own controller for the card loses data in the emulator under load. This is the
        # other one, with the kernel's general SDHCI driver, as on later Pis.
        for node, name, *values in [("mmc@7e202000", "status", "disabled"), ("mmcnr@7e300000", "status", "disabled"),
                                    ("mmc@7e300000", "compatible", "brcm,bcm2835-sdhci"),
                                    ("mmc@7e300000", "status", "okay")]:
            run("fdtput", "-t", "s", self.folder / DTB, f"/soc/{node}", name, *values)
        words = (self.folder / "cmdline.txt").read_text().splitlines()[0]
        assert "root=" in words, f"the Pi couldn't start with {words!r}"
        words = re.sub(r"console=(serial0|tty1)\S*", "", words)
        kind = "qcow2" if self.card.suffix == ".qcow2" else "raw"
        self.serial.unlink(missing_ok=True)
        # Whatever the card has confirmed survives the emulator's end. The kernel sees to that for a plain image.
        # The other kind has lists that the emulator would keep to itself.
        cache = "unsafe" if kind == "raw" else "writethrough"
        command = [
            "qemu-system-aarch64", "-M", "raspi3b", "-kernel", self.folder / "kernel8.img",
            "-initrd", self.folder / "initramfs8", "-dtb", self.folder / DTB,
            "-append", QUIRKS + self.less + words, "-display", "none", "-monitor", "none",
            "-no-reboot", "-serial", f"file:{self.serial}",
            "-drive", f"file={self.card},if=sd,format={kind},cache={cache},file.locking=off",
            "-netdev", f"user,id=n,hostfwd=tcp:127.0.0.1:{self.port}-:22,"
                       f"hostfwd=tcp:127.0.0.1:{self.port + 1}-:80",
            "-device", "usb-net,netdev=n",
        ]
        self.began = time.time()
        # Tells apart the Pi's faults and those of a full disk here, for example.
        with open(self.folder / "emulator.log", "w") as log:
            self.emulator = subprocess.Popen([str(c) for c in command], stderr=log)
        return self

    def is_off(self):
        return self.emulator.poll() is not None

    def start_if_off(self):
        """After a restart that the Pi has ordered itself."""
        if self.is_off():
            began = self.began
            self.start()
            self.began = began

    def cut_power(self):
        self.emulator.kill()
        self.emulator.wait()

    def shut_down(self):
        self.ssh("sudo poweroff", check=False)
        try:
            self.emulator.wait(300)
        except subprocess.TimeoutExpired:
            self.cut_power()

    def ssh(self, command, check=True, timeout=1800):
        result = subprocess.run(["ssh", *SSH, "-p", str(self.port), "pi@127.0.0.1", command],
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=timeout)
        text = result.stdout.decode(errors="replace")
        assert not check or result.returncode == 0, f"{command!r} failed: {text}"
        return text

    def until(self, ready, limit=1800):
        """Waits for something that raises until it works, and returns what it returns."""
        while True:
            self.start_if_off()
            try:
                return ready()
            except (AssertionError, OSError, subprocess.TimeoutExpired):
                assert time.time() - self.began < limit, "the Pi didn't come up"
                time.sleep(2)

    def until_ssh(self):
        self.until(lambda: self.ssh("true", timeout=60))

    def api(self, path, body=None, method=None, timeout=60):
        data = None if body is None else json.dumps(body).encode()
        request = urllib.request.Request(f"http://127.0.0.1:{self.port + 1}{path}", data, method=method,
                                         headers={"content-type": "application/json"})
        with urllib.request.urlopen(request, timeout=timeout) as answer:
            content = answer.read()
        return json.loads(content) if content[:1] in b"{[" and content else content
