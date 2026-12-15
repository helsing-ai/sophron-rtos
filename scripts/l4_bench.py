# @relation(DEMO-NUCLEO-L4-002, DEMO-NUCLEO-L4-003, DEMO-NUCLEO-L4-004, DEMO-NUCLEO-L4-005, SPH-CHIP-L4-009, SPH-CHIP-L4-011, SPH-CHIP-L4-012, SPH-CHIP-L4-013, SPH-CHIP-L4-036, SPH-CHIP-L4-037, SPH-PORT-059, SPH-PORT-061, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Runs the bench checks of the NUCLEO-L433RC-P on the machine that holds its ST-LINK/V2-1.

The script needs probe-rs, python3 and pyserial, and no gdb and no cargo: the bench recipe builds the
images and reads the symbols on the development machine, and gives them to this script. It reads each
register through a session of the probe-rs gdb server. A plain `probe-rs read` of a peripheral can
give zero, and a detach leaves the core halted. The checks, in order:

1. The release image: the console shows the start line of each task that writes one, and one
   restart of the faults task (DEMO-NUCLEO-L4-002). The supervisor writes no line.
2. The sleep clocks: at the reset vector, each sleep-mode clock enable register of RCC written to 0,
   then the console with no access through the probe (DEMO-NUCLEO-L4-005). DBGMCU_CR keeps the
   value that probe-rs gives it. The step comes before the first gdb session: after a long session
   the board can reset once more.
3. At the first trap, before the first task runs: PB13 an output at the low level, with the
   pull-down (DEMO-NUCLEO-L4-003).
4. After the first task: the clock registers, and the rate of TIM2 against the host clock
   (DEMO-NUCLEO-L4-004).
5. The image whose supervisor faults: PB13 again, and the program counter in the safe state
   (DEMO-NUCLEO-L4-003).

The script flashes the release image again at the end.

Usage: l4_bench.py <serial-number> <seconds> <image-dir> <trap-address> <reset-vector> <safe-range>...

