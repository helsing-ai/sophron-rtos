# @relation(SPH-PERF-001, SPH-PERF-002, SPH-PERF-003, SPH-PERF-006, SPH-PERF-007, SPH-PERF-010, SPH-PERF-011, scope=file)
# SPDX-FileCopyrightText: 2026 Helsing GmbH
# SPDX-License-Identifier: Apache-2.0
"""Measures the kernel of the QEMU scenario system on each emulated machine, and reports the figures.

Each figure is a number of instructions on a named emulated machine, or a number of bytes. No figure
is a time or a number of cycles: the emulator models no pipeline, cache, wait state or bus
(SPH-PERF-006).

The script:

1. builds the window plugin against the QEMU on the path (scripts/build-qemu-plugin.sh);
2. runs the scenario system of DEMO-QEMU-006 two times on each machine under
   `-icount shift=5,sleep=off`, and fails when the two reports differ (SPH-PERF-002);
3. names the kernel path of each entry, and gives for each path the largest count, with the task
   and the instruction address that started the entry (SPH-PERF-001, SPH-PERF-003). It fails when
   the run holds no entry of a path;
4. gives the count of each kernel function in the largest entry of each path (SPH-PERF-007);
5. gives the largest use of the kernel stack and of each task stack (SPH-PERF-010);
6. gives the size of each section of each executable and the code and read-only data of each crate
   (SPH-PERF-011).

Usage: perf_qemu.py    build the scenario system, measure it and write the report.
"""

import os
import re
import subprocess
import sys
from pathlib import Path

REPORT = "build/perf-qemu/report.md"
WORK = "target/perf"
# The run ends when the supervisor commands the safe state at the start of its last round. The limit
# only stops a run that does not reach it.
LIMIT_SECONDS = 120
V7 = "thumbv7em-none-eabihf"
V8 = "thumbv8m.main-none-eabi"
# Each machine, the target of its images, the manifest, and its kernel binary.
MACHINES = [
    ("mps2-an386", V7, "demos/qemu-perf/manifest.toml", "kernel-qemu-an386"),
    ("mps2-an500", V7, "demos/qemu-perf/manifest.toml", "kernel-qemu-an500"),
    ("mps3-an524", V8, "demos/qemu-perf-v8/manifest.toml", "kernel-qemu-an524"),
]
# The kinds of system call, by the call word in r4 (hs_sophron_task words.rs).
SYSCALLS = ["Recv", "Post", "Send", "Reply", "SetTimer", "ClearTimer", "Now", "UnmaskIrq", "Panic",
            "Restart", "Faults", "ReportFault", "TaskState", "DeviceId"]
# The exception numbers of the faults of an Arm M-profile processor.
FAULTS = {4: "memory access", 6: "illegal instruction"}
SVCALL = 11
# The kernel paths of SPH-PERF-001 that each run must hold. A system call that returns to its caller
# exists only for the kinds that do not block, and a system call that switches exists for each kind
# that can switch. The paths that the scenario drives on purpose are listed; a path that the run
# does not hold fails the run (SPH-PERF-003).
REQUIRED = (
    [f"system call {kind}, returns to the caller" for kind in
     ["Post", "Reply", "SetTimer", "ClearTimer", "Now", "UnmaskIrq", "Faults", "TaskState",
      "DeviceId"]]
    + [f"system call {kind}, switches to another task" for kind in ["Recv", "Send"]]
    + ["alarm", "interrupt that wakes a task", "task fault, memory access", "task fault, illegal instruction",
       "task fault, panic", "task fault, budget overrun", "task fault, system call violation",
       "task fault, reported", "supervisor restart of a task"]
)


def tasks_of(manifest: str) -> list[str]:
    """Gives the task names of a manifest in task order."""
    return re.findall(r'^name = "([a-z0-9_]+)"\nentry', Path(manifest).read_text(), re.M)


def run_command(command: list[str], **kwargs) -> str:
    """Runs a command, and fails with its output when it fails."""
    result = subprocess.run(command, capture_output=True, text=True, **kwargs)
    if result.returncode != 0:
        sys.exit(f"perf-qemu: {' '.join(command)} failed:\n{result.stdout}{result.stderr}")
    return result.stdout


