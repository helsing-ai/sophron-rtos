# @relation(DEMO-U5-IOT-002, DEMO-U5-IOT-003, DEMO-U5-IOT-004, DEMO-U5-IOT-005, DEMO-U5-IOT-006, DEMO-U5-IOT-008, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Runs the bench checks of the B-U585I-IOT02A on the machine that holds its STLINK-V3E.

The script needs probe-rs, python3 and pyserial, and no gdb and no cargo: the bench recipe builds the
images and reads the symbols on the development machine, and gives them to this script. It reads
each register through a session of the probe-rs gdb server, which reads the Secure aliases
correctly; a plain `probe-rs read` of a Secure peripheral gives zero while Sophron runs. The
checks, in order:

1. FLASH_OPTR: TZEN = 1 and RDP = 0xAA (DEMO-U5-IOT-002).
2. The release image: the console shows the start line of each task, each fault of the faults task
   and the line of each round of the float task, and no round that reports a difference
   (DEMO-U5-IOT-002, DEMO-U5-IOT-005).
3. At the first trap, before the first task runs: PH6 an output at its inactive level, high, with
   the pull-up (DEMO-U5-IOT-003).
4. After the first task: the clock registers, and the rate of TIM2 against the host clock
   (DEMO-U5-IOT-004).
5. After the first task: the Secure configuration (DEMO-U5-IOT-006).
6. The image whose supervisor faults: PH6 again, and the program counter in the safe state
   (DEMO-U5-IOT-003).

The script flashes the release image again at the end.

Usage: u5_bench.py <serial-number> <seconds> <image-dir> <trap-address> <safe-range>...

