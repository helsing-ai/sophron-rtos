# @relation(SPH-ARCH-RV32-001, SPH-ARCH-RV32-011, SPH-ARCH-RV32-012, scope=file, role=Verifies)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Checks the linked images of an RV32 hart against the requirements of the RV32 architecture layer.

The script reads each image with `rust-readobj` and `rust-objdump`, and fails when one of these is
false:

- each image is a 32-bit RISC-V executable for RV32IMAC with the soft-float ABI, and holds no
  instruction of the F, D or Zcmp extension (SPH-ARCH-RV32-001);
- the idle context of the kernel sets mstatus.MPP to machine mode before its first `ecall`, then sets
  mstatus.MIE and executes `wfi` in a loop, on the idle stack, which is in the kernel RAM
  (SPH-ARCH-RV32-011);
- the reset handler of the kernel calls `configure` before `start`, so before the first trap, and
  `configure` clears mstatus.MIE and mie, writes mtvec with the trap entry, clears each enable window
  of the interrupt controller, and turns each dynamic region of the physical memory protection unit
  off (SPH-ARCH-RV32-012).

The objdump of the image decodes with Zcmp enabled, so that a Zcmp instruction shows as `cm.*` and
not as a compressed instruction of another meaning.

Usage: check_rv32_images.py KERNEL [TASK ...]
"""

import re
import subprocess
import sys
from pathlib import Path

# The extensions that an image for the hart can hold (SPH-ARCH-RV32-001). The `arch` attribute of
# the toolchain also names the parts of M and A, and the compressed subset Zca of C.
ALLOWED_EXTENSIONS = {"i", "m", "a", "c", "zmmul", "zaamo", "zalrsc", "zca", "zicsr", "zifencei"}
REQUIRED_EXTENSIONS = {"i", "m", "a", "c"}
# e_flags of a RISC-V ELF file: EF_RISCV_FLOAT_ABI, bits 1 and 2. Zero is the soft-float ABI.
FLOAT_ABI_MASK = 0x6
# The enable windows of the Hazard3 interrupt controller of the RP2350: 52 lines in windows of 16.
IRQ_WINDOWS = 4
MSTATUS_MIE = 0x8
MSTATUS_MPP_MACHINE = 0x1800
MEIEA = "0xbe0"

LINE = re.compile(r"^\s*([0-9a-f]+):\s+(\S+)(?:\s+(.*))?$")
FUNCTION = re.compile(r"^([0-9a-f]+) <(.+)>:$")


class CheckError(Exception):
    """A check of an image failed."""


def arch_extensions(arch: str) -> set[str]:
    """Gives the extensions of an `arch` attribute, for example `rv32i2p1_m2p0_c2p0`."""
    if not arch.startswith("rv32"):
        raise CheckError(f"the arch attribute `{arch}` is not of a 32-bit hart")
    found = set()
    for part in arch[4:].split("_"):
        name = re.match(r"[a-z]+", part)
        if name is None:
            raise CheckError(f"the arch attribute `{arch}` holds `{part}`")
        found.add(name.group(0))
    return found


def check_instruction_set(arch: str, flags: int, mnemonics: list[str]) -> None:
    """Fails unless the image is for RV32IMAC with the soft-float ABI, with no F, D or Zcmp
    instruction (SPH-ARCH-RV32-001)."""
    extensions = arch_extensions(arch)
    missing = REQUIRED_EXTENSIONS - extensions
    if missing:
        raise CheckError(f"the image lacks the extensions {sorted(missing)}")
    extra = extensions - ALLOWED_EXTENSIONS
    if extra:
        raise CheckError(f"the image holds the extensions {sorted(extra)}")
    if flags & FLOAT_ABI_MASK:
        raise CheckError(f"the image has the float ABI flags 0x{flags & FLOAT_ABI_MASK:x}")
    for mnemonic in mnemonics:
        if mnemonic.startswith("cm."):
            raise CheckError(f"the image holds the Zcmp instruction `{mnemonic}`")
        if re.match(r"^(c\.)?f[a-z]", mnemonic) and mnemonic not in ("fence", "fence.i"):
            raise CheckError(f"the image holds the floating-point instruction `{mnemonic}`")


def functions(disassembly: str) -> dict[str, list[tuple[int, str, str]]]:
    """Gives the instructions of each function of an objdump: address, mnemonic and operands."""
    found: dict[str, list[tuple[int, str, str]]] = {}
    current = None
    for line in disassembly.splitlines():
        start = FUNCTION.match(line)
        if start:
            current = found.setdefault(start.group(2), [])
            continue
        instruction = LINE.match(line)
        if instruction and current is not None:
            current.append((int(instruction.group(1), 16), instruction.group(2), instruction.group(3) or ""))
    return found


def function(table: dict[str, list[tuple[int, str, str]]], part: str) -> list[tuple[int, str, str]]:
    """Gives the one function whose name holds `part`. A label inside a function, such as
    `.Lpcrel_hi2`, continues that function."""
    names = [name for name in table if part in name]
    if len(names) != 1:
        raise CheckError(f"the kernel holds {len(names)} functions named `{part}`")
    name = names[0]
    body = list(table[name])
    keys = list(table)
    for later in keys[keys.index(name) + 1:]:
        if not later.startswith(".L"):
            break
        body += table[later]
    return body


def immediate(text: str) -> int:
    return int(text, 0)


def csr_writes(body: list[tuple[int, str, str]]) -> list[tuple[str, str, int | None]]:
    """Gives each CSR write of a straight-line function: the instruction, the CSR and the value when
    a constant gives it. The constants come from `li`, `lui`, `addi`, `slli`, `mv` and `auipc`."""
    registers: dict[str, int | None] = {"zero": 0}
    writes = []
    for address, mnemonic, operands in body:
        parts = [part.strip() for part in operands.split(",")]
        if mnemonic in ("csrw", "csrs", "csrc"):
            writes.append((mnemonic, parts[0], registers.get(parts[1])))
            continue
        if mnemonic in ("csrwi", "csrsi", "csrci"):
            writes.append((mnemonic, parts[0], immediate(parts[1])))
            continue
        if not parts or not parts[0]:
            continue
        target = parts[0]
        value = None
        if mnemonic == "li":
            value = immediate(parts[1])
        elif mnemonic == "lui":
            value = immediate(parts[1]) << 12
        elif mnemonic == "auipc":
            value = address + (immediate(parts[1]) << 12)
        elif mnemonic == "mv":
            value = registers.get(parts[1])
        elif mnemonic == "addi" and registers.get(parts[1]) is not None:
            value = registers[parts[1]] + immediate(parts[2])
        elif mnemonic == "slli" and registers.get(parts[1]) is not None:
            value = registers[parts[1]] << immediate(parts[2])
        registers[target] = None if value is None else value & 0xFFFF_FFFF
    return writes


def check_idle(table: dict[str, list[tuple[int, str, str]]], idle_top: int, ram: tuple[int, int]) -> None:
    """Fails unless the idle context runs `wfi` in a loop in machine mode with interrupts enabled, on
    a stack in the kernel RAM (SPH-ARCH-RV32-011)."""
    body = function(table, "start_idle")
    mnemonics = [mnemonic for _, mnemonic, _ in body]
    if "ecall" not in mnemonics:
        raise CheckError("the idle context makes no first trap")
    before = body[:mnemonics.index("ecall")]
    after = body[mnemonics.index("ecall") + 1:]
    machine = [value for kind, csr, value in csr_writes(before) if kind == "csrs" and csr == "mstatus"]
    if not any(value is not None and value & MSTATUS_MPP_MACHINE == MSTATUS_MPP_MACHINE for value in machine):
        raise CheckError("the idle context does not set mstatus.MPP to machine mode")
    enables = [value for kind, csr, value in csr_writes(after) if kind in ("csrs", "csrsi") and csr == "mstatus"]
    if not any(value is not None and value & MSTATUS_MIE for value in enables):
        raise CheckError("the idle context does not enable interrupts after its first trap")
    waits = [address for address, mnemonic, _ in after if mnemonic == "wfi"]
    if not waits:
        raise CheckError("the idle context executes no `wfi`")
    last_address, last, operands = after[-1]
    target = re.match(r"(0x[0-9a-f]+)", operands)
    if last != "j" or target is None or immediate(target.group(1)) != waits[0]:
        raise CheckError(f"the idle context ends with `{last} {operands}`, not a jump back to its `wfi`")
    if not ram[0] < idle_top <= ram[1]:
        raise CheckError(f"the idle stack top 0x{idle_top:08x} is outside the kernel RAM")


def check_earlier_state(table: dict[str, list[tuple[int, str, str]]], trap_entry: int) -> None:
    """Fails unless the reset handler calls `configure` before `start`, and `configure` replaces the
    trap vector, the interrupt enables and the regions that earlier code left (SPH-ARCH-RV32-012)."""
    reset = function(table, "sophron_reset")
    calls = [operands for _, mnemonic, operands in reset if mnemonic == "jalr"]
    configure_at = [index for index, call in enumerate(calls) if "9configure" in call]
    start_at = [index for index, call in enumerate(calls) if "target5start" in call]
    if not configure_at or not start_at or configure_at[0] > start_at[0]:
        raise CheckError("the reset handler does not call `configure` before `start`")
    writes = csr_writes(function(table, "target9configure"))
    index = {write: at for at, write in reversed(list(enumerate(writes)))}

    def first(kind: str, csr: str, value: int | None) -> int:
        found = index.get((kind, csr, value))
        if found is None:
            raise CheckError(f"`configure` has no `{kind} {csr}` of {value}")
        return found

    first("csrci", "mstatus", MSTATUS_MIE)
    cleared_mie = first("csrw", "mie", 0)
    first("csrw", "mtvec", trap_entry)
    off = max(first("csrw", "pmpcfg0", 0), first("csrw", "pmpcfg1", 0))
    for at, (kind, csr, _) in enumerate(writes):
        if kind == "csrs" and csr.startswith("pmpcfg") and at < off:
            raise CheckError("`configure` sets a region before it turns each region off")
        if kind == "csrs" and csr == "mie" and at < cleared_mie:
            raise CheckError("`configure` sets an enable of mie before it clears mie")
    windows = set()
    for kind, csr, value in writes:
        if kind == "csrw" and csr == MEIEA:
            if value is None or value >> 16:
                raise CheckError(f"`configure` writes meiea with {value}, which enables a line")
            windows.add(value & 0x1F)
    if windows != set(range(IRQ_WINDOWS)):
        raise CheckError(f"`configure` clears the enable windows {sorted(windows)}")


def tool(arguments: list[str]) -> str:
    return subprocess.run(arguments, check=True, capture_output=True, text=True).stdout


def symbols(image: Path) -> dict[str, int]:
    found = {}
    for line in tool(["rust-nm", str(image)]).splitlines():
        parts = line.split()
        if len(parts) == 3:
            found[parts[2]] = int(parts[0], 16)
    return found


def check_image(image: Path) -> str:
    """Checks the instruction set of one image, and gives its disassembly."""
    headers = tool(["rust-readobj", "--file-headers", "--arch-specific", str(image)])
    flags = re.search(r"Flags \[ \(0x([0-9a-f]+)\)", headers, re.IGNORECASE)
    arch = re.search(r"TagName: arch\s+Value: (\S+)", headers)
    if "Machine: EM_RISCV" not in headers or "Class: 32-bit" not in headers:
        raise CheckError("the image is not a 32-bit RISC-V executable")
    if flags is None or arch is None:
        raise CheckError("the image has no flags or no arch attribute")
    disassembly = tool(["rust-objdump", "-d", "--mattr=+zcmp", "--no-show-raw-insn", str(image)])
    mnemonics = [match.group(2) for match in map(LINE.match, disassembly.splitlines()) if match]
    check_instruction_set(arch.group(1), int(flags.group(1), 16), mnemonics)
    return disassembly


def main() -> None:
    if len(sys.argv) < 2:
        sys.exit("usage: check_rv32_images.py KERNEL [TASK ...]")
    kernel, tasks = Path(sys.argv[1]), [Path(task) for task in sys.argv[2:]]
    try:
        for task in tasks:
            check_image(task)
            print(f"check-rv32-images: {task.name}: RV32IMAC, soft float, no Zcmp")
        table = functions(check_image(kernel))
        print(f"check-rv32-images: {kernel.name}: RV32IMAC, soft float, no Zcmp")
        names = symbols(kernel)
        entries = [address for name, address in names.items() if "target10trap_entry" in name]
        if len(entries) != 1:
            raise CheckError("the kernel has no single trap entry")
        ram = (names["__sophron_kernel_data_start"], names["__sophron_main_stack_top"])
        check_idle(table, names["__sophron_idle_stack_top"], ram)
        print(f"check-rv32-images: {kernel.name}: the idle context waits with wfi in machine mode")
        check_earlier_state(table, entries[0])
        print(f"check-rv32-images: {kernel.name}: configure replaces the earlier state before the first trap")
    except CheckError as error:
        sys.exit(f"check-rv32-images: {error}")


if __name__ == "__main__":
    main()
