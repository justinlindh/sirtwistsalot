"""Takes the power away from an emulated Pi. See test-power.sh."""

import json
import os
import random
import re
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

from pi import FAST, KEY, WORK, Pi, layer_over, output, partitions, run

STOCK, READY, PROTECTED = WORK / "stock.img", WORK / "ready.img", WORK / "protected.img"
PACKAGES = "/home/pi/packages"
RESTART = 10  # from on-pi.sh

USER = """#cloud-config
hostname: sirtwist
users:
- name: pi
  groups: users,adm,sudo
  shell: /bin/bash
  lock_passwd: true
  sudo: ALL=(ALL) NOPASSWD:ALL
  ssh_authorized_keys:
  - {key}
enable_ssh: true
ssh_pwauth: false
"""


# With them open, the mock draws pictures all the time, and the emulator runs out of memory over that.
CLOSE = """(for part in lever lid; do
until curl -sf -H 'content-type: application/json' -d "{\\"kind\\":\\"$part\\",\\"closed\\":true}" \
http://localhost/api/mock/actions; do sleep 2; done; done) < /dev/null > /dev/null 2>&1 & """


def say(*words):
    print(time.strftime("%H:%M:%S"), *words, flush=True)


def ext4(image, partition=2):
    return f"{image}?offset={partitions(image)[partition - 1]['start'] * 512}"