def symbols(elf: Path) -> list[tuple[int, int, str, str]]:
    """Gives each sized symbol of an executable: address, size, type letter and demangled name."""
    out = run_command(["rust-nm", "-S", "-C", "--defined-only", str(elf)])
    found = []
    for line in out.splitlines():
        parts = line.split(maxsplit=3)
        if len(parts) == 4:
            found.append((int(parts[0], 16), int(parts[1], 16), parts[2], parts[3]))
    return found


def address_of(elf: Path, pattern: str) -> int:
    """Gives the address of the one symbol whose name matches `pattern`."""
    out = run_command(["rust-nm", str(elf)])
    hits = [int(line.split()[0], 16) for line in out.splitlines() if re.search(pattern, line)]
    if len(hits) != 1:
        sys.exit(f"perf-qemu: {elf}: {len(hits)} symbols match {pattern}")
    return hits[0]


def exception_return(kernel: Path, trap_entry: int) -> int:
    """Gives the address of the exception return of the trap entry: its first `bx lr`."""
    out = run_command(["rust-objdump", "-d", "--no-show-raw-insn", f"--start-address={trap_entry}",
                       f"--stop-address={trap_entry + 0x100}", str(kernel)])
    for line in out.splitlines():
        if re.search(r"\bbx\s+lr\b", line):
            return int(line.split(":")[0], 16)
    sys.exit(f"perf-qemu: {kernel}: the trap entry has no exception return")


def owner_of(address: int, ranges: list[tuple[int, int, str]]) -> str:
    """Gives the name of the range that holds an address, or `kernel`."""
    for base, size, name in ranges:
        if base <= address < base + size:
            return name
    return "kernel"


def regions(manifest: str) -> list[tuple[str, str, int, int, int]]:
    """Gives each region of the region plan: task, label, base, size and attributes."""
    out_dir = Path(WORK) / "plan" / Path(manifest).parent.name
    run_command(["./target/debug/sophron-build", manifest, str(out_dir)])
    rows = []
    for line in (out_dir / "regions.tsv").read_text().splitlines()[1:]:
        if not line.strip():
            break
        task, label, base, size, attributes = line.split("\t")
        rows.append((task, label, int(base, 16), int(size), int(attributes, 16)))
    return rows


def classify(window: dict, code: list[tuple[int, int, str]], supervisor: str) -> str:
    """Names the kernel path of one entry (SPH-PERF-001)."""
    exception = window["exception"]
    trapped = owner_of(window["before"], code)
    resumed = owner_of(window["after"], code)
    if window["index"] == 0:
        return "boot"
    if exception in FAULTS:
        return f"task fault, {FAULTS[exception]}"
    if exception == SVCALL:
        kind = SYSCALLS[window["r4"]] if window["r4"] < len(SYSCALLS) else "unknown"
        if kind == "Panic":
            return "task fault, panic"
        if window["marked"] and kind == "ReportFault":
            return "task fault, reported"
        if window["marked"] and kind == "Restart":
            return "supervisor restart of a task"
        if window["marked"]:
            return "task fault, system call violation"
        if kind == "Restart":
            return "supervisor restart of a task"
        where = "returns to the caller" if resumed == trapped else "switches to another task"
        return f"system call {kind}, {where}"
    if window["alarm"]:
        if window["marked"]:
            return "task fault, budget overrun"
        return "alarm"
    return "interrupt that wakes a task"


def parse_plugin(text: str) -> tuple[list[dict], dict[tuple[int, int], int], dict[int, dict[int, int]]]:
    """Gives the windows, the lowest stack pointer of each range, and the profile of each window."""
    windows, stacks, profiles = [], {}, {}
    for line in text.splitlines():
        fields = line.split()
        if not fields:
            continue
        if fields[0] == "window":
            values = dict(field.split("=") for field in fields[2:])
            windows.append({
                "index": int(fields[1]), "before": int(values["before"], 16),
                "after": int(values["after"], 16), "exception": int(values["exception"]),
                "r4": int(values["r4"], 16), "r5": int(values["r5"], 16),
                "marked": values["marked"] == "1", "insns": int(values["insns"]),
            })
        elif fields[0] == "stack":
            low, high = (int(part, 16) for part in fields[1].split("-"))
            stacks[(low, high)] = int(fields[2].split("=")[1], 16)
        elif fields[0] == "profile":
            profiles.setdefault(int(fields[1]), {})[int(fields[2], 16)] = int(fields[3])
    return windows, stacks, profiles


