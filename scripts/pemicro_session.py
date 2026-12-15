# @relation(DEMO-S32K3-002, DEMO-S32K3-013, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Runs the debug commands of a bench recipe of the FRDM-A-S32K358 through its on-board PEmicro probe.

The script runs on the machine that holds the probe, and needs python3 and `pegdbserver_console`,
but no gdb. It reads one command on each line of standard input, runs the commands in order, and
prints each read as `ADDRESS = VALUE ...` in upper-case hexadecimal. The commands:

- `program <file>`: writes the whole S-record file to the flash with the programmer of the PEmicro
  server, and verifies it. A `load` through the gdb connection of the server leaves some ranges of
  the image unwritten. The core stays halted after the programmer ends, until a `connect`.
- `connect`: starts the server, which runs its reset script and resets the chip, and halts the core
  at the reset entry. The reset script writes the SRAM, so a connection never reads a system that
  ran before it.
- `attach`: starts the server with `-attachonly`, which does not reset the chip and runs no script,
  and halts the core.
- `go`, `halt`: let the core run, and halt it. The server reads no memory while the core runs.
- `break <address>`, `unbreak <address>`: set and remove a hardware breakpoint at the address.
- `until <milliseconds>`: lets the core run until it stops at a breakpoint. The command fails when
  the core does not stop within the time.
- `sleep <milliseconds>`
- `read32 <address> [<count>]`, `read16 <address>`, `read8 <address>`
- `write32 <address> <value>`, `write16 <address> <value>`
- `save <file> <address> <bytes>`: writes the bytes of the memory into the file.
- `detach`: ends the connection, which lets the core run, and stops the server.

After `connect` and `attach`, the script clears the vector catch of DEMCR, which the server sets: a
caught exception would halt the core at the first fault of the faults task.

One connection is open at a time: `program`, `connect` and `attach` need a `detach` of the open
connection first. When a command fails, the script stops the server of the open connection, so that
the server does not keep the probe and the port from the next session.