Each safe range is `start:end` in hexadecimal: the code of a function of the safe state.
"""

import socket
import subprocess
import sys
import time
from dataclasses import dataclass

CHIP = "STM32L433RC"
# The USB vendor and product of the ST-LINK/V2-1 of a Nucleo-64 board.
PROBE = "0483:374b"
# The SWD clock of each probe-rs command, in kHz. A plain attach to the running system fails with
# SwdApFault or SwdDpWait at the default clock and at 1800 kHz in each attempt, and at 1000 kHz in
# some attempts. At 480 kHz it passes in each attempt.
SWD_KHZ = "480"
GDB_PORT = 13372

# The registers (RM0394, table 2 and the register maps of sections 3.7, 5.4, 6.4 and 8.5).
RCC = 0x4002_1000
RCC_CR = RCC + 0x00
RCC_CFGR = RCC + 0x08
RCC_PLLCFGR = RCC + 0x0C
FLASH_ACR = 0x4002_2000
PWR_CR1 = 0x4000_7000
GPIOB_MODER = 0x4800_0400
GPIOB_PUPDR = 0x4800_040C
GPIOB_ODR = 0x4800_0414
TIM2_CNT = 0x4000_0024
DBGMCU_CR = 0xE004_2004
# DEMCR (ARMv7-M Architecture Reference Manual, section C1.6.5).
DEMCR = 0xE000_EDFC

CLOCKS = {
    "RCC_CR": RCC_CR,
    "RCC_CFGR": RCC_CFGR,
    "RCC_PLLCFGR": RCC_PLLCFGR,
    "FLASH_ACR": FLASH_ACR,
    "PWR_CR1": PWR_CR1,
}

# The sleep-mode clock enable registers of SPH-CHIP-L4-013 (RM0394, sections 6.4.21 to 6.4.26).
SLEEP_ENABLES = {
    "RCC_AHB1SMENR": RCC + 0x68,
    "RCC_AHB2SMENR": RCC + 0x6C,
    "RCC_AHB3SMENR": RCC + 0x70,
    "RCC_APB1SMENR1": RCC + 0x78,
    "RCC_APB1SMENR2": RCC + 0x7C,
    "RCC_APB2SMENR": RCC + 0x80,
}

START_LINES = [
    "console: Sophron on the NUCLEO-L433RC-P",
    "button: polls B1 on PC13",
]
FAULTS_START = "faults: start, a write outside the regions after 1 s"
# The time and the restarts of the faults task of the sleep step (DEMO-NUCLEO-L4-005).
SLEEP_SECONDS = 8.0
SLEEP_RESTARTS = 3
# The limit of the rate of TIM2: the HSI16 at room temperature and the delay of the probe
# (DEMO-NUCLEO-L4-004).
RATE_LIMIT = 0.02


def bits(value: int, shift: int, width: int) -> int:
    """Gives the bits `shift` to `shift + width - 1` of `value`."""
    return (value >> shift) & ((1 << width) - 1)


def packet(data: str) -> bytes:
    """Gives the packet of the GDB remote protocol that carries `data`."""
    checksum = sum(data.encode()) % 256
    return f"${data}#{checksum:02x}".encode()


def payload(buffer: bytes) -> tuple[str, bytes] | None:
    """Gives the data of the first whole packet in `buffer` and the bytes after it, or `None`."""
    start = buffer.find(b"$")
    if start < 0:
        return None
    end = buffer.find(b"#", start)
    if end < 0 or len(buffer) < end + 3:
        return None
    return expanded(buffer[start + 1 : end].decode()), buffer[end + 3 :]


def expanded(data: str) -> str:
    """Gives the data of a packet with each run expanded: `c*n` is the character c followed by
    ord(n) - 29 more copies of it (GDB remote protocol, section E.1)."""
    out = []
    index = 0
    while index < len(data):
        if data[index] == "*" and out:
            out.append(out[-1] * (ord(data[index + 1]) - 29))
            index += 2
            continue
        out.append(data[index])
        index += 1
    return "".join(out)


def word_of(reply: str) -> int:
    """Gives the little-endian word of the reply to a read of four bytes."""
    if len(reply) != 8:
        raise BenchError(f"the read gave `{reply}`")
    return int.from_bytes(bytes.fromhex(reply), "little")


def pc_of(registers: str) -> int:
    """Gives the program counter, the sixteenth word of the reply to `g`."""
    return word_of(registers[15 * 8 : 16 * 8])


class BenchError(Exception):
    """A step of the bench could not run."""


class Session:
    """A session of the GDB remote protocol with the probe-rs gdb server, which halts the core."""

    def __init__(self, serial: str, reset_halt: bool = False):
        command = ["probe-rs", "gdb", "--probe", f"{PROBE}:{serial}", "--chip", CHIP, "--speed", SWD_KHZ]
        if reset_halt:
            command += ["--connect-under-reset", "--reset-halt"]
        command += ["--gdb-connection-string", f"127.0.0.1:{GDB_PORT}"]
        self.server = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT)
        self.buffer = b""
        for _ in range(50):
            try:
                self.socket = socket.create_connection(("127.0.0.1", GDB_PORT), timeout=30)
                break
            except OSError:
                time.sleep(0.2)
        else:
            self.server.terminate()
            raise BenchError("the probe-rs gdb server does not answer")
        self.request("?")

    def request(self, data: str) -> str:
        """Sends one packet and gives the data of the reply."""
        self.socket.sendall(packet(data))
        while True:
            found = payload(self.buffer)
            if found is not None:
                reply, self.buffer = found
                self.socket.sendall(b"+")
                return reply
            received = self.socket.recv(4096)
            if not received:
                raise BenchError("the probe-rs gdb server closed the connection")
            self.buffer += received

    def read(self, address: int) -> int:
        """Reads one word."""
        return word_of(self.request(f"m{address:x},4"))

    def write(self, address: int, value: int) -> None:
        """Writes one word."""
        reply = self.request(f"M{address:x},4:{value.to_bytes(4, 'little').hex()}")
        if reply != "OK":
            raise BenchError(f"the write of 0x{address:08x} gave `{reply}`")

    def pc(self) -> int:
        """Reads the program counter, register 15 of the reply to `g`: the probe-rs gdb server
        closes the connection on a `p` packet."""
        return pc_of(self.request("g"))

    def receive(self) -> str:
        """Gives the data of the next packet, with no request."""
        while True:
            found = payload(self.buffer)
            if found is not None:
                reply, self.buffer = found
                self.socket.sendall(b"+")
                return reply
            received = self.socket.recv(4096)
            if not received:
                raise BenchError("the probe-rs gdb server closed the connection")
            self.buffer += received

    def monitor(self, command: str) -> None:
        """Runs a monitor command of the probe-rs gdb server. The server sends its console output
        before the result."""
        reply = self.request("qRcmd," + command.encode().hex())
        while reply.startswith("O") and reply != "OK":
            reply = self.receive()
        if reply != "OK":
            raise BenchError(f"`monitor {command}` gave `{reply}`")

    def run_to(self, address: int) -> None:
        """Sets a hardware breakpoint at `address`, continues, and waits for the halt."""
        self.request(f"Z1,{address:x},2")
        self.request("c")
        self.request(f"z1,{address:x},2")

    def run_away(self) -> None:
        """Continues the core and ends the server with no stop request, so that the core runs
        with no further access through the probe. A detach would leave the core halted: probe-rs
        0.32 does not resume on a detach, and the end of the server on SIGTERM does not run its
        DebugCoreStop sequence."""
        self.socket.sendall(packet("c"))
        time.sleep(0.2)
        self.socket.close()
        self.server.kill()
        self.server.wait()

    def close(self) -> None:
        """Detaches and stops the server. The core stays as it was: a halted core stays halted."""
        try:
            self.request("D")
        finally:
            self.socket.close()
            self.server.terminate()
            self.server.wait()


def console_failures(text: str) -> list[str]:
    """Gives the failures of the console of the release image: a missing start line, or no restart
    of the faults task (DEMO-NUCLEO-L4-002)."""
    lines = text.splitlines()
    failures = [f"the console does not show `{line}`" for line in START_LINES if line not in lines]
    starts = lines.count(FAULTS_START)
    if starts < 2:
        failures.append(f"the console shows {starts} starts of the faults task, not a restart")
    return failures


def sleep_failures(text: str) -> list[str]:
    """Gives the failures of the sleep step: a second start of the system, which a reset gives
    with the sleep enables at their reset values, or fewer restarts of the faults task than
    DEMO-NUCLEO-L4-005 needs. The first start line of the faults task is not a restart."""
    lines = text.splitlines()
    boots = lines.count(START_LINES[0])
    if boots != 1:
        return [f"the console shows {boots} starts of the system in the sleep step, not one"]
    restarts = lines.count(FAULTS_START) - 1
    if restarts < SLEEP_RESTARTS:
        return [f"the console shows {max(restarts, 0)} restarts of the faults task in {SLEEP_SECONDS:.0f} s after the sleep enables were cleared"]
    return []


def pb13_failures(moder: int, pupdr: int, odr: int) -> list[str]:
    """Gives the failures of PB13: an output (MODER 01) with the pull-down (PUPDR 10) at the low
    level (DEMO-NUCLEO-L4-003)."""
    if (bits(moder, 26, 2), bits(pupdr, 26, 2), bits(odr, 13, 1)) == (0b01, 0b10, 0):
        return []
    return ["PB13 is not an output at the low level with the pull-down"]


def clock_failures(values: dict[str, int]) -> list[str]:
    """Gives the failures of the clock registers after the first task (DEMO-NUCLEO-L4-004)."""
    pllcfgr = values["RCC_PLLCFGR"]
    expected = {
        "PLLSRC = HSI16": bits(pllcfgr, 0, 2) == 0b10,
        "PLLM = 2": bits(pllcfgr, 4, 3) + 1 == 2,
        "PLLN = 20": bits(pllcfgr, 8, 7) == 20,
        "PLLR = 2": bits(pllcfgr, 25, 2) == 0,
        "PLLREN set": bits(pllcfgr, 24, 1) == 1,
        "SWS = PLL": bits(values["RCC_CFGR"], 2, 2) == 0b11,
        "HSEON clear": bits(values["RCC_CR"], 16, 1) == 0,
        "LATENCY = 4": bits(values["FLASH_ACR"], 0, 3) == 4,
        "PRFTEN set": bits(values["FLASH_ACR"], 8, 1) == 1,
        "VOS = range 1": bits(values["PWR_CR1"], 9, 2) == 0b01,
    }
    return [f"the clock does not show {name}" for name, holds in expected.items() if not holds]


@dataclass
class Rate:
    """The rate of TIM2 against the host clock."""

    counts: int
    host_s: float
    uncertainty_s: float

    def error(self) -> float:
        """Gives the error of the rate against 1 MHz, as a fraction."""
        return self.counts / self.host_s / 1_000_000 - 1


def rate_of(first: tuple[float, int, float], second: tuple[float, int, float]) -> Rate:
    """Gives the rate of two reads, each the host time before it, the count and the time after it."""
    host_s = (second[0] + second[2]) / 2 - (first[0] + first[2]) / 2
    uncertainty_s = ((first[2] - first[0]) + (second[2] - second[0])) / 2
    return Rate((second[1] - first[1]) % (1 << 32), host_s, uncertainty_s)


def in_ranges(pc: int, ranges: list[tuple[int, int]]) -> bool:
    """Tells whether `pc` is in one of `ranges`, each a start and an end."""
    return any(start <= pc < end for start, end in ranges)


def parse_range(text: str) -> tuple[int, int]:
    """Gives the start and the end of a range `start:end` in hexadecimal."""
    start, end = text.split(":")
    return int(start, 16), int(end, 16)


def probe(serial: str, *command: str) -> None:
    """Runs a probe-rs command on the probe of `serial`, under reset."""
    subprocess.run(
        ["probe-rs", command[0], "--probe", f"{PROBE}:{serial}", "--chip", CHIP, "--speed", SWD_KHZ, "--connect-under-reset", *command[1:]],
        check=True,
        stdout=subprocess.DEVNULL,
    )


def attach_once(serial: str) -> None:
    """Connects under reset one time, and ignores the result. The first connect under reset after a
    power-on of the board fails, and each later one passes. The fault is
    in the attach and not in the system, so this attach comes before the checks."""
    subprocess.run(
        ["probe-rs", "reset", "--probe", f"{PROBE}:{serial}", "--chip", CHIP, "--speed", SWD_KHZ, "--connect-under-reset"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )


def flash(serial: str, image: str) -> None:
    """Writes a HEX image, checks it, and resets the board."""
    probe(serial, "download", "--binary-format", "hex", "--verify", image)
    probe(serial, "reset")


def open_console(serial: str):
    """Opens the virtual COM port of the ST-LINK of `serial`, with an empty input buffer."""
    import serial as pyserial
    from serial.tools import list_ports

    device = next((port.device for port in list_ports.comports() if port.serial_number == serial), None)
    if device is None:
        raise BenchError(f"no serial port of the ST-LINK {serial}")
    port = pyserial.Serial(device, 115200, timeout=0.2)
    port.reset_input_buffer()
    return port


def read_for(port, seconds: float) -> str:
    """Gives the console text of `seconds` seconds."""
    received = bytearray()
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        received += port.read(256)
    return received.decode("ascii", errors="replace").replace("\r", "")


def timed_read(session: Session, address: int) -> tuple[float, int, float]:
    """Reads one word, with the host time before and after the read."""
    before = time.time()
    value = session.read(address)
    return before, value, time.time()


def pb13(session: Session) -> list[str]:
    """Reads and checks PB13."""
    values = [session.read(address) for address in (GPIOB_MODER, GPIOB_PUPDR, GPIOB_ODR)]
    print(f"GPIOB_MODER 0x{values[0]:08x}, GPIOB_PUPDR 0x{values[1]:08x}, GPIOB_ODR 0x{values[2]:08x}")
    return pb13_failures(*values)


def named(session: Session, registers: dict[str, int]) -> dict[str, int]:
    """Reads each named register, and prints it."""
    values = {name: session.read(address) for name, address in registers.items()}
    for name, value in values.items():
        print(f"{name} 0x{value:08x}")
    return values


def console_step(serial: str, seconds: float, images: str) -> list[str]:
    """Step 1: the console of the release image."""
    flash(serial, f"{images}/release.hex")
    with open_console(serial) as port:
        probe(serial, "reset")
        text = read_for(port, seconds)
    print(text)
    return console_failures(text)


def clock_step(serial: str) -> list[str]:
    """Step 4: the clock registers and the rate of TIM2 after the first task."""
    # The core stays halted at the breakpoint of step 3 after the detach, so a reset starts the
    # system again.
    probe(serial, "reset")
    time.sleep(1)
    session = Session(serial)
    failures = clock_failures(named(session, CLOCKS))
    first = timed_read(session, TIM2_CNT)
    time.sleep(20)
    second = timed_read(session, TIM2_CNT)
    session.close()
    rate = rate_of(first, second)
    print(f"TIM2: {rate.counts} counts in {rate.host_s:.3f} s (each read within {rate.uncertainty_s:.3f} s): {rate.error() * 100:+.3f} %")
    if abs(rate.error()) > RATE_LIMIT:
        failures.append(f"TIM2 differs from 1 MHz by more than {RATE_LIMIT * 100:.0f} %")
    return failures


def sleep_step(serial: str, reset_vector: int) -> list[str]:
    """Step 2: the sleep-mode clock enables cleared at the reset vector, then the console with no
    access through the probe. The halt comes from `monitor reset halt` on a plain attach: a session
    that connects under reset makes the board reset again about 1.6 s after it ends."""
    session = Session(serial)
    session.monitor("reset halt")
    pc = session.pc()
    failures = [] if pc == reset_vector else [f"the core halted at 0x{pc:08x}, not at the reset vector"]
    for address in SLEEP_ENABLES.values():
        session.write(address, 0)
    cleared = named(session, SLEEP_ENABLES)
    failures += [f"{name} did not take 0" for name, value in cleared.items() if value != 0]
    named(session, {"DBGMCU_CR": DBGMCU_CR})
    # The kernel sets DEMCR.MON_EN at each start (SPH-SHIM-070), and a reset other than a power-on
    # keeps it. With MON_EN and halting debug left set, the next connect under reset of probe-rs can
    # fail.
    session.write(DEMCR, 0)
    with open_console(serial) as port:
        session.run_away()
        text = read_for(port, SLEEP_SECONDS)
    print(text)
    return failures + sleep_failures(text)


def run(serial: str, seconds: float, images: str, trap: int, reset_vector: int, safe: list[tuple[int, int]]) -> list[str]:
    """Runs each check in order, and gives the failures."""
    failures = []
    attach_once(serial)
    print("--- the console (DEMO-NUCLEO-L4-002)")
    failures += console_step(serial, seconds, images)
    print("--- the sleep clocks (DEMO-NUCLEO-L4-005)")
    failures += sleep_step(serial, reset_vector)
    print("--- before the first task (DEMO-NUCLEO-L4-003)")
    session = Session(serial, reset_halt=True)
    session.run_to(trap)
    failures += pb13(session)
    session.close()
    print("--- after the first task (DEMO-NUCLEO-L4-004)")
    failures += clock_step(serial)
    print("--- the safe state (DEMO-NUCLEO-L4-003)")
    flash(serial, f"{images}/safety-fault.hex")
    time.sleep(2)
    session = Session(serial)
    failures += pb13(session)
    pc = session.pc()
    session.close()
    print(f"PC 0x{pc:08x}")
    if not in_ranges(pc, safe):
        failures.append(f"the program counter 0x{pc:08x} is not in the safe state")
    flash(serial, f"{images}/release.hex")
    return failures


def main(arguments: list[str]) -> int:
    serial, seconds, images, trap, reset_vector, *safe = arguments
    failures = run(serial, float(seconds), images, int(trap, 16), int(reset_vector, 16), [parse_range(text) for text in safe])
    for failure in failures:
        print(f"l4_bench: FAIL {failure}", file=sys.stderr)
    if failures:
        print(f"l4_bench: {len(failures)} checks failed", file=sys.stderr)
        return 1
    print("l4_bench: each check passed")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