def run_qemu(machine: str, images: Path, kernel: Path, tasks: list[str], plugin_args: str, log: Path) -> str:
    """Runs the scenario system on one machine with the plugin, and gives the plugin report."""
    loaders = []
    for task in tasks:
        loaders += ["-device", f"loader,file={images / task}"]
    command = ["timeout", str(LIMIT_SECONDS), "qemu-system-arm", "-M", machine, "-nographic",
               "-monitor", "none", "-icount", "shift=5,sleep=off",
               "-plugin", f"{plugin()},{plugin_args}", "-d", "plugin", "-D", str(log),
               "-semihosting-config", "enable=on,target=native",
               "-serial", f"file:{log.with_suffix('.uart')}", "-kernel", str(kernel)] + loaders
    result = subprocess.run(command, capture_output=True, text=True)
    # The supervisor ends the run with the safe state, which stops the emulator with status 1.
    if result.returncode != 1 or "sophron: safe state" not in result.stdout + result.stderr:
        sys.exit(f"perf-qemu: {machine}: the run did not end in the safe state of the scenario "
                 f"(status {result.returncode}):\n{result.stdout}{result.stderr}")
    return log.read_text()


def plugin() -> str:
    """Gives the path of the window plugin."""
    name = "libwindow.dylib" if sys.platform == "darwin" else "libwindow.so"
    return str(Path(WORK) / name)


def function_counts(profile: dict[int, int], functions: list[tuple[int, int, str]]) -> list[tuple[str, int]]:
    """Gives the instructions of each kernel function in one entry, largest first (SPH-PERF-007)."""
    counts: dict[str, int] = {}
    for pc, n in profile.items():
        name = owner_of(pc, functions)
        counts[name] = counts.get(name, 0) + n
    return sorted(counts.items(), key=lambda item: (-item[1], item[0]))


def short(name: str) -> str:
    """Gives a demangled name without its hash and generic arguments."""
    name = re.sub(r"::h[0-9a-f]{16}$", "", name)
    name = re.sub(r"<[^<>]*>", "", re.sub(r"<[^<>]*>", "", name))
    return name


def crate_of(name: str) -> str:
    """Gives the crate of a demangled symbol name. A trait method `<Type as Trait>::f` counts for the
    crate of the type."""
    name = name.lstrip("<").lstrip("_")
    for prefix in ("impl ", "dyn "):
        name = name.removeprefix(prefix)
    if "::" not in name:
        return "(no crate)"
    return name.split("::")[0]


def same_reports(first: str, second: str) -> bool:
    """Tells whether two runs gave the same report (SPH-PERF-002)."""
    return first == second


def missing_paths(largest: dict) -> list[str]:
    """Gives each kernel path that the run must hold and does not (SPH-PERF-003)."""
    return [path for path in REQUIRED if path not in largest]


def stack_use(top: int, lowest: int) -> int:
    """Gives the largest use of a stack from its top and the lowest stack pointer (SPH-PERF-010)."""
    return top - lowest


def sizes(elf: Path) -> tuple[dict[str, int], dict[str, int]]:
    """Gives the size of each section that the executable loads or reserves, and the code and
    read-only data of each crate (SPH-PERF-011)."""
    sections = {}
    for line in run_command(["rust-size", "-A", str(elf)]).splitlines()[2:]:
        parts = line.split()
        if len(parts) == 3 and not parts[0].startswith((".debug", ".comment", ".ARM", ".symtab", ".strtab", ".shstrtab")):
            if int(parts[1]) > 0:
                sections[parts[0]] = int(parts[1])
    crates: dict[str, int] = {}
    for _address, size, kind, name in symbols(elf):
        if kind.lower() in ("t", "r"):
            crate = crate_of(name)
            crates[crate] = crates.get(crate, 0) + size
    return sections, crates


