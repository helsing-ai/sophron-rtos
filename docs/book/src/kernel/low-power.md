<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Low power

Sophron has no periodic tick, and the processor sleeps whenever no task is runnable. This gives the
power saving of a tickless idle with no configuration. Sophron does not provide deeper sleep states.

## No tick

The kernel arms one alarm for the earliest event that needs it. That event is a timer deadline, a
budget limit or the start of a period (SPH-KRN-022, SPH-KRN-053). Between these times, only a device
interrupt wakes the processor. A tickless kernel needs no suppression of the tick, because no tick
exists.

## The idle context

When the kernel selects no task, the architecture layer waits for an interrupt in a privileged
context of its own. This context has a stack in kernel memory, and does not resume a task context
(SPH-ARCH-V7M-011, SPH-ARCH-V8M-012).

The idle loop of the ARMv7-M and the ARMv8-M architecture layers executes the `wfi` instruction in a
loop (`crates/targets/arch/armv7m/src/target.rs`, `crates/targets/arch/armv8m/src/target.rs`):

```text
2:
    wfi
    b 2b
```

The processor stops its clock until the next interrupt. The alarm interrupt or a device interrupt
then enters the kernel, and the kernel selects a task.

The idle context is not a task. An idle task would use a slot of the table and its own regions. It
would also use its whole budget in each activation (SPH-ARCH-V7M-011).

## The effect on peripherals

The sleep of `wfi` is the sleep mode of the processor. Some chips have a separate clock enable for
each peripheral in sleep mode: the RCC_xxxLPENR registers of the STM32H7, the RCC_xxxSMENR registers
of the STM32U5 and the SLEEP_EN registers of the RP2350. A peripheral runs while the processor sleeps
only when both of its enables are set. Earlier code can clear the sleep enables; the ArduPilot
bootloader does this before it starts the image. The time base then stops in the first `wfi`, and no
alarm wakes the processor.

So the chip layer writes each sleep enable with its reset value before it sets the clocks, and the
run enable stays the only switch of each peripheral clock (SPH-PORT-060, SPH-CHIP-H7-052,
SPH-CHIP-U5-028, SPH-CHIP-RP2350-028). The architecture layer writes SCR with zero, so that a
SLEEPDEEP bit of earlier code does not make the `wfi` enter a stop mode of the chip (SPH-ARCH-V7M-021,
SPH-ARCH-V8M-024).

On the STM32H7, the chip layer then turns off the sleep-mode clock of the ULPI interface of the USB
core (SPH-CHIP-H7-015). The core uses its internal transceiver, not ULPI. With that clock on, the USB
device sends no data to the host while the processor sleeps in the idle loop.

## What Sophron does not provide

- **No deeper sleep states.** The idle context executes `wfi` only. Sophron does not enter a stop or
  standby mode of the chip. The time base must stay monotonic, and the alarm must come within its
  declared latency (SPH-SHIM-013, SPH-SHIM-014). A deeper state of a chip can stop the clock of the
  timer that gives the time base and the alarm, and the clocks of the peripherals of the tasks.
- **No idle hook.** No task code runs in the idle context. Work that runs when the system has spare
  time belongs in a task of the lowest priority, with its own budget.
- **No pre-sleep or post-sleep callbacks.** The idle context holds no code of a task or a board.
