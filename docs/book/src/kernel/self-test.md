<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Processor self-tests

The memory protection unit, the flash and the shared registers of the chip are privileged. A task
cannot read them, so a task cannot test them. The self-test call gives a safety task the mechanism:
each call runs one step of the self-test list of the target in privileged code (SPH-SHIM-060). The
task gives the schedule and the policy. This page explains the call, the step list and the image CRC
step.

## The self-test call

A task makes the call with `sys.self_test()`. The call runs the next step of the list and gives a
`StepResult`:

- `step` is the index of the step in the list.
- `passed` is true when the step found no fault and ended within its time bound.

A failure is data, not a fault. The task reports it to the health task as a health word. With the
policy `fault`, the health task then reports a fault of the task (SPH-KRN-080), and the kernel
commands the safe state, because the task is a safety task (SPH-KRN-062). The page
[The health task and built-in tests](health.md) describes the report.

Only a safety task with the grant `self_test` can make the call:

| Where | Rule | Requirement |
| --- | --- | --- |
| Build tool | Stops the build when a task that is not a safety task states `self_test` in `grants` or `debug_grants`. | SPH-BLD-052 |
| Kernel, at boot | Refuses the image table and commands the safe state when a task that is not a safety task has the grant. | SPH-KRN-086 |
| Kernel, at the call | Faults a caller without the grant with a system call violation. | SPH-KRN-070 |

The kernel core grants the call. The shim core then runs the step when it resumes the caller, after
it programs the regions of the caller. A step of the architecture layer thus reads the region plan
of the caller. The time of the step is time of the caller, so it counts against the budget of the
caller.

The host port has no step list and runs no step. On the host, the kernel core grants the call and
the task gets no step result, so the call faults the caller.

## The step list

Each target states its list as constants of its layers (SPH-PORT-091):

1. `Arch::SELF_TEST_STEPS`, the steps of the architecture layer.
2. `Chip::SELF_TEST_STEPS`, the steps of the chip layer.

Each step is a `SelfTestStep`:

| Field | Contents |
| --- | --- |
| `kind` | `MpuReadBack` or `ImageCrc`, which the shim core runs; `Arch(n)`, which `Arch::run_arch_step` runs; or `Chip(n)`, which `Chip::run_chip_step` runs. |
| `part` | The part of the hardware that the step tests. |
| `technique` | The diagnostic technique, with its reference in IEC 61508-7. |
| `table` | The table of IEC 61508-2 Annex A that gives the technique and its maximum diagnostic coverage. |
| `bound_us` | The bound on the time of one call of the step, in microseconds. |

The shim core refuses to boot when the list breaks one of these rules:

- each step states a part, a technique and a bound that is not zero;
- the architecture layer states only `MpuReadBack` and `Arch` steps;
- the chip layer states exactly one `ImageCrc` step, and no step of the architecture layer;
- the list holds 256 steps or fewer.

After the last step, the next call runs the first step again. One pass through the list is a cycle.

## The memory protection read-back step

A region register can change after boot, for example by a soft error, and the isolation is then
gone with no fault. Each architecture layer with a memory protection unit states the read-back step
`MpuReadBack` (SPH-SHIM-061). The shim core runs it with `Arch::read_back_regions`, the read-back
of the boot check (SPH-SHIM-059). The step reads each region register and compares it with the
region plan of the calling task: each region of the task in its slot, and each other slot disabled.
The memory protection unit holds that plan, because the shim core runs the step after it programs
the regions of the caller.

A register that differs fails the step. The next switch to another task programs each slot again,
so a transient change can pass the next cycle; the task reports each failure.

## The image CRC step

The image CRC step checks the images in flash after boot, with the CRC-32C and the image records of
the boot check (SPH-SHIM-062, SPH-SHIM-058). The page
[The image check and the boot path](image-check.md) describes the records.

Each call of the step computes the CRC of one part of the images. A part holds at most the
`part_bytes` of the step, and does not cross the end of an image. When a part ends an image, the step
compares the CRC of the image with the image table. The step then passes or fails for that image.

The step reads the images in this order: the image table, the kernel image, and the image of each
task. It stays the next step of the list until its parts cover each image, so one cycle of the list
covers each image one time.

## Time bounds

The time of the longest step must fit in the budget of the calling task. A step that takes longer
than the budget is a budget fault of a safety task, and the kernel then commands the safe state
(SPH-KRN-062). The size of a CRC part therefore sets the time of the image CRC step.

