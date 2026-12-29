"""A disk for the virtual machine, over the NBD protocol. Like a memory card, it may lose what it was given but
not yet told to keep, when the power goes."""

import errno
import os
import random
import socket
import struct
import threading

CACHE = 16 << 20  # Bytes that a card may still have in its memory
FLUSH_AND_FUA = 1 | 4 | 8


class Disk:
    """Counts what is written. After `cut_at` writes the power goes."""

    def __init__(self, image, address, cut_at=None, seed=0):
        self.file = os.open(image, os.O_RDWR)
        self.size = os.fstat(self.file).st_size
        self.cut_at, self.random = cut_at, random.Random(seed)
        self.writes, self.lost, self.is_cut = 0, 0, threading.Event()
        self.trouble = None  # Of this computer, such as a full disk
        self.recent, self.waiting = [], 0
        self.lock = threading.Lock()
        if os.path.exists(address):
            os.unlink(address)
        self.server = socket.socket(socket.AF_UNIX)
        self.server.bind(address)
        self.server.listen(1)
        threading.Thread(target=self.serve, daemon=True).start()

    def put(self, data, at):
        if os.pwrite(self.file, data, at) != len(data):
            raise OSError(errno.ENOSPC, "this computer's disk is full")

    def write(self, at, data):
        with self.lock:
            if self.is_cut.is_set():
                return False
            self.recent.append((at, os.pread(self.file, len(data), at), data))
            self.put(data, at)
            self.waiting += len(data)
            while self.waiting > CACHE:
                self.waiting -= len(self.recent.pop(0)[2])
            self.writes += 1
            if self.writes == self.cut_at:
                self.lose()
                return False
            return True

    def flush(self):
        with self.lock:
            self.recent, self.waiting = [], 0

    def lose(self):
        """Keeps some of what wasn't settled yet, in any order, and a part of some."""
        for at, before, _ in reversed(self.recent):
            self.put(before, at)
        for at, _, data in self.recent:
            luck = self.random.random()
            if luck < 0.4:
                self.put(data, at)
            elif luck < 0.6:
                self.put(data[:512 * self.random.randrange(len(data) // 512 + 1)], at)
            else:
                self.lost += 1
        self.is_cut.set()

    def close(self):
        self.server.close()
        os.close(self.file)

    # ── The protocol ────────────────────────────────────────────────────────────────────────────

    def serve(self):
        try:
            link, _ = self.server.accept()
            self.greet(link)
            self.answer(link)
        except ConnectionError:
            pass
        except OSError as error:
            self.trouble = error

    @staticmethod
    def read(link, count):
        data = bytearray()
        while len(data) < count:
            more = link.recv(min(count - len(data), 1 << 20))
            if not more:
                raise ConnectionError
            data += more
        return bytes(data)

    def greet(self, link):
        link.sendall(b"NBDMAGICIHAVEOPT" + struct.pack(">H", 3))
        self.read(link, 4)
        while True:
            _, option, length = struct.unpack(">8sII", self.read(link, 16))
            self.read(link, length)
            reply = lambda kind, data=b"": link.sendall(struct.pack(">QIII", 0x3E889045565A9, option, kind, len(data)) + data)
            if option in (6, 7):  # What there is, and going on with it
                reply(3, struct.pack(">HQH", 0, self.size, FLUSH_AND_FUA))
                reply(1)
                if option == 7:
                    return
            else:
                reply(1 << 31 | 1)

    def answer(self, link):
        while True:
            _, flags, kind, handle, at, length = struct.unpack(">IHHQQI", self.read(link, 28))
            data = b""
            if kind == 0:
                data = os.pread(self.file, length, at)
            elif kind == 1:
                if not self.write(at, self.read(link, length)):
                    return
                if flags & 1:
                    self.flush()
            elif kind == 3:
                self.flush()
            elif kind == 2:
                return
            link.sendall(struct.pack(">IIQ", 0x67446698, 0, handle) + data)
