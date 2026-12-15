# @relation(SPH-PORT-086, SPH-PORT-085, SPH-STK-054, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Shows on a QEMU machine that no RAM content of the earlier run survives a reset (SPH-PORT-086).

The emulator loads a pattern into each word of the RAM that the chip layer tests, before the
processor leaves reset. That is the content of an earlier run. The ELF loader of the emulator places
the segments of the images that lie in that RAM, for example the zero-initialised data of the kernel;
those words get no pattern, because the emulator writes them at the reset. The script dumps the RAM through the
QEMU monitor before the run and after the system has run, and fails when a word after the run still
holds the pattern. Each word then holds zero or a value that Sophron wrote after the reset. The dump
reads the addresses as the processor sees them (`memsave`), because the RAM of mps3-an524 is at a
Secure alias.

Usage: check_qemu_ram_clear.py MACHINE IMAGES
"""

import socket
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

# The pattern of the earlier run: a value that no kernel or task of the system writes.
PATTERN = 0xA5C3_5A3C
# The tested RAM of each chip layer, as its `TESTED_RAM` states it.
RAM = {
    "mps2-an386": (0x2000_0000, 0x0040_0000),
    "mps2-an500": (0x2000_0000, 0x0040_0000),
    "mps3-an524": (0x3000_0000, 0x0002_0000),
}
TASKS = ["supervisor", "console", "hello", "faults", "disk", "writer", "reader", "record"]
# The wall time that the system runs before the second dump. The emulator counts instructions, so
# the RAM test and the first task start end well within it.
RUN_SECONDS = 4


class Monitor:
    """One connection to the QEMU monitor at a Unix socket."""

    def __init__(self, path: Path) -> None:
        self.connection = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.connection.settimeout(30)
        for _ in range(100):
            try:
                self.connection.connect(str(path))
                break
            except (FileNotFoundError, ConnectionRefusedError):
                time.sleep(0.1)
        else:
            sys.exit(f"check-qemu-ram-clear: the emulator gives no monitor at {path}")
        self.prompt()

    def prompt(self) -> str:
        """Reads the reply up to the next prompt."""
        reply = b""
        while not reply.endswith(b"(qemu) "):
            chunk = self.connection.recv(4096)
            if not chunk:
                break
            reply += chunk
        return reply.decode(errors="replace")

    def command(self, text: str) -> str:
        """Sends one command, and gives its reply."""
        self.connection.sendall(text.encode() + b"\n")
        return self.prompt()

    def quit(self) -> None:
        """Ends the emulator, and waits until the emulator closes the connection."""
        self.connection.sendall(b"quit\n")
        # The monitor reads a command one byte at a time. QEMU 8.2 on Linux, as in Ubuntu 24.04, can
        # see the close of the connection before it reads the full command. It then drops the rest
        # of the command and does not end (QEMU issue 1264). The emulator closes the connection when
        # it ends, so the script closes it only after that.
        while self.connection.recv(4096):
            pass
        self.connection.close()


def loaded_ranges(image: Path) -> list[tuple[int, int]]:
    """Gives the physical range of each loadable segment of a 32-bit ELF file, as the ELF loader of
    the emulator places it."""
    data = image.read_bytes()
    phoff, = struct.unpack_from("<I", data, 0x1C)
    phentsize, phnum = struct.unpack_from("<HH", data, 0x2A)
    ranges = []
    for index in range(phnum):
        kind, _offset, _vaddr, paddr, _filesz, memsz = struct.unpack_from(
            "<IIIIII", data, phoff + index * phentsize)
        if kind == 1 and memsz > 0:
            ranges.append((paddr, paddr + memsz))
    return ranges


def pattern_parts(base: int, size: int, taken: list[tuple[int, int]]) -> list[tuple[int, int]]:
    """Gives the parts of the RAM `[base, base + size)` outside each range of `taken`, aligned to
    words."""
    parts, at = [], base
    for start, end in sorted(taken):
        start, end = max(start, base) & ~3, min((end + 3) & ~3, base + size)
        if start >= end:
            continue
        if at < start:
            parts.append((at, start))
        at = max(at, end)
    if at < base + size:
        parts.append((at, base + size))
    return parts


def pattern_words(dump: Path) -> int:
    """Gives the number of words of the dump that hold the pattern."""
    data = dump.read_bytes()
    word = PATTERN.to_bytes(4, "little")
    return sum(1 for at in range(0, len(data), 4) if data[at:at + 4] == word)


def main() -> None:
    machine, images = sys.argv[1], Path(sys.argv[2])
    base, size = RAM[machine]
    kernel = images / f"kernel-qemu-{machine.split('-', 1)[1]}"
    with tempfile.TemporaryDirectory() as work:
        work = Path(work)
        taken = []
        for image in [kernel] + [images / task for task in TASKS]:
            taken += loaded_ranges(image)
        parts = pattern_parts(base, size, taken)
        patterns = []
        for start, end in parts:
            pattern = work / f"pattern-{start:x}.bin"
            pattern.write_bytes(PATTERN.to_bytes(4, "little") * ((end - start) // 4))
            patterns += ["-device", f"loader,file={pattern},addr=0x{start:x},force-raw=on"]
        # A Unix socket path holds at most 104 bytes on macOS, which a temporary directory there passes.
        socket_path = Path(tempfile.mkdtemp(prefix="qm", dir="/tmp")) / "m.sock"
        loaders = []
        for task in TASKS:
            loaders += ["-device", f"loader,file={images / task}"]
        command = ["qemu-system-arm", "-M", machine, "-nographic", "-icount", "shift=5,sleep=off",
                   "-monitor", f"unix:{socket_path},server,nowait", "-S",
                   "-semihosting-config", "enable=on,target=native", "-serial", "null",
                   "-kernel", str(kernel)] + loaders + patterns
        emulator = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        try:
            time.sleep(0.5)
            if emulator.poll() is not None:
                sys.exit(f"check-qemu-ram-clear: {machine}: the emulator ended: "
                         f"{emulator.stderr.read().decode(errors='replace')}")
            qemu = Monitor(socket_path)
            before, after = work / "before.bin", work / "after.bin"
            qemu.command(f'memsave 0x{base:x} 0x{size:x} "{before}"')
            qemu.command("cont")
            time.sleep(RUN_SECONDS)
            qemu.command("stop")
            qemu.command(f'memsave 0x{base:x} 0x{size:x} "{after}"')
            qemu.quit()
            emulator.wait(timeout=30)
            loaded, left = pattern_words(before), pattern_words(after)
        finally:
            if emulator.poll() is None:
                emulator.kill()
    words = sum(end - start for start, end in parts) // 4
    if loaded != words:
        sys.exit(f"check-qemu-ram-clear: {machine}: the pattern is in {loaded} of {words} words "
                 "before the run; the test has no earlier content")
    if left != 0:
        sys.exit(f"check-qemu-ram-clear: {machine}: {left} of {words} words keep the content of "
                 "the earlier run (SPH-PORT-086)")
    print(f"check-qemu-ram-clear: {machine}: none of the {words} words that held the content of "
          "the earlier run keeps it")


if __name__ == "__main__":
    main()
