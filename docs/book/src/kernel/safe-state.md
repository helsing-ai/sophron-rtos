<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# The safe state and controlled pins

The safe state is the end state of a Sophron system after a fault that it cannot contain. In the
safe state no task runs and each interrupt is masked. On a board with controlled pins, each pin is
at the level that the board declaration names. Only a processor reset leaves the safe state.

## When the kernel commands the safe state

The kernel commands the safe state on each of these events:

- a fault of a safety task, also a budget overrun or a fault report (SPH-KRN-062);
- an image table that breaks a rule, at boot (SPH-KRN-004, SPH-KRN-054, SPH-KRN-082);
- an image whose CRC-32C differs from the image table, at boot (SPH-SHIM-058). The page
  [The image check and the boot path](image-check.md) explains the check;
- a violation of the shim contract, for example an event with an earlier time (SPH-KRN-006).

The shim core also enters the safe state, with no kernel decision, on a fault in privileged code
(SPH-SHIM-012).

The chip layer commands the safe state on a hardware fault that the part reports
(SPH-PORT-087):

- **Clock failure of the STM32H7.** The clock security system detects a failure of HSE, switches the
  processor to HSI and raises the non-maskable interrupt. The chip layer gives no address for it, so
  the shim core commands the safe state (SPH-CHIP-H7-046, SPH-SHIM-081). The time base and the bit
  rates would change with no fault, so the system does not continue on HSI.
- **Fault collection of the S32K3.** A fault of the lockstep pair, of the interconnect, of the ECC of
  a memory, of the flash or of a supply puts the FCCU in its ALARM state, and then in its FAULT state,
  which drives the EOUT signal (SPH-CHIP-S32K3-024). When the alarm interrupt does not run, the FAULT
  state raises the non-maskable interrupt, which commands the safe state (SPH-CHIP-S32K3-041). The
  chip layer gives the FCCU no reaction that resets the chip, because the safe state commands no
  reset (SPH-CHIP-S32K3-010).
- **Clock monitors of the S32K3.** CMU_0 raises its interrupt when FXOSC leaves its range against
  FIRC, and the interrupt commands the safe state (SPH-CHIP-S32K3-045). CMU_3 and CMU_4 report through
  a self-test step (SPH-CHIP-S32K3-046).
- **Uncorrectable memory errors and the FCCU interrupt.** The STM32H7 and the S32K3 report an
  uncorrectable ECC error of a RAM or of the flash, and the S32K3 the ALARM state of its FCCU, as a
  device interrupt. The chip layer names each of them as a fault interrupt. The shim core enables
  them at boot, and refuses an image table that gives one to a task. On such an interrupt the shim
  core asks the chip layer for the report, and enters the safe state on an uncorrectable fault with
  no kernel decision (SPH-SHIM-063, SPH-SHIM-064). The RP2350 has no RAM error detection
  (SPH-CHIP-RP2350-027).
- **A double flash error on the STM32U5.** The part raises the non-maskable interrupt. When it is
  taken from a task in thread mode, the architecture layer gives it to the shim core, and the chip
  layer reports the address of the error (SPH-ARCH-V7M-020, SPH-ARCH-V8M-026, SPH-PORT-108). The
  running task continues only when the address is in one of its own regions and outside each image
  and the image table: a record that the task wrote into the flash, and that the task refuses
  because its check value is wrong (SPH-SHIM-081, SPH-AC-092). At each other report, the shim core
  enters the safe state. When the interrupt comes in handler mode or in the idle context, the
  architecture layer branches to the halt, which commands the safe state (SPH-ARCH-V7M-020).

A safety task fault is an observed violation of an invariant of the safety function. The dangerous
case is a system that continues to run after such a fault (SPH-STK-022). Sophron thus gives no
operation that restarts a safety task.

## What the safe state does

When the shim core enters the safe state, it clears the alarm and calls the safe-state operation of
the chip layer. It reads no record of the image table first, so the time to the outputs does not
grow with the table. It masks each interrupt when the operation returns, and resumes no task
afterwards (SPH-SHIM-025). Each later outcome of the kernel is the same: no task, no alarm and all
interrupts masked (SPH-KRN-062).

The safe-state operation depends on the target:

- **STM32H7, release build.** The operation puts each controlled pin in its inactive state. It
  stops each peripheral that the board names for the safe state. It then stops the processor in a
  loop with interrupts disabled (SPH-CHIP-H7-008).
- **STM32H7, debug build.** The operation does the same steps. When the board declaration states
  `debug_safe_state = "bootloader"`, it then resets the processor into the ROM bootloader, and a
  person can load a new image over USB (SPH-CHIP-H7-009). Else it stops the processor as a release
  build does, so that a debug probe can read the halted state (SPH-PORT-071).