Each safe range is `start:end` in hexadecimal: the code of a function of the safe state.
"""

import socket
import subprocess
import sys
import time
from dataclasses import dataclass

CHIP = "STM32U585AIIx"
GDB_PORT = 13371

FLASH_OPTR = 0x50022040
TIM2_CNT = 0x50000024
GPIOH_MODER = 0x52021C00
GPIOH_PUPDR = 0x52021C0C
GPIOH_ODR = 0x52021C14
PH6 = 6

CLOCKS = {
    "RCC_CR": 0x56020C00,
    "RCC_CFGR1": 0x56020C1C,
    "RCC_PLL1CFGR": 0x56020C28,
    "RCC_PLL1DIVR": 0x56020C34,
    "PWR_VOSR": 0x5602080C,
    "FLASH_ACR": 0x50022000,
}

SECURE = {
    "SAU_CTRL": 0xE000EDD0,
    "NVIC_ITNS0": 0xE000E380,
    "NVIC_ITNS1": 0xE000E384,
    "NVIC_ITNS2": 0xE000E388,
    "NVIC_ITNS3": 0xE000E38C,
    "SYSCFG_CSLCKR": 0x56000410,
    "GTZC1_TZSC_CR": 0x50032400,
    "GTZC2_TZSC_CR": 0x56023000,
    "MPCBB1_CFGLOCKR1": 0x50032C10,
    "MPCBB2_CFGLOCKR1": 0x50033010,
    "MPCBB3_CFGLOCKR1": 0x50033410,
}

TASK_LINES = [
    "console: Sophron on the B-U585I-IOT02A",
    "faults: write outside the regions",
    "faults: push below the stack",
    "faults: run past the budget",
    "faults: undefined instruction",
    "faults: done",
    "float: s0 to s31 across a wait",
    "float: done",
]

# The measuring range of each value of the sensor lines, from the data sheets of the parts and the
# full scales of their drivers (SPH-LIB-DEV-049 to SPH-LIB-DEV-053): the name of the line, then for
# each value its key and its range. A key of three values gives the range of each axis.
SENSOR_RANGES = {
    "imu": [("acc", -156.9, 156.9), ("gyr", -34.91, 34.91)],
    "mag": [("field", -4915.2, 4915.2)],
    "baro": [("pa", 26_000.0, 126_000.0), ("c", -40.0, 85.0)],
    "hum": [("rh", 0.0, 100.0), ("c", -40.0, 120.0)],
}
FLOAT_KEPT = "float: round, each register kept"
FLOAT_DIFFERS = "float: round, a register differs"
FLOAT_ROUNDS = 10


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


def pc_of(registers: str) -> int:
    """Gives the program counter, the sixteenth word of the reply to `g`."""
    return word_of(registers[15 * 8 : 16 * 8])


def word_of(reply: str) -> int:
    """Gives the little-endian word of the reply to a read of four bytes."""
    if len(reply) != 8:
        raise BenchError(f"the read gave `{reply}`")
    return int.from_bytes(bytes.fromhex(reply), "little")


class BenchError(Exception):
    """A step of the bench could not run."""


class Session:
    """A session of the GDB remote protocol with the probe-rs gdb server, which halts the core."""

    def __init__(self, serial: str, reset_halt: bool = False):
        command = ["probe-rs", "gdb", "--probe", f"0483:374e:{serial}", "--chip", CHIP]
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

    def pc(self) -> int:
        """Reads the program counter, register 15 of the reply to `g`: the probe-rs gdb server
        closes the connection on a `p` packet."""
        return pc_of(self.request("g"))

    def run_to(self, address: int) -> None:
        """Sets a hardware breakpoint at `address`, continues, and waits for the halt."""
        self.request(f"Z1,{address:x},2")
        self.request("c")
        self.request(f"z1,{address:x},2")

    def close(self) -> None:
        """Detaches, which resumes the core, and stops the server."""
        try:
            self.request("D")
        finally:
            self.socket.close()
            self.server.terminate()
            self.server.wait()


def option_bytes_failures(optr: int) -> list[str]:
    """Gives the failures of FLASH_OPTR: TZEN, bit 31, set, and RDP, bits 7 to 0, at 0xAA."""
    failures = []
    if not optr >> 31:
        failures.append(f"TZEN is 0 in FLASH_OPTR 0x{optr:08x}")
    if optr & 0xFF != 0xAA:
        failures.append(f"RDP is 0x{optr & 0xFF:02x}, not 0xAA, in FLASH_OPTR 0x{optr:08x}")
    return failures


def console_failures(text: str) -> list[str]:
    """Gives the failures of the console text from its last start line: a missing line, a round
    that differs, or a missing round of the float task. The text before the start line is the
    output of the run before the reset."""
    text = last_run(text)
    failures = [f"the console does not show `{line}`" for line in TASK_LINES if line not in text]
    if FLOAT_DIFFERS in text:
        failures.append("a round of the float task reports a register that differs")
    rounds = text.count(FLOAT_KEPT)
    if rounds != FLOAT_ROUNDS:
        failures.append(f"the float task reports {rounds} rounds, not {FLOAT_ROUNDS}")
    return failures


# The output data rate of each part with a data-ready line, from the configuration of its driver,
# and the lowest share of it that the sensor task reads. A part whose line gives no edge is read only
# after two quiet sample periods, at half its rate (DEMO-U5-IOT-007), so 80 % finds a dead line.
DATA_READY_RATES = {"imu": 104.0, "mag": 100.0, "baro": 25.0}
LOWEST_SHARE = 0.8


def last_run(text: str) -> str:
    """Gives the text from the last start line of the console: the text before it is the output of
    the run before the reset."""
    start = text.rfind(TASK_LINES[0])
    if start < 0:
        return text
    return text[start:]


def lines_of(text: str, name: str) -> list[str]:
    """Gives each complete line of the last run of `text` that starts with `name: `. The read of the
    console stops at a fixed time, so the text after the last line end is a line that the read cut."""
    complete = last_run(text).split("\n")[:-1]
    return [line for line in complete if line.startswith(name + ": ")]


def rate_failures(text: str) -> list[str]:
    """Gives a failure for each part with a data-ready line that the sensor task reads at less than
    the share of its rate, from the change of its sample count between the last two reports, which
    the console writes one second apart."""
    failures = []
    for name, rate in DATA_READY_RATES.items():
        reports = lines_of(text, name)
        if len(reports) < 2:
            return ["the console shows fewer than two reports"]
        first, last = (int(values_after(line.split(), "n")[0]) for line in reports[-2:])
        if last - first < rate * LOWEST_SHARE:
            failures.append(f"the sensor task read `{name}` {last - first} times in one second, below {LOWEST_SHARE:.0%} of {rate:g} Hz")
    return failures


def last_line(text: str, name: str) -> str | None:
    """Gives the last line of the last run of `text` that starts with `name: `, or `None`."""
    lines = lines_of(text, name)
    if not lines:
        return None
    return lines[-1]


def values_after(words: list[str], key: str) -> list[str]:
    """Gives the words after `key` up to the next key, which is a word that is not a number."""
    if key not in words:
        return []
    values = []
    for word in words[words.index(key) + 1 :]:
        if word.lstrip("-").replace(".", "", 1).isdigit() or word in ("nan", "big"):
            values.append(word)
            continue
        break
    return values


def range_failures(name: str, line: str) -> list[str]:
    """Gives a failure for each value of a sensor line outside the range of its part."""
    words = line.split()
    failures = []
    for key, low, high in SENSOR_RANGES[name]:
        values = values_after(words, key)
        if not values:
            failures.append(f"the line of `{name}` has no value `{key}`")
        for value in values:
            number = float(value) if value not in ("nan", "big") else None
            if number is None or not low <= number <= high:
                failures.append(f"`{name}` {key} {value} is outside {low} to {high}")
    return failures


def sensor_failures(text: str) -> list[str]:
    """Gives the failures of the last report of the cells (DEMO-U5-IOT-008): a part with no line or no
    sample, a value outside the range of its part, a health record that does not show a pass of the
    sensor task, and a blink task that counts no period."""
    failures = []
    for name in SENSOR_RANGES:
        line = last_line(text, name)
        if line is None:
            failures.append(f"the console shows no line of `{name}`")
            continue
        samples = values_after(line.split(), "n")
        if not samples or int(samples[0]) == 0:
            failures.append(f"the console shows no sample of `{name}`")
            continue
        failures += range_failures(name, line)
    health = last_line(text, "health")
    if health is None or " reported 1" not in health:
        failures.append("the health task shows no report of the sensor task")
    else:
        word = health.split()[3]
        if word != "0x0000":
            failures.append(f"the health record of the sensor task shows {word}")
    blink = last_line(text, "blink")
    if blink is None or blink.split()[-1] == "0":
        failures.append("the blink task counts no period")
    return failures


def ph6_failures(moder: int, pupdr: int, odr: int) -> list[str]:
    """Gives the failures of PH6: an output, mode 01, with the pull-up, 01, at the high level."""
    state = (bits(moder, 2 * PH6, 2), bits(pupdr, 2 * PH6, 2), bits(odr, PH6, 1))
    if state == (0b01, 0b01, 1):
        return []
    return [f"PH6 is mode {state[0]}, pull {state[1]}, level {state[2]}, not output, pull-up, high"]


def clock_failures(values: dict[str, int]) -> list[str]:
    """Gives the failures of the clock registers against SPH-CHIP-U5-006."""
    expected = [
        ("PLL1 is on and ready", bits(values["RCC_CR"], 24, 2) == 0b11),
        ("HSI16 is on and ready", bits(values["RCC_CR"], 8, 1) == 1 and bits(values["RCC_CR"], 10, 1) == 1),
        ("the system clock is PLL1", bits(values["RCC_CFGR1"], 2, 2) == 0b11),
        ("PLL1 takes HSI16 in the 8 to 16 MHz range", bits(values["RCC_PLL1CFGR"], 0, 4) == 0b1110),
        ("PLL1M is 1 and PLL1MBOOST divides by 2", bits(values["RCC_PLL1CFGR"], 8, 8) == 0b0001_0000),
        ("output R of PLL1 is on", bits(values["RCC_PLL1CFGR"], 18, 1) == 1),
        ("PLL1N is 20", bits(values["RCC_PLL1DIVR"], 0, 9) + 1 == 20),
        ("PLL1R is 2", bits(values["RCC_PLL1DIVR"], 24, 7) + 1 == 2),
        ("range 1 with the booster, ready", bits(values["PWR_VOSR"], 14, 5) == 0b11111),
        ("4 wait states and no prefetch", values["FLASH_ACR"] & 0x10F == 4),
    ]
    return [f"{name}: not so" for name, holds in expected if not holds]


def secure_failures(values: dict[str, int]) -> list[str]:
    """Gives the failures of the Secure configuration against DEMO-U5-IOT-006."""
    expected = [
        ("SAU_CTRL is zero", values["SAU_CTRL"] == 0),
        ("each NVIC_ITNS register is zero", all(values[f"NVIC_ITNS{n}"] == 0 for n in range(4))),
        ("LOCKSAU and LOCKSVTAIRCR are set, LOCKSMPU is clear", values["SYSCFG_CSLCKR"] & 0b111 == 0b101),
        ("the TZSC of GTZC1 is locked", values["GTZC1_TZSC_CR"] & 1 == 1),
        ("the TZSC of GTZC2 is locked", values["GTZC2_TZSC_CR"] & 1 == 1),
        ("each super-block of SRAM1 is locked", values["MPCBB1_CFGLOCKR1"] == 0xFFF),
        ("each super-block of SRAM2 is locked", values["MPCBB2_CFGLOCKR1"] == 0xF),
        ("each super-block of SRAM3 is locked", values["MPCBB3_CFGLOCKR1"] == 0xFFFF_FFFF),
    ]
    return [f"{name}: not so" for name, holds in expected if not holds]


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
        ["probe-rs", command[0], "--probe", f"0483:374e:{serial}", "--chip", CHIP, "--connect-under-reset", *command[1:]],
        check=True,
        stdout=subprocess.DEVNULL,
    )


def flash(serial: str, image: str) -> None:
    """Writes a HEX image, checks it, and resets the board."""
    probe(serial, "download", "--binary-format", "hex", "--verify", image)
    probe(serial, "reset")


def read_console(serial: str, seconds: float) -> str:
    """Resets the board and gives the console text of `seconds` seconds."""
    import serial as pyserial
    from serial.tools import list_ports

    device = next((port.device for port in list_ports.comports() if port.serial_number == serial), None)
    if device is None:
        raise BenchError(f"no serial port of the STLINK-V3E {serial}")
    received = bytearray()
    with pyserial.Serial(device, 115200, timeout=0.2) as port:
        port.reset_input_buffer()
        probe(serial, "reset")
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            received += port.read(256)
    return received.decode("ascii", errors="replace").replace("\r", "")


def timed_read(session: Session, address: int) -> tuple[float, int, float]:
    """Reads one word, with the host time before and after the read."""
    before = time.time()
    value = session.read(address)
    return before, value, time.time()


def ph6(session: Session) -> list[str]:
    """Reads and checks PH6."""
    values = [session.read(address) for address in (GPIOH_MODER, GPIOH_PUPDR, GPIOH_ODR)]
    print(f"GPIOH_MODER 0x{values[0]:08x}, GPIOH_PUPDR 0x{values[1]:08x}, GPIOH_ODR 0x{values[2]:08x}")
    return ph6_failures(*values)


def named(session: Session, registers: dict[str, int]) -> dict[str, int]:
    """Reads each named register, and prints it."""
    values = {name: session.read(address) for name, address in registers.items()}
    for name, value in values.items():
        print(f"{name} 0x{value:08x}")
    return values


def run(serial: str, seconds: float, images: str, trap: int, safe: list[tuple[int, int]]) -> list[str]:
    """Runs each check in order, and gives the failures."""
    failures = []
    print("--- the option bytes (DEMO-U5-IOT-002)")
    session = Session(serial)
    optr = session.read(FLASH_OPTR)
    session.close()
    print(f"FLASH_OPTR 0x{optr:08x}")
    failures += option_bytes_failures(optr)
    if failures:
        return failures
    print("--- the console (DEMO-U5-IOT-002, DEMO-U5-IOT-005, DEMO-U5-IOT-008)")
    flash(serial, f"{images}/release.hex")
    text = read_console(serial, seconds)
    print(text)
    failures += console_failures(text)
    failures += sensor_failures(text)
    failures += rate_failures(text)
    print("--- before the first task (DEMO-U5-IOT-003)")
    session = Session(serial, reset_halt=True)
    session.run_to(trap)
    failures += ph6(session)
    session.close()
    print("--- after the first task (DEMO-U5-IOT-004, DEMO-U5-IOT-006)")
    # The core stays halted at the breakpoint after the detach, so a reset starts the system again.
    probe(serial, "reset")
    time.sleep(1)
    session = Session(serial)
    failures += clock_failures(named(session, CLOCKS))
    failures += secure_failures(named(session, SECURE))
    first = timed_read(session, TIM2_CNT)
    time.sleep(20)
    second = timed_read(session, TIM2_CNT)
    session.close()
    rate = rate_of(first, second)
    print(f"TIM2: {rate.counts} counts in {rate.host_s:.3f} s (each read within {rate.uncertainty_s:.3f} s): {rate.error() * 100:+.3f} %")
    if abs(rate.error()) > 0.01:
        failures.append("TIM2 differs from 1 MHz by more than 1 %")
    print("--- the safe state (DEMO-U5-IOT-003)")
    flash(serial, f"{images}/safety-fault.hex")
    time.sleep(2)
    session = Session(serial)
    failures += ph6(session)
    pc = session.pc()
    session.close()
    print(f"PC 0x{pc:08x}")
    if not in_ranges(pc, safe):
        failures.append(f"the program counter 0x{pc:08x} is not in the safe state")
    flash(serial, f"{images}/release.hex")
    return failures


def main(arguments: list[str]) -> int:
    serial, seconds, images, trap, *safe = arguments
    failures = run(serial, float(seconds), images, int(trap, 16), [parse_range(text) for text in safe])
    for failure in failures:
        print(f"u5_bench: FAIL {failure}", file=sys.stderr)
    if failures:
        print(f"u5_bench: {len(failures)} checks failed", file=sys.stderr)
        return 1
    print("u5_bench: each check passed")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
