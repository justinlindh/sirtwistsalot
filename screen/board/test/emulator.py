"""Runs the board's program in an emulator, and plays the Pi at the other end of its wire.

Usage: emulator.py <folder with first-load-rev3-emulated.bin and new.bin> <the stand_in program>

It has no panel, no touch controller and no PSRAM, so those stay untested. All else is the real program: its
start, the wire, updates, and the way back from a bad one."""

import atexit
import json
import os
import pathlib
import re
import socket
import subprocess
import sys
import time
import zlib

QEMU = os.environ.get("QEMU", "/opt/qemu/bin/qemu-system-riscv32")
FLASH_SIZE = 16 * 1024 * 1024
PROTOCOL = 12
CHUNK = 256
VIEW = {
    "mode": "Ready", "ring": "blue", "title": "Ready", "detail": "", "cube": None, "steps_done": 0, "steps": 0,
    "time_ms": None, "counting": False, "tips": "claw", "best_ms": None, "mock": False, "starting": False, "clock": None, "word": "", "aside": "", "can_skip": False,
}  # fmt: skip

folder, stand_in = pathlib.Path(sys.argv[1]), sys.argv[2]

boards = []
atexit.register(lambda: [board.qemu.kill() for board in boards])


class Wire:
    """Turns messages into bytes and back, with the project's own code."""

    def __init__(self):
        pipe = subprocess.PIPE
        self.coder = subprocess.Popen([stand_in], stdin=pipe, stdout=pipe, text=True, bufsize=1)

    def encode(self, message):
        self.coder.stdin.write(json.dumps(message) + "\n")
        # A frame ends with a zero.
        return bytes.fromhex(self.coder.stdout.readline().removeprefix(">"))[:-1] + b"\0"

    def decode(self, frame):
        self.coder.stdin.write("<00" + frame.hex() + "00\n")
        return json.loads(self.coder.stdout.readline())


class Board:
    """The program on its chip, from the moment it gets power."""

    def __init__(self, flash):
        self.flash = flash
        self.wire = Wire()
        self.log = folder / "log.txt"
        self.log.unlink(missing_ok=True)
        plug = folder / "wire.socket"
        plug.unlink(missing_ok=True)
        self.qemu = subprocess.Popen(
            [QEMU, "-M", "esp32p4", "-nographic", "-monitor", "none", "-drive", f"file={flash},if=mtd,format=raw"]
            + ["-serial", f"file:{self.log}", "-serial", f"unix:{plug},server=on,wait=off"],
            stdout=subprocess.DEVNULL,
        )
        boards.append(self)
        self.socket = socket.socket(socket.AF_UNIX)
        for _ in range(100):
            try:
                self.socket.connect(str(plug))
                break
            except OSError:
                time.sleep(0.1)
        self.socket.settimeout(0.2)
        self.greeted = False
        self.said_at = 0
        self.rest = b""
        self.waiting = []

    def off(self):
        self.qemu.kill()
        self.qemu.wait()
        self.socket.close()
        self.wire.coder.kill()

    def say(self, message):
        self.said_at = time.monotonic()
        self.socket.sendall(self.wire.encode(message))

    def hear(self, *wanted, seconds=20):
        """The next message of one of these kinds. Drops all others."""
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            # As the Pi does. The emulator sometimes holds back the end of a message until more follows.
            if self.greeted and time.monotonic() > self.said_at + 1:
                self.say({"View": VIEW})
            while self.waiting:
                message = self.waiting.pop(0)
                name = message if isinstance(message, str) else next(iter(message))
                if name in wanted:
                    return message
            try:
                self.rest += self.socket.recv(4096)
            except TimeoutError:
                continue
            *frames, self.rest = self.rest.split(b"\0")
            for frame in filter(None, frames):
                heard = self.wire.decode(frame)
                assert "error" not in heard, heard
                self.waiting.append(heard["message"])
        raise AssertionError(f"no {' or '.join(wanted)} within {seconds} s. The log ends with:\n{self.log.read_text()[-3000:]}")

    def greet(self, seconds=20):
        hello = self.hear("Hello", seconds=seconds)["Hello"]
        self.say({"Hello": {"protocol": PROTOCOL, "version": "test"}})
        for name in ["Patterns", "Speeds"]:
            self.say({"Table": {"list": name, "revision": 1, "count": 1, "chosen": None, "about": 0}})
        self.say({"View": VIEW})
        self.greeted = True
        return hello

    def next(self, message, seconds=20):
        self.say(message)
        return self.hear("Update", seconds=seconds)["Update"]["next"]

    def begin(self, program, crc=None):
        return self.next({"UpdateBegin": {"bytes": len(program), "crc": crc or zlib.crc32(program)}})

    def piece(self, at, piece):
        """Repeats it if there is no answer for a while, as the Pi does."""
        message = {"UpdateChunk": {"offset": at, "bytes": piece}}
        for _ in range(5):
            try:
                answer = self.next(message, 3)
                # A late answer to the piece before.
                while answer == {"Ok": at}:
                    answer = self.hear("Update", seconds=3)["Update"]["next"]
                return answer
            except AssertionError:
                self.repeats += 1
        return None

    def update(self, program, stop=None):
        """Sends a program as the Pi does, or only up to `stop`."""
        self.repeats = 0
        viewed = time.monotonic()
        at = self.begin(program)["Ok"]
        while at < (stop or len(program)):
            piece = list(program[at : at + CHUNK])
            answer = self.piece(at, piece)
            assert answer == {"Ok": at + len(piece)}, answer
            at = answer["Ok"]
            if time.monotonic() > viewed + 1:
                viewed = time.monotonic()
                self.say({"View": VIEW})
        if stop:
            return None
        self.say("UpdateEnd")
        answer = self.hear("Update", "Hello")
        self.greeted = False
        if "Hello" in answer:
            # The answer can get lost in the restart.
            self.waiting.insert(0, answer)
            return {"Ok": len(program)}
        return answer["Update"]["next"]