The read-back step of each architecture layer:

| Architecture layer | Bound of the read-back | Basis of the bound |
| --- | --- | --- |
| `armv7m` | 100 µs | 16 region slots, about 1 000 instructions, at the 25 MHz of the QEMU MPS2 machines |
| `armv8m` | 100 µs | 16 region slots, about 1 000 instructions, at the 32 MHz of the QEMU AN524 machine |
| `rv32` | 20 µs | 8 dynamic entries, about 400 instructions, at the 150 MHz of the RP2350 |

The constant `READ_BACK_BOUND_US` of each architecture layer holds the bound.

The image CRC step of each chip layer:

| Target | Image CRC part | Bound of one part | Basis of the bound |
| --- | --- | --- | --- |
| `stm32h7x3` | 1024 bytes | 100 µs | 480 MHz, about 12 instructions for each byte, flash wait states |
| `s32k3` | 1024 bytes | 200 µs | 240 MHz, about 12 instructions for each byte, flash wait states |
| `rp2350` | 1024 bytes | 400 µs | 150 MHz, about 12 instructions for each byte, cache misses of the flash |
| `qemu-mps2` | 1024 bytes | 1000 µs | 25 MHz clock of the machine |
| `qemu-an524` | 1024 bytes | 1000 µs | 32 MHz clock of the machine |

Each bound is an estimate from an instruction count, not a measurement on the hardware. The constants `CRC_PART_BYTES` and `CRC_PART_BOUND_US` of each chip layer hold them.

## The diagnostic test interval

The period of the task that makes the calls, multiplied by the number of calls of one cycle, is the
diagnostic test interval. The integrator sets the period against the process safety time of the
safety function (SPH-AC-054). The number of calls of one cycle is the number of steps that are not
the image CRC step, plus the length of the images divided by the part size, rounded up for each
image.

## The memory steps of the chip layers

The memory steps of the chip layers cover the faults of RAM and flash that the hardware detects at
run time. The image CRC step covers the flash content.

| Chip layer | Uncorrectable error | Corrected errors | CRC-32C of the boot check |
| --- | --- | --- | --- |
| `stm32h7x3` | RAMECC1 to RAMECC3 and the ECC of each flash bank | `Chip(0)` the RAM, `Chip(1)` the flash, each with a bound of 10 µs | The general CRC unit (SPH-CHIP-H7-045) |
| `s32k3` | ERM_0, ERM_1 and the FCCU | `Chip(0)` the RAM, `Chip(1)` the flash, from CORR_ERR_CNTn of each ERM channel, each with a bound of 20 µs | The CRC module (SPH-CHIP-S32K3-029) |
| `rp2350` | None: the SRAM has no ECC | No step (SPH-CHIP-RP2350-027) | Software |
| `qemu-mps2`, `qemu-an524` | None | No step | Software |

At an uncorrectable error, the shim core enters the safe state, and no step fails. The chip layer
names the interrupt of each report as a fault interrupt, and the shim core enables it at boot and
asks the chip layer on each trap (SPH-SHIM-063, SPH-SHIM-064). A step of the corrected errors reads
and resets the count of its memory, and fails when the count since its last call is not zero
(SPH-PORT-087). A rising count can show a part that ages; the integrator chooses `record` or `fault`
as the health policy of the calling task.

The image CRC step uses the software CRC-32C on each target. The CRC unit of a chip serves the boot
check only, because the step carries the CRC state from one call to the next.

## The clock step of the S32K3

The S32K3 chip layer adds `Chip(2)`, the step of the clock monitors, with a bound of 20 µs and Table
A.11 of IEC 61508-2, the clock (SPH-CHIP-S32K3-046). It reads the status of CMU_0, CMU_3 and CMU_4,
and fails when a monitor holds an event. CMU_0 also raises an interrupt, which commands the safe
state. CMU_3 and CMU_4 raise nothing: their only reaction is a destructive reset, which the chip layer
does not use. For them, the step is the only report, and the diagnostic test interval bounds the time
to find a clock fault. [The start-up tests](start-up-tests.md#why-no-clock-monitor-resets-the-chip)
gives the reasons.

## Related pages

- [The health task and built-in tests](health.md)
- [The image check and the boot path](image-check.md)
- [The task interface](../reference/task-interface.md)
- [Porting to a new chip](../targets/porting.md)
