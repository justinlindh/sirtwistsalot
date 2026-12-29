"""Makes room for the data partition on cards of many kinds, and takes the power away meanwhile. See
test-room.sh."""

import errno
import json
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from disk import Disk

WORK, DEPLOY = Path("/work"), Path("/deploy")
SCRIPTS = Path("/etc/initramfs-tools")
os.environ["MTOOLS_SKIP_CHECK"] = "1"
START = 1064960  # Where the root begins on a card from Raspberry Pi Imager

HOOK = """#!/bin/sh
[ "$1" != prereqs ] || exit 0
. /usr/share/initramfs-tools/hook-functions
manual_add_modules virtio_blk virtio_pci virtio_net binfmt_misc ext4
# Apart from those of busybox, which the scripts have to do with
mkdir -p "$DESTDIR/rig"
for program in find xargs sort sha256sum qemu-aarch64-static; do
    copy_exec "$(command -v $program)" /rig/$program
done
"""

# What a first start, the installation and some use leave on a card
INSTALL = """
set -e
echo nameserver 10.0.2.3 > /etc/resolv.conf
[ -s /etc/machine-id ] && [ "$(cat /etc/machine-id)" != uninitialized ] || echo 0123456789abcdef0123456789abcdef > /etc/machine-id
sed -i 's/ resize//' /boot/firmware/cmdline.txt
fallocate --posix --length {swap}M /var/swap && chmod 600 /var/swap && mkswap /var/swap > /dev/null
mkdir -p /usr/sbin
cp -a /boot/firmware/kernel8.img /boot/kernel-copy
{use}
"""
UPDATED = """
export DEBIAN_FRONTEND=noninteractive
rm -f /etc/apt/apt.conf.d/99offline
apt-get update > /dev/null
apt-get full-upgrade --yes -o Dpkg::Options::=--force-confold > /dev/null 2>&1
echo "$(grep -c ' upgrade ' /var/log/dpkg.log) packages upgraded."
apt-get clean
"""
# Much lies beyond where the root will end, as if files had come and gone for years.
SCATTERED = """
mkdir -p /srv/old
for i in $(seq 900); do fallocate -l $(((RANDOM % 64 + 1) * {gigabytes} * 100000)) /srv/old/hole$i 2> /dev/null || break; done
sync
cut=$(($(stat --file-system --format %b /) * 7 / 10))
for file in /srv/old/hole*; do
    place=$(filefrag -b4096 -e $file | awk '/^ *0:/ { gsub(/[.:,]/, " "); print $4 }')
    [ ${place:-0} -lt $cut ] || rm $file
done
for i in $(seq 200); do
    mkdir -p /srv/old/$((i % 41))
    head -c $((RANDOM * {scale} + 1000)) /dev/urandom > /srv/old/$((i % 41))/$i || break
done
rm -f /srv/old/hole*
for i in $(seq 1 3 200); do rm -f /srv/old/*/$i; done
"""
USES = {"fresh": "", "updated": UPDATED, "scattered": SCATTERED}
SETUP = """
set -e
install -m 755 /run/rig-card /usr/sbin/sirtwist-card
mkdir -p /etc/initramfs-tools
printf 'before: '; df --output=used --block-size=1M / | tail -n 1
sirtwist-card setup
[ ! -e /var/swap ]
du -sm /sirtwist-room | cut -f1
"""


def run(*command, **options):
    return subprocess.run([str(c) for c in command], check=True, **options)


def output(*command):
    return run(*command, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL).stdout.decode()


def say(*words):
    print(time.strftime("%H:%M:%S"), *words, flush=True)


def build():
    """The start's own scripts, unchanged, and those of the test."""
    for name, to in [("hook", "hooks/sirtwist"), ("make-room", "scripts/local-premount/sirtwist-make-room"),
                     ("lock", "scripts/local-premount/sirtwist-lock")]:
        shutil.copy(DEPLOY / "initramfs" / name, SCRIPTS / to)
        os.chmod(SCRIPTS / to, 0o755)
    (SCRIPTS / "hooks/rig").write_text(HOOK)
    os.chmod(SCRIPTS / "hooks/rig", 0o755)
    for name in ("init-premount/before", "local-premount/rig"):
        shutil.copy(DEPLOY / "test/room/rig", SCRIPTS / "scripts" / name)
        os.chmod(SCRIPTS / "scripts" / name, 0o755)
    kernel = next(Path("/boot").glob("vmlinuz-*"))
    run("mkinitramfs", "-o", "/initrd", kernel.name.removeprefix("vmlinuz-"))
    return kernel