def measure(machine: str, target: str, manifest: str, kernel_name: str) -> dict:
    """Runs the scenario two times on one machine, and gives its figures."""
    images = Path(WORK) / target / "release"
    kernel = images / kernel_name
    tasks = tasks_of(manifest)
    # The kernel checks the image CRCs at boot (SPH-SHIM-058).
    run_command(["./scripts/seal-images.sh", str(images), kernel_name] + tasks)
    trap = address_of(kernel, r"target10trap_entry")
    fault = address_of(kernel, r"target11fault_entry")
    exit_address = exception_return(kernel, trap)
    fault_task = address_of(kernel, r"10fault_task")
    plan = regions(manifest)
    code = [(base, size, task) for task, label, base, size, _ in plan if label.endswith(".code")]
    data = {task: (base, size) for task, label, base, size, _ in plan if label.endswith(".data")}
    supervisor = tasks[0]
    # The kernel stack: from the end of the kernel data to the initial stack pointer.
    top = address_of(kernel, r"__sophron_main_stack_top")
    kernel_low = address_of(kernel, r"__sophron_idle_stack_top")
    stacks = [(kernel_low, top)]
    task_stacks = {}
    for task in tasks:
        stack_top = address_of(images / task, r"__sophron_stack_top")
        base, _size = data[task]
        task_stacks[task] = (base, stack_top)
        stacks.append((base, stack_top))
    stack_arg = ":".join(f"0x{low:x}-0x{high:x}" for low, high in stacks)
    common = f"entry=0x{trap:x}:0x{fault:x},exit=0x{exit_address:x},mark=0x{fault_task:x},stacks={stack_arg}"
    logs = Path(WORK) / "runs"
    logs.mkdir(parents=True, exist_ok=True)
    first = run_qemu(machine, images, kernel, tasks, common, logs / f"{machine}-1.log")
    second = run_qemu(machine, images, kernel, tasks, common, logs / f"{machine}-2.log")
    if not same_reports(first, second):
        sys.exit(f"perf-qemu: {machine}: the two runs gave different reports (SPH-PERF-002); "
                 f"compare {logs}/{machine}-1.log and {logs}/{machine}-2.log")
    windows, lowest, _ = parse_plugin(first)
    alarm_irq = 16 + (10 if machine.startswith("mps2") else 5)
    for window in windows:
        window["alarm"] = window["exception"] == alarm_irq
        window["path"] = classify(window, code, supervisor)
    largest: dict[str, dict] = {}
    for window in windows:
        path = window["path"]
        if path == "boot":
            continue
        if path not in largest or window["insns"] > largest[path]["insns"]:
            largest[path] = window
    missing = missing_paths(largest)
    if missing:
        sys.exit(f"perf-qemu: {machine}: the run holds no entry of these kernel paths (SPH-PERF-003): "
                 + ", ".join(missing))
    # A third run with the profile of the largest entry of each path (SPH-PERF-007).
    indices = ":".join(str(largest[path]["index"]) for path in sorted(largest))
    profiled = run_qemu(machine, images, kernel, tasks, f"{common},profile={indices}",
                        logs / f"{machine}-profile.log")
    _, _, profiles = parse_plugin(profiled)
    functions = [(address, size, short(name)) for address, size, kind, name in symbols(kernel)
                 if kind.lower() == "t" and size > 0]
    paths = {}
    for path in sorted(largest):
        window = largest[path]
        paths[path] = {
            "instructions": window["insns"],
            "task": owner_of(window["before"], code),
            "address": f"0x{window['before']:08x}",
            "functions": function_counts(profiles.get(window["index"], {}), functions)[:12],
        }
    restart = paths["supervisor restart of a task"]
    zeroed = [(label, size) for task, label, _base, size, attributes in plan
              if task == "server" and (label.endswith(".data") or attributes & 0x10)]
    restart["zeroed"] = [f"{label}: {size} bytes" for label, size in zeroed]
    stacks_used = {"kernel": {"used": stack_use(top, lowest[(kernel_low, top)])}}
    for task, (low, high) in task_stacks.items():
        stacks_used[task] = {"used": stack_use(high, lowest[(low, high)])}
    executables = {}
    for name in [kernel_name] + tasks:
        executables[name] = dict(zip(("sections", "crates"), sizes(images / name)))
    return {"paths": paths, "stacks": stacks_used, "executables": executables}