Usage: pemicro_session.py <probe-serial-number> < <commands>
"""

import os
import socket
import subprocess
import sys
import time

DEVICE = "NXP_S32K3xx_S32K358"
SERVER_PORT = 7224
DEMCR = 0xE000EDFC
# DEMCR with TRCENA, which the RTT and the trace need, and with no vector catch.
DEMCR_TRCENA = 0x01000000
# The largest read in one packet: the server gives PacketSize=480, and each byte is two characters.
READ_CHUNK = 0x80
SERVER_START_S = 30.0
# The time that a server has to stop after a terminate signal, before the session kills it.
SERVER_STOP_S = 10.0
# The longest wait for a reply of the server.
SOCKET_TIMEOUT_S = 60.0
INTERRUPT = b"\x03"


class SessionError(Exception):
    """A command could not run."""


def packet(data: str) -> bytes:
    """Gives the packet of the GDB remote protocol that carries `data`."""
    checksum = sum(data.encode()) % 256
    return f"${data}#{checksum:02x}".encode()


def server_command(serial: str, *options: str) -> list[str]:
    """Gives the command line of the PEmicro server for the probe with the serial number."""
    return [
        "pegdbserver_console",
        "-startserver",
        f"-device={DEVICE}",
        "-interface=USBMULTILINK",
        f"-port={serial}",
        f"-serverport={SERVER_PORT}",
        *options,
    ]


def program(serial: str, path: str) -> None:
    """Writes the whole S-record file to the flash with the programmer of the server."""
    command = server_command(serial, f"-flashobjectfile={os.path.abspath(path)}", "-programmingtype=0", "-quitafterprogramming")
    result = subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=600)
    log = result.stdout + result.stderr
    if result.returncode != 0 or "Checksum Verification Successful" not in log:
        raise SessionError(f"the server did not program and verify {path}:\n{log[-2000:]}")


class Connection:
    """A connection of the GDB remote protocol to one PEmicro server for one session."""

    def __init__(self, serial: str, attach: bool):
        options = ["-singlesession", "-attachonly"] if attach else ["-singlesession"]
        self.server = subprocess.Popen(
            server_command(serial, *options),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.STDOUT,
        )
        self.buffer = b""
        self.running = False
        self.socket: socket.socket | None = None
        try:
            self.start(attach)
        except BaseException:
            self.close()
            raise

    def start(self, attach: bool) -> None:
        """Connects to the server, halts the core, and clears the vector catch."""
        deadline = time.monotonic() + SERVER_START_S
        while self.socket is None:
            try:
                self.socket = socket.create_connection(("127.0.0.1", SERVER_PORT), timeout=SOCKET_TIMEOUT_S)
            except OSError:
                if time.monotonic() > deadline or self.server.poll() is not None:
                    raise SessionError("the PEmicro server does not answer") from None
                time.sleep(0.2)
        self.request("?")
        if attach:
            # The server reports a halted core after `-attachonly`, but the core runs, and each read
            # gives zero. A continue and an interrupt halt it.
            self.go()
            self.halt()
        else:
            self.monitor("reset")
        self.write(DEMCR, 4, DEMCR_TRCENA)

    def receive(self) -> str:
        """Gives the data of the next packet, and acknowledges it."""
        while True:
            start = self.buffer.find(b"$")
            end = self.buffer.find(b"#", start)
            if start >= 0 and end >= 0 and len(self.buffer) >= end + 3:
                data = self.buffer[start + 1 : end].decode()
                self.buffer = self.buffer[end + 3 :]
                self.socket.sendall(b"+")
                return data
            received = self.socket.recv(65536)
            if not received:
                raise SessionError("the PEmicro server closed the connection")
            self.buffer += received

    def request(self, data: str) -> str:
        """Sends one packet and gives the data of the reply."""
        self.socket.sendall(packet(data))
        reply = self.receive()
        if reply.startswith("E") and len(reply) == 3:
            raise SessionError(f"the server refused `{data[:40]}`: {reply}")
        return reply

    def monitor(self, command: str) -> None:
        """Runs a monitor command of the server."""
        self.request("qRcmd," + command.encode().hex())

    def read(self, address: int, length: int) -> bytes:
        """Reads `length` bytes from `address`."""
        data = bytearray()
        while len(data) < length:
            size = min(READ_CHUNK, length - len(data))
            reply = self.request(f"m{address + len(data):x},{size:x}")
            if len(reply) != 2 * size:
                raise SessionError(f"the read of {size} bytes at 0x{address + len(data):08X} gave `{reply}`")
            data += bytes.fromhex(reply)
        return bytes(data)

    def write(self, address: int, width: int, value: int) -> None:
        """Writes one value of `width` bytes to `address`."""
        if self.request(f"M{address:x},{width:x}:{value.to_bytes(width, 'little').hex()}") != "OK":
            raise SessionError(f"the write to 0x{address:08X} failed")

    def go(self) -> None:
        """Lets the core run. The stop reply comes after the next interrupt."""
        self.socket.sendall(packet("c"))
        self.running = True

    def halt(self) -> None:
        """Halts the running core and waits for the stop reply."""
        self.socket.sendall(INTERRUPT)
        self.receive()
        self.running = False

    def breakpoint(self, address: int, insert: bool) -> None:
        """Sets or removes a hardware breakpoint at `address`, for a 16-bit Thumb instruction."""
        kind = "Z1" if insert else "z1"
        if self.request(f"{kind},{address:x},2") != "OK":
            raise SessionError(f"the server did not {'set' if insert else 'remove'} the breakpoint at 0x{address:08X}")

    def until(self, timeout_s: float) -> None:
        """Lets the core run, and waits for the stop reply of a breakpoint for at most `timeout_s`."""
        self.socket.sendall(packet("c"))
        self.running = True
        self.socket.settimeout(timeout_s)
        try:
            reply = self.receive()
        except TimeoutError:
            raise SessionError(f"the core did not stop at a breakpoint within {timeout_s} s") from None
        finally:
            self.socket.settimeout(SOCKET_TIMEOUT_S)
        if not reply.startswith(("T", "S")):
            raise SessionError(f"the server gave `{reply}`, not a stop reply")
        self.running = False

    def detach(self) -> None:
        """Ends the connection, which lets the core run, and waits for the server to stop. The server
        answers no packet while the core runs, so the core halts first."""
        if self.running:
            self.halt()
        self.request("D")
        self.socket.close()
        self.server.wait(timeout=60)

    def close(self) -> None:
        """Closes the connection and stops the server after a failure, so that the server does not
        keep the probe and the port from the next session."""
        if self.socket is not None:
            self.socket.close()
        if self.server.poll() is not None:
            return
        self.server.terminate()
        try:
            self.server.wait(timeout=SERVER_STOP_S)
        except subprocess.TimeoutExpired:
            self.server.kill()
            self.server.wait()


def words(data: bytes, width: int) -> list[int]:
    """Gives the little-endian values of `width` bytes in `data`."""
    return [int.from_bytes(data[index : index + width], "little") for index in range(0, len(data), width)]


def run(serial: str, lines: list[str]) -> None:
    """Runs each command line in order. After a failure, it stops the server of the open connection."""
    connection = None
    try:
        for line in lines:
            connection = run_line(serial, line, connection)
        if connection is not None:
            connection.detach()
            connection = None
    finally:
        if connection is not None:
            connection.close()


def run_line(serial: str, line: str, connection: Connection | None) -> Connection | None:
    """Runs one command line, and gives the open connection after it."""
    fields = line.split()
    if not fields:
        return connection
    name, arguments = fields[0], fields[1:]
    numbers = [int(argument, 0) for argument in arguments if name not in ("program", "save")]
    if name in ("program", "connect", "attach") and connection is not None:
        raise SessionError(f"`{line}` needs a `detach` of the open connection first")
    if name == "program":
        program(serial, arguments[0])
    elif name in ("connect", "attach"):
        return Connection(serial, attach=name == "attach")
    elif name == "sleep":
        time.sleep(numbers[0] / 1000)
    elif connection is None:
        raise SessionError(f"`{line}` needs a connection")
    elif name == "go":
        connection.go()
    elif name == "halt":
        connection.halt()
    elif name == "detach":
        connection.detach()
        return None
    elif connection.running:
        raise SessionError(f"`{line}` needs a halted core: the server reads no memory while it runs")
    elif name in ("break", "unbreak"):
        connection.breakpoint(numbers[0], insert=name == "break")
    elif name == "until":
        connection.until(numbers[0] / 1000)
    elif name in ("read32", "read16", "read8"):
        width = {"read32": 4, "read16": 2, "read8": 1}[name]
        count = numbers[1] if len(numbers) > 1 else 1
        values = words(connection.read(numbers[0], width * count), width)
        print(f"{numbers[0]:08X} = " + " ".join(f"{value:0{2 * width}X}" for value in values))
    elif name in ("write32", "write16"):
        connection.write(numbers[0], 4 if name == "write32" else 2, numbers[1])
    elif name == "save":
        data = connection.read(int(arguments[1], 0), int(arguments[2], 0))
        with open(arguments[0], "wb") as file:
            file.write(data)
    else:
        raise SessionError(f"`{name}` is not a command")
    return connection


def main(arguments: list[str]) -> int:
    serial = arguments[0]
    try:
        run(serial, sys.stdin.read().splitlines())
    except (SessionError, OSError, subprocess.TimeoutExpired) as error:
        print(f"pemicro_session: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