def boot(kernel, image, job, disk=None):
    """One start of the virtual machine."""
    drive = f"file={image},format=raw,if=virtio,cache=unsafe"
    if disk:
        drive = f"driver=raw,file.driver=nbd,file.server.type=unix,file.server.path={disk},if=virtio,cache=writeback"
    machine = subprocess.Popen(
        ["qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-m", "1024", "-smp", "2", "-display", "none", "-monitor",
         "none", "-no-reboot", "-kernel", kernel, "-initrd", "/initrd", "-serial", "stdio", "-drive", drive,
         "-nic", "user,model=virtio-net-pci", "-append",
         f"root=/dev/vda2 rootfstype=ext4 console=ttyS0 loglevel=5 printk.devkmsg=on panic=10 net.ifnames=0 rig={job}"],
        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return machine


def talk(machine, limit=3600):
    try:
        text = machine.communicate(timeout=limit)[0].decode(errors="replace")
    except subprocess.TimeoutExpired:
        machine.kill()
        raise AssertionError("it hangs: " + machine.communicate()[0].decode(errors="replace")[-1500:])
    return text


def said(text, what):
    found = re.findall(rf"RIG {what} ?(.*)", text)
    assert found, text[-2500:]
    return found[-1].strip()


def job(kernel, image, script):
    """Runs a script on the card's own system, in an emulated processor."""
    table = json.loads(output("sfdisk", "-J", image))["partitiontable"]["partitions"]
    offset = table[1]["start"] * 512
    with tempfile.NamedTemporaryFile("w") as file, tempfile.NamedTemporaryFile("w") as commands:
        file.write(script)
        file.flush()
        commands.write(f"rm /rig-job\nwrite {file.name} /rig-job\n")
        commands.flush()
        subprocess.run(["debugfs", "-w", "-f", commands.name, f"{image}?offset={offset}"], stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL, check=True)
    text = talk(boot(kernel, image, "job"))
    assert said(text, "result") == "0", text[-3000:]
    return text


def make_card(kernel, gigabytes, use, swap, image):
    """As Raspberry Pi Imager writes it, and as it is after some time. Cards are sold in powers of ten."""
    run("cp", "--sparse=always", WORK / "stock.img", image)
    os.truncate(image, gigabytes * 10**9 // (4 << 20) * (4 << 20))
    run("sfdisk", "--quiet", "--no-reread", "-N", "2", image, input=f"{START},+\n".encode(), stdout=subprocess.DEVNULL)
    text = job(kernel, image, INSTALL.replace("{use}", USES[use]).replace("{swap}", str(swap))
               .replace("{gigabytes}", str(gigabytes)).replace("{scale}", "500" if gigabytes > 8 else "80"))
    return re.findall(r"\d+ packages upgraded\.", text)


def setup(kernel, image):
    script = (DEPLOY / "files/sirtwist-card").read_text()
    text = job(kernel, image, "cat > /run/rig-card <<'RIG-END'\n" + script + "RIG-END\n" + SETUP)
    lines = [line for line in text.splitlines() if re.match(r"before|Ready|\d+\r?$|The |There ", line)]
    return " ".join(line.strip() for line in lines)


def total(kernel, image):
    return said(talk(boot(kernel, image, "sum")), "sum")


def make_room(kernel, image, cuts=(), seed=0):
    """Starts until there is room. `cuts` says after how many writes the power goes in the first starts."""
    writes, lost, starts, log = [], 0, 0, ""
    cuts = list(cuts)
    while True:
        assert starts < 30, "it never came to an end: " + log[-2000:]
        address = f"{image}.nbd"
        disk = Disk(image, address, cuts.pop(0) if cuts else None, seed + starts)
        machine = boot(kernel, image, "room", address)
        if disk.cut_at:
            while machine.poll() is None and not disk.is_cut.wait(0.05):
                pass
            if disk.is_cut.is_set():
                machine.kill()
        text = talk(machine)
        starts += 1
        writes.append(disk.writes)
        lost += disk.lost
        disk.close()
        assert not disk.trouble or disk.trouble.errno not in (errno.ENOSPC, errno.EDQUOT), disk.trouble
        log += text
        if not disk.is_cut.is_set() and "RIG " in text:
            return said(text, "sirtwist-room"), writes, lost, log


def check(image, before, kernel):
    table = json.loads(output("sfdisk", "-J", image))["partitiontable"]["partitions"]
    assert [p["type"] for p in table] == ["c", "83", "83", "83"], table
    assert table[1]["start"] + table[1]["size"] == table[2]["start"], table
    offset = table[1]["start"] * 512
    result = subprocess.run(["e2fsck", "-fn", f"{image}?offset={offset}"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    assert result.returncode == 0, result.stdout.decode()[-1500:]
    after = total(kernel, image)
    assert after == before, f"the files changed: {before} became {after}"


def refusals(kernel, gigabytes):
    """What must end with a card as it was, and with a system that starts."""
    image = WORK / "refused.img"
    for name, spoil, why in [
        # The first free places, which is where the files move to
        ("nothing holds the room to work in", """rm -rf /sirtwist-room; sync -f /
         dumpe2fs /dev/vda2 2> /dev/null | awk '/^  Free blocks: / {{ gsub(/,/, "")
             for (i = 3; i <= NF; i++) if (split($i, e, "-") == 2 && e[2] - e[1] > 500 && sum < 400000) {{
                 print e[1] * 8, (e[2] - e[1] + 1) * 8; sum += e[2] - e[1] + 1 }} }}' > /run/x
         {{ head -c 512 {room}; cat /run/x; echo end; }} > /run/y; cat /run/y > {room}""", "didn't stay where it was"),
        ("the list was cut off", "head -c 700 {room} > /run/x; cat /run/x > {room}", "couldn't be made"),
        ("the room is too small", "{{ head -c 512 {room}; tail -c +513 {room} | head -n 1; echo end; }} > /run/x; cat /run/x > {room}",
         "enough room to work in"),
    ]:
        make_card(kernel, gigabytes, "scattered", 512, image)
        setup(kernel, image)
        job(kernel, image, spoil.format(room="/boot/firmware/sirtwist-room.img"))
        before = total(kernel, image)
        state, _, _, log = make_room(kernel, image)
        assert state.startswith("failed") and why in state, f"{name}: {state}\n{log[-1500:]}"
        assert total(kernel, image) == before
        partition = json.loads(output("sfdisk", "-J", image))["partitiontable"]["partitions"]
        assert len(partition) == 2
        subprocess.run(["e2fsck", "-fn", f"{image}?offset={START * 512}"], check=True, stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL)
        say(f"If {name}: {' '.join(state.split()[7:])}. The card is as it was")
        # And the next try works.
        setup(kernel, image)
        before = total(kernel, image)
        state, *_ = make_room(kernel, image)
        assert state.startswith("done"), state
        check(image, before, kernel)
    image.unlink()


def trial(kernel, gigabytes, use, swap, cuts):
    folder = Path(tempfile.mkdtemp(dir=WORK))
    ready, image = folder / "ready.img", folder / "card.img"
    upgraded = make_card(kernel, gigabytes, use, swap, ready)
    name = f"{gigabytes} GB, {use}, {swap} MB of swap"
    text = setup(kernel, ready)
    before = total(kernel, ready)
    run("cp", "--sparse=always", ready, image)
    began = time.time()
    state, writes, _, log = make_room(kernel, image)
    changed = re.findall(r"Changed sectors: (\S+)", log)
    assert state.startswith("done"), f"{name}: {state}\n{text}\n{log[-1500:]}"
    check(image, before, kernel)
    say(f"{name}: {text}. {' '.join(upgraded)} Room after {time.time() - began:.0f} s, {writes[0]} writes, {changed}")
    for number in range(cuts):
        run("cp", "--sparse=always", ready, image)
        # Often again while it goes on where it was
        moments = [random.randrange(1, writes[0] + 1) for _ in range(random.choice([1, 1, 2, 3, 5]))]
        state, done, lost, log = make_room(kernel, image, moments, number)
        # The power may have gone right after the partitions were made, before that was noted. The rest goes by
        # the partitions as well.
        assert state.startswith(("done", "partitions")), f"{name}, cut after {moments}: {state}\n{log[-1500:]}"
        try:
            check(image, before, kernel)
        except AssertionError:
            say(f"{name}: cut after {moments} writes, seed {number}. The cards are in {folder.name}\n{log[-6000:]}")
            raise
        say(f"{name}: cut after {moments} writes, {lost} of them lost. All is there after {len(done)} starts")
    shutil.rmtree(folder)


def main():
    kernel = build()
    if not (WORK / "stock.img").exists():
        with open(WORK / "stock.img", "wb") as image:
            run("xz", "-dc", "/image.img.xz", stdout=image)
    if sys.argv[1] == "refusals":
        refusals(kernel, 16)
        return
    sizes = [int(s) for s in sys.argv[1].split(",")]
    uses = sys.argv[2].split(",")
    for gigabytes in sizes:
        for use in uses:
            for _ in range(int(sys.argv[3])):
                trial(kernel, gigabytes, use, random.choice([512, 1024, 2048]), int(sys.argv[4]))
    say("Everything passed.")


if __name__ == "__main__":
    main()