- **S32K3.** The operation puts each controlled pin in its inactive state, and then sets
  FCCU_SW_NCF0, so that the FCCU enters its FAULT state and drives EOUT after the alarm timeout
  (SPH-CHIP-S32K3-043). It then sets the secret regions to zero and stops the processor in a loop with
  interrupts disabled (SPH-CHIP-S32K3-009). In the FAULT state the chip puts each pad with MSCR.SMC
  clear at high impedance, the controlled pins too, and the board holds them inactive as at reset
  (SPH-AC-050). After a fault of NCF[0] to NCF[4], the non-maskable interrupt of the FAULT state runs
  the operation again, nested in the first. Each step writes a fixed value, so the second operation
  completes the safe state (SPH-CHIP-S32K3-041).
- **QEMU MPS2 AN500.** The operation disables each interrupt, writes a report through semihosting,
  and stops the emulator with a non-zero exit status (SPH-CHIP-MPS2-002).
- **Host port.** The operation stops all tasks, calls the safe-state function of the system, and
  ends the process with a non-zero status (SPH-HOST-006).

## Secret regions

A task that holds a secret, for example a key, states `secret = true` in the manifest. The build
tool then marks the data region of the task, which holds its stack, `.data` and `.bss`, with the
secret attribute in the image table. No region is secret by default, and a cell cannot be secret.

On each target, the safe-state operation first puts the outputs in their safe state. It then sets
each byte of each secret region to zero (SPH-PORT-100). The operation sets the outputs first, so it
does not delay their safe state when it clears the secret regions. The function `apply_safe_state`
of the shim core gives this order to each chip layer.

The shim core gives the safe-state operation the secret regions that the boot found in the image
table. The safe state
of a panic or of a fault of privileged code, `sophron_halt`, reads them from the image table of the
kernel image. A secret attribute on a region that is not plain writable task memory, for example a
device region, stops the boot.

Known limitation of the STM32H7: task memory is write-back cached (SPH-CHIP-H7-023), and the safe
state cleans no data cache. The zeros of a secret region can therefore stay in the data cache, while
the RAM keeps the earlier bytes until a reset. A physical read of the RAM can then find the secret.

## Controlled pins

A controlled pin is a pin whose level can cause an effect outside the processor, for example a servo
output (SPH-PORT-054). The board declaration states each controlled pin with its port, its pin
number and its inactive state. The inactive state is a level and the pull that holds the level.

These entries are from the declaration of an STM32H7 board:

```toml
safe_state_stops = ["tim1", "fdcan1", "fdcan2"]

[[controlled_pin]]
name = "actuator1"
port = "gpioe"
pin = 9
level = "low"
pull = "down"
```

`safe_state_stops` names the peripherals that the safe-state operation stops, from a list that the
chip layer can stop. A stopped timer generates no pulse. A stopped bus controller sends no command,
so a node on the bus can apply its own command timeout (SPH-CHIP-H7-008).

The RTOS holds no code for one actuator. It puts the pins and peripherals that the board names in
the states that the board names. One chip layer thus serves each board of its chip with no change.

## One inactive state, from reset

Each controlled pin has one inactive state. The reset handler puts each controlled pin in this state
before any other initialisation (SPH-CHIP-H7-002). The safe-state operation puts the pin in the same
state (SPH-CHIP-H7-008).

The pins are inputs after a reset, and a floating input of an actuator can command a movement. Code
that ran before the reset handler, such as the ROM bootloader, can also leave a pin in another
state. The reset handler is the first code that Sophron runs, so it closes that window as early as
possible.

The inactive state does not depend on which task owns the pin. A task or a peripheral that owns the
pin takes it over when it starts (SPH-BLD-031). The build fails in these conditions:

- the chip layer has no such pin, level or pull;
- two entries name one pin;
- the chip layer cannot stop a named peripheral.

## What the integrator supplies

Sophron commands the safe state, but the integrator defines what a safe output is for the system.
The integrator supplies an output path that the safe-state operation puts in the safe state of the
system. The integrator shows that the outputs reach that state with no further software action
(SPH-AC-010).

The integrator also supplies a watchdog that the processor cannot disable (SPH-AC-011). When the
system stops servicing the watchdog, the watchdog puts the outputs in the safe state. A fault that
stops the processor before the safe-state operation runs has no software path to the safe state.
The [faults chapter](faults.md) explains the watchdogs.

On an S32K3, the integrator connects the EOUT pads to an element that puts the outputs in the safe
state with no processor, for example a system basis chip with inputs for the FCCU (SPH-AC-094). EOUT
signals each safe state after the configuration of the FCCU. The external watchdog covers a safe
state before that configuration, for example after a failed check of the image
(SPH-CHIP-S32K3-043). The board holds each controlled pin inactive while the chip holds it at high
impedance, as in the FAULT state of the FCCU (SPH-AC-050).

The guide [Add a board](../guides/add-a-board.md) shows how to declare the controlled
pins of a new board.

## What Sophron does not provide

- **No recovery from the safe state in software.** Recovery is a reset of the processor, which is
  outside Sophron (SPH-STK-022).
- **No safe-state handler in task code.** No task runs after the command. The chip layer applies
  the states that the board declaration names.
- **No per-task safe state.** The safe state is one state of the board, not of a task.