def version() -> str:
    """Gives the version of the emulator."""
    return run_command(["qemu-system-arm", "--version"]).splitlines()[0]


def build() -> None:
    """Builds the plugin, the build tool and the images of the scenario system."""
    run_command(["./scripts/build-qemu-plugin.sh", WORK])
    run_command(["cargo", "build", "--locked", "-q", "-p", "hs-sophron-build"])
    for target, package in [(V7, "hs-sophron-demo-qemu-perf"), (V8, "hs-sophron-demo-qemu-perf-v8")]:
        run_command(["cargo", "build", "--locked", "-q", "--release", "--target", target, "-p", package,
                     "--target-dir", WORK])


def measure_all() -> dict:
    """Measures each machine, and gives the figures of each."""
    machines = {}
    for machine, target, manifest, kernel in MACHINES:
        print(f"perf-qemu: {machine}: two runs of the scenario system", flush=True)
        machines[machine] = measure(machine, target, manifest, kernel)
        print(f"perf-qemu: {machine}: the two runs gave the same report (SPH-PERF-002)", flush=True)
    return machines


def report_text(machines: dict, emulator: str) -> str:
    """Gives the text of the report."""
    lines = [f"# Kernel figures on QEMU ({emulator})", "",
             "Each count is a number of instructions on the named emulated machine. It is not a time "
             "and not a number of cycles (SPH-PERF-006).", ""]
    for machine, found in machines.items():
        lines += [f"## {machine}", "", "| Kernel path | Instructions on " + machine + " | Task | Address |",
                  "| --- | --- | --- | --- |"]
        for path, entry in found["paths"].items():
            lines.append(f"| {path} | {entry['instructions']} | {entry['task']} | {entry['address']} |")
        restart = found["paths"]["supervisor restart of a task"]
        lines += ["", "The restart sets these regions to zero: " + ", ".join(restart["zeroed"]) + ".", ""]
        lines += ["Instructions of each kernel function in the largest entry of each path (SPH-PERF-007):", ""]
        for path, entry in found["paths"].items():
            parts = ", ".join(f"{name} {n}" for name, n in entry["functions"])
            lines.append(f"- {path}: {parts}")
        lines += ["", "| Stack | Largest use in the run, bytes |", "| --- | --- |"]
        for name, stack in found["stacks"].items():
            lines.append(f"| {name} | {stack['used']} |")
        lines += ["", "| Executable | Sections, bytes | Code and read-only data of each crate, bytes |",
                  "| --- | --- | --- |"]
        for name, executable in found["executables"].items():
            sections = ", ".join(f"{section} {size}" for section, size in executable["sections"].items())
            crates = ", ".join(f"{crate} {size}" for crate, size in
                               sorted(executable["crates"].items(), key=lambda item: -item[1]))
            lines.append(f"| {name} | {sections} | {crates} |")
        lines.append("")
    return "\n".join(lines)


def write_report(machines: dict, emulator: str) -> None:
    """Writes the report."""
    Path(REPORT).parent.mkdir(parents=True, exist_ok=True)
    Path(REPORT).write_text(report_text(machines, emulator))


def main(argv: list[str]) -> int:
    if len(argv) != 1:
        print(__doc__, file=sys.stderr)
        return 2
    os.chdir(Path(__file__).resolve().parent.parent)
    build()
    emulator = version()
    write_report(measure_all(), emulator)
    print(f"perf-qemu: report in {REPORT}")
    return 0

if __name__ == "__main__":
    sys.exit(main(sys.argv))