def new_flash():
    flash = folder / "flash.bin"
    first = (folder / "first-load-rev3-emulated.bin").read_bytes()
    flash.write_bytes(first.ljust(FLASH_SIZE, b"\xff"))
    return flash


def it_starts_and_greets():
    board = Board(new_flash())
    hello = board.greet()
    assert hello == {"protocol": PROTOCOL, "version": "old", "chip": 301}, hello
    for _ in range(3):
        board.hear("Heartbeat", seconds=10)
        board.say({"View": VIEW})
    return board


def it_takes_a_new_program_and_keeps_it():
    board = it_starts_and_greets()
    program = (folder / "new.bin").read_bytes()
    begun = time.monotonic()
    taken = board.update(program)
    assert taken == {"Ok": len(program)}, f"{taken}, {board.repeats} pieces repeated"
    least = re.findall(r"Least free.* (\d+) KB of internal memory", board.log.read_text())[-1]
    print(f"  At least {least} KB of internal memory were always free")
    # Drawing large letters needs it, and so does the check of an update.
    assert int(least) >= 40, f"only {least} KB of internal memory were left"
    print(f"  {len(program)} bytes in {time.monotonic() - begun:.0f} s, {board.repeats} pieces repeated")
    hello = board.greet(30)
    assert hello["version"] == "new", hello
    board.hear("Heartbeat")
    time.sleep(1)
    assert "This program stays" in board.log.read_text()
    board.off()
    # It is still there after a power cut.
    board = Board(board.flash)
    assert board.greet()["version"] == "new"
    return board


def it_goes_back_if_the_new_one_never_meets_the_pi():
    board = it_starts_and_greets()
    program = (folder / "new.bin").read_bytes()
    taken = board.update(program)
    assert taken == {"Ok": len(program)}, f"{taken}, {board.repeats} pieces repeated"
    assert board.hear("Hello", seconds=30)["Hello"]["version"] == "new"
    # Nobody answers. It says hello for as long as it waits.
    end = time.monotonic() + 120
    while (version := board.hear("Hello", seconds=30)["Hello"]["version"]) == "new":
        assert time.monotonic() < end, "it never went back"
    assert version == "old"
    assert board.greet()["version"] == "old"
    return board


def it_goes_back_if_the_new_one_loses_power_on_trial():
    board = it_starts_and_greets()
    program = (folder / "new.bin").read_bytes()
    taken = board.update(program)
    assert taken == {"Ok": len(program)}, f"{taken}, {board.repeats} pieces repeated"
    assert board.hear("Hello", seconds=30)["Hello"]["version"] == "new"
    board.off()
    board = Board(board.flash)
    assert board.greet()["version"] == "old"
    return board


def it_never_starts_a_bad_program():
    board = it_starts_and_greets()
    good = (folder / "new.bin").read_bytes()
    # Damaged before the Pi worked out its CRC.
    middle = len(good) // 2
    damaged = good[:middle] + bytes([good[middle] ^ 1]) + good[middle + 1 :]
    assert board.update(damaged) == {"Err": None}
    # For chips before revision 3.
    other_chip = bytearray(good)
    other_chip[15:19] = (100).to_bytes(2, "little") + (199).to_bytes(2, "little")
    assert board.update(bytes(other_chip)) == {"Err": None}
    # Larger than its place.
    assert board.next({"UpdateBegin": {"bytes": FLASH_SIZE, "crc": 1}}) == {"Err": None}
    board.off()
    board = Board(board.flash)
    assert board.greet()["version"] == "old"
    return board


def it_survives_a_power_cut_in_the_middle():
    board = it_starts_and_greets()
    program = (folder / "new.bin").read_bytes()
    board.update(program, stop=CHUNK * 400)
    board.off()
    board = Board(board.flash)
    assert board.greet()["version"] == "old"
    taken = board.update(program)
    assert taken == {"Ok": len(program)}, f"{taken}, {board.repeats} pieces repeated"
    assert board.greet(30)["version"] == "new"
    return board


TESTS = [
    it_starts_and_greets,
    it_takes_a_new_program_and_keeps_it,
    it_goes_back_if_the_new_one_never_meets_the_pi,
    it_goes_back_if_the_new_one_loses_power_on_trial,
    it_never_starts_a_bad_program,
    it_survives_a_power_cut_in_the_middle,
]
for test in TESTS:
    print(test.__name__.replace("_", " "), flush=True)
    try:
        board = test()
    except AssertionError:
        print(f"The board's log ends with:\n{boards[-1].log.read_text()[-16000:]}", flush=True)
        raise
    # A crash would restart it unnoticed.
    log = board.log.read_text()
    for sign in ["Guru Meditation", "abort()", "Task watchdog", "Stack smashing"]:
        assert sign not in log, log[-5000:]
    board.off()
print("emulator: all passed")