def debugfs(image, commands, partition=2):
    run("debugfs", "-w", "-f", "/dev/stdin", ext4(image, partition), input=commands.encode(),
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def whole(card, folder):
    """The card as one plain image, with a sound file system on its root partition."""
    image = folder / "whole.img"
    run("qemu-img", "convert", "-O", "raw", card, image)
    check = subprocess.run(["e2fsck", "-fn", ext4(image)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    assert check.returncode == 0, check.stdout.decode()[-800:]
    return image


# ── Preparing ───────────────────────────────────────────────────────────────────────────────────

def two_versions(folder):
    """The package twice, with versions that differ and so do their parts in the initramfs."""
    tree = folder / "tree"
    run("dpkg-deb", "--raw-extract", "/package.deb", tree)
    control, hook = tree / "DEBIAN/control", tree / "usr/lib/sirtwist/initramfs/hooks/sirtwist"
    first_control, first_hook = control.read_text(), hook.read_text()
    for number in (1, 2):
        control.write_text(re.sub(r"(?m)^(Version: [^+\n]*).*", rf"\1+{number}", first_control))
        hook.write_text(f"{first_hook}# Version {number}\n")
        (tree / "usr/lib/sirtwist/trial").write_text(f"{number}\n")
        files = sorted(p for p in tree.rglob("*") if p.is_file() and not p.is_symlink() and "DEBIAN" not in p.parts)
        sums = output("md5sum", *files).decode().replace(f"{tree}/", "")
        (tree / "DEBIAN/md5sums").write_text(sums)
        run("dpkg-deb", "--root-owner-group", "-Zzstd", "--build", tree, folder / f"{number}.deb",
            stdout=subprocess.DEVNULL)


def prepare(network=None, files=(), less=FAST, gigabytes=16):
    """`network` is what Raspberry Pi Imager writes about the Wi-Fi, and `files` are pairs of a path on the Pi and
    its content. `gigabytes` is the size of the card."""
    say("Writing the card, as Raspberry Pi Imager does")
    with open(STOCK, "wb") as image:
        run("xz", "-dc", "/image.img.xz", stdout=image)
    if not KEY.exists():
        run("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", KEY)
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        (folder / "user-data").write_text(USER.format(key=KEY.with_suffix(".pub").read_text().strip()))
        given = [folder / "user-data"]
        if network:
            given.append(folder / "network-config")
            given[-1].write_text(network)
        run("mcopy", "-o", "-i", f"{STOCK}@@{partitions(STOCK)[0]['start'] * 512}", *given, "::")
        for number, (path, content) in enumerate(files):
            (folder / f"file{number}").write_text(content)
            debugfs(STOCK, f"write {folder}/file{number} {path}\n")
        os.truncate(STOCK, gigabytes << 30)
        say("First start")
        pi = Pi(STOCK, WORK / "prepare", less="").start()
        pi.until_ssh()
        pi.ssh("cloud-init status --wait", check=False)
        pi.shut_down()
        say("Putting two versions of the package on it")
        two_versions(folder)
        # No server is reachable, so that nothing depends on what they offer today.
        (folder / "offline").write_text('Acquire::http::Proxy "http://127.0.0.1:1";\n')
        debugfs(STOCK, f"""mkdir {PACKAGES}
write {folder}/1.deb {PACKAGES}/1.deb
write {folder}/2.deb {PACKAGES}/2.deb
write /deploy/on-pi.sh {PACKAGES}/on-pi.sh
write {folder}/offline /etc/apt/apt.conf.d/99offline
""")
    install(less)


def install(less=FAST):
    card = WORK / "card.img"
    run("cp", "--sparse=always", STOCK, card)
    command = f"sudo bash {PACKAGES}/on-pi.sh install {PACKAGES}/1.deb"
    for number in range(5):
        pi = Pi(card, WORK / "prepare", less).start()
        pi.until_ssh()
        text = pi.ssh(f'{CLOSE} {command}; echo "result=$?"')
        result = int(re.findall(r"result=(\d+)", text)[-1])
        log = pi.ssh("sudo journalctl --boot --no-pager")
        assert "ordering cycle" not in log
        pi.shut_down()
        say(f"Start {number + 1} of the installation gave {result}")
        if number == 0:
            run("cp", "--sparse=always", card, READY)
        if result != RESTART:
            assert result == 0 and "Protected." in text, text
            card.rename(PROTECTED)
            return
        command = "sudo /usr/lib/sirtwist/on-pi next"
    raise AssertionError("it never came to an end")


# ── Cuts while the machine is used ──────────────────────────────────────────────────────────────

def written_to_the_system(card):
    """Bytes of the boot and root partitions that differ from the start. Nothing may write there."""
    end = partitions(PROTECTED)[2]["start"] * 512
    extents = json.loads(output("qemu-img", "map", "--output=json", card))
    return sum(max(0, min(e["start"] + e["length"], end) - e["start"]) for e in extents if e["depth"] == 0)


class History:
    """What has to be there after every start."""

    def __init__(self):
        self.runs, self.keep = {}, None

    def check(self, pi):
        state = pi.api("/api/state")
        assert pi.api("/api/system")["power_safe"] is True
        notice = state["machine"]["notice"]
        lost = ("data_lost", "data_in_memory", "settings_lost", "calibration_lost")
        assert not notice or notice["code"] not in lost, notice
        assert all(step["done_at"] for step in state["calibration"]["steps"])
        keep = state["settings"]["values"]["run.keep"]
        assert self.keep is None or keep in self.keep, f"saved {self.keep}, but found {keep}"
        self.keep = {keep}
        runs = {r["id"]: r for r in pi.api("/api/runs?limit=100")["runs"]}
        for number, outcome in self.runs.items():
            assert number in runs and runs[number]["outcome"] == outcome, f"run {number} was lost or changed"
        times = [runs[number]["started_at"] for number in sorted(runs)]
        assert times == sorted(times), "the history is out of order"
        for number in sorted(runs)[-2:]:
            for address in pi.api(f"/api/runs/{number}")["pictures"]:
                picture = pi.api(address)
                assert picture[:2] == b"\xff\xd8" and picture[-2:] == b"\xff\xd9", f"{address} is damaged"
        self.runs = {number: r["outcome"] for number, r in runs.items()}
        cut = sum((r["problem"] or {}).get("code") == "interrupted" for r in runs.values())
        return f"{len(runs)} runs, {cut} of them interrupted"


def cut_idle(pi, history):
    time.sleep(random.uniform(0, 40))
    return "idle"


def cut_in_a_solve(pi, history):
    begin_a_solve(pi)
    time.sleep(random.uniform(0, 25))
    try:
        now = pi.api("/api/state", timeout=3)["run"]
    except OSError:
        return "at some moment of a solve"
    return f"in a solve, after {now['steps_done']} turns" if now else "just after a solve"


def cut_as_a_run_ends(pi, history):
    """That's when the calibration is saved."""
    begin_a_solve(pi)
    while pi.api("/api/state")["run"]:
        time.sleep(0.05)
    time.sleep(random.uniform(0, 1.5))
    return "as a run ended"


def begin_a_solve(pi):
    while True:
        pi.api("/api/mock/actions", {"kind": "demo"})
        asked = time.time()
        # Where the emulator is too slow for the mock's hands, the machine misses the cube.
        while time.time() - asked < 120:
            if pi.api("/api/state")["run"]:
                return
            time.sleep(0.2)


def cut_in_a_change_of_settings(pi, history):
    settings = pi.api("/api/settings")
    end = time.time() + random.uniform(0, 10)
    while True:
        value = random.randint(10, 5000)
        settings["values"]["run.keep"] = value
        if time.time() > end:
            break
        settings = pi.api("/api/settings", settings, "PUT")
        history.keep = {value}
    history.keep.add(value)
    threading.Thread(target=save_unheard, args=(pi, settings), daemon=True).start()
    time.sleep(random.uniform(0, 0.4))
    return "saving settings"


def save_unheard(pi, settings):
    try:
        pi.api("/api/settings", settings, "PUT")
    except OSError:
        pass


def cuts(times):
    folder = Path(tempfile.mkdtemp(dir=WORK))
    card = layer_over(PROTECTED, folder / "card.qcow2")
    history, count = History(), 0
    kinds = [cut_idle, cut_in_a_solve, cut_as_a_run_ends, cut_in_a_change_of_settings]
    while count < times:
        pi = Pi(card, folder).start()
        found = pi.until(lambda: history.check(pi) if pi.api("/api/state") else None)
        took = time.time() - pi.began
        when = random.choice(kinds)(pi, history)
        pi.cut_power()
        count += 1
        # And a few times more while it starts, as when somebody plays with the switch.
        early = random.choice([[], [5], [random.uniform(5, took)], [random.uniform(1, took) for _ in range(4)]])
        for seconds in early:
            time.sleep(1)
            pi.start()
            time.sleep(seconds)
            pi.cut_power()
            count += 1
        written = written_to_the_system(card)
        more = f", then {', '.join(f'{s:.0f}' for s in early)} s after switching on" if early else ""
        say(f"up in {took:.0f} s with {found}. Cut {when}{more}. Written to the system: {written} bytes")
        assert written == 0
    pi = Pi(card, folder).start()
    say(f"{count} cuts. The last start had", pi.until(lambda: history.check(pi)))
    pi.cut_power()


# ── Cuts while the installer works ──────────────────────────────────────────────────────────────

STATE = r"""sudo bash -c '
echo "active=$(systemctl is-active sirtwist)"; echo "card=$(sirtwist-card status | head -n 1)"
echo "boot=$(findmnt --noheadings --output FSTYPE /boot/firmware)"
echo "version=$(dpkg-query --show --showformat "\${Version} \${db:Status-Status}" sirtwist)"
echo "trial=$(cat /usr/lib/sirtwist/trial)"; echo "pending=$(ls /data/packages/pending 2> /dev/null)"
echo "changed=$(dpkg --verify sirtwist | grep -v " c /etc/sirtwist.conf" | tr "\n" ";")$(dpkg --audit | head -n 1)"
root=/run/sirtwist-card/root; [ -d $root ] || root=
same=0; for k in v8:8 2712:_2712; do
cmp -s $(ls $root/boot/initrd.img-*-rpi-${k%%:*} | sort -V | tail -n 1) /boot/firmware/initramfs${k##*:} && same=$((same + 1))
done; echo "initramfs=$same"; echo "errors=$(dmesg | grep -c "EXT4-fs error")"' """


def state(pi):
    now = dict(line.split("=", 1) for line in pi.ssh(STATE, timeout=300).splitlines() if "=" in line)
    # The start doesn't wait for the boot partition.
    assert now["active"] == "active" and not now["pending"] and now["boot"] == "vfat", now
    return now


def look_over(pi, card, folder, expect):
    """Lets the Pi come to rest, and looks if everything belongs to one version."""
    for _ in range(4):
        now = pi.until(lambda: state(pi))
        pi.shut_down()
        if now["card"].startswith("Protected") or not expect:
            break
        pi.start()  # What install.sh does after each step.
    version = now["version"].split()[0]
    assert now["version"].endswith(" installed") and version.endswith(f"+{now['trial']}"), now
    assert not now["changed"] and now["initramfs"] == "2" and now["errors"] == "0", now
    (whole(card, folder)).unlink()
    return f"version {version}. {now['card']}"


def room(times):
    folder, count = Path(tempfile.mkdtemp(dir=WORK)), 0
    while count < times:
        card = layer_over(READY, folder / "card.qcow2")
        moments = []
        for _ in range(random.choice([1, 1, 2, 3])):
            pi = Pi(card, folder).start()
            # Most often around the moment at which the smaller root is ready.
            text, latest = random.choice([(b"Changed sectors", 4), (b"Changed sectors", 1), (b"Making room", 60),
                                          (b"Booting Linux", 90)])
            while not (pi.serial.exists() and text in pi.serial.read_bytes()) and not pi.is_off():
                time.sleep(0.05)
                if time.time() - pi.began > 120:
                    break
            seconds = random.uniform(0, latest)
            time.sleep(seconds)
            pi.cut_power()
            count += 1
            moments.append(f"{seconds:.1f} s after “{text.decode()}”")
        result = look_over(Pi(card, folder).start(), card, folder, expect=True)
        say(f"Cut {', '.join(moments)}: {result}")


def update(times):
    folder, count = Path(tempfile.mkdtemp(dir=WORK)), 0
    longest = 0
    while count < times:
        card = layer_over(PROTECTED, folder / "card.qcow2")
        pi = Pi(card, folder).start()
        pi.until(lambda: state(pi))
        pi.ssh(f'''sudo systemd-run --unit=trial bash -c "bash {PACKAGES}/on-pi.sh install {PACKAGES}/2.deb;
            [ \\$? != {RESTART} ] || systemctl reboot"''')
        began = time.time()
        if not longest:  # Once without a cut, to know how long it takes
            while not pi.is_off():
                time.sleep(1)
            longest = time.time() - began
            say(f"An update takes {longest:.0f} s here:", look_over(pi.start(), card, folder, expect=True))
            continue
        moments = [random.uniform(0, longest)]
        time.sleep(moments[0])
        pi.cut_power()
        count += 1
        for _ in range(random.choice([0, 0, 1])):  # Also while the next start finishes it
            pi.start()
            moments.append(random.uniform(20, longest))
            time.sleep(moments[-1])
            pi.cut_power()
            count += 1
        result = look_over(pi.start(), card, folder, expect=True)
        say(f"Cut after {', '.join(f'{m:.0f}' for m in moments)} s: {result}")


# ── A damaged card ──────────────────────────────────────────────────────────────────────────────

def damage(first=0):
    folder = Path(tempfile.mkdtemp(dir=WORK))
    card, used, here = folder / "card.img", folder / "used.img", "/sirtwist/motion-mock-cameras-mock"
    data, copies = (partitions(PROTECTED)[n]["start"] * 512 for n in (2, 3))

    def put(at, content):
        with open(card, "r+b") as image:
            image.seek(at)
            image.write(content)

    def replace(name, content):
        (folder / "new").write_bytes(content)
        debugfs(card, f"rm {name}\nwrite {folder}/new {name}\n", partition=3)

    def spoil_database():
        debugfs(card, f"dump {here}/sirtwist.db {folder}/db\n", partition=3)
        content = bytearray((folder / "db").read_bytes())
        content[4096:8192] = os.urandom(4096)
        replace(f"{here}/sirtwist.db", bytes(content))
        # It would make up for the damage, if it held the same pages.
        debugfs(card, f"rm {here}/sirtwist.db-wal\n", partition=3)

    def forget_partitions():
        put(446 + 32, bytes(32))

    def scatter():
        for _ in range(400):
            put(data + random.randrange(0, 64 << 20, 4096), os.urandom(4096))

    cases = {
        "its first blocks": lambda: put(data, os.urandom(65536)),
        "400 blocks here and there": scatter,
        "everything at its start": lambda: put(data, os.urandom(300 << 20)),
        "that, and the newer copy": lambda: (put(data, bytes(300 << 20)), put(copies, bytes(8 << 20))),
        "that, and both copies": lambda: (put(data, bytes(300 << 20)), put(copies, bytes(16 << 20))),
        "the database": spoil_database,
        "the choice of hardware": lambda: replace("/sirtwist.conf", b"MOTION=mo"),
        "the entries of both partitions": forget_partitions,
    }
    # A setting that nothing makes up by itself
    run("cp", "--sparse=always", PROTECTED, used)
    pi = Pi(used, folder).start()
    settings = pi.until(lambda: pi.api("/api/settings"))
    settings["values"]["run.keep"] = 1234
    pi.api("/api/settings", settings, "PUT")
    time.sleep(30)  # Until it's copied
    pi.cut_power()
    # Or the next start would replay the journal over the damage.
    subprocess.run(["e2fsck", "-fy", ext4(used, 3)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    for name, spoil in list(cases.items())[first:]:
        run("cp", "--sparse=always", used, card)
        spoil()
        pi = Pi(card, folder).start()
        now = pi.until(lambda: pi.api("/api/state"))
        took, values = time.time() - pi.began, now["settings"]["values"]
        notice = (now["machine"]["notice"] or {}).get("message")
        done = sum(step["done_at"] is not None for step in now["calibration"]["steps"])
        pi.until_ssh()
        report = pi.ssh("cat /run/sirtwist-storage; grep = /etc/sirtwist.conf").split()
        say(f"Damaged: {name}. Up in {took:.0f} s. “{notice}” Speed {values['motion.profile']}, "
            f"run.keep {values['run.keep']}, {done} steps calibrated, {' '.join(report)}")
        pi.cut_power()


COMMANDS = {"prepare": prepare, "install": install, "cuts": cuts, "room": room, "update": update, "damage": damage}

if __name__ == "__main__":
    command = COMMANDS[sys.argv[1]]
    command(*(int(a) for a in sys.argv[2:3]))
