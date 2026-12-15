<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# The start-up tests

Before the first task runs, Sophron tests the identity of the chip, the RAM, the images in flash, the
hardware safety mechanisms of the chip and the memory protection configuration, and commands the safe
state when a test fails (SPH-STK-054). This page explains what each test does, where it runs in the
boot, and what it does not detect.

## The order of the boot

| Step | Test | Owner | Requirement |
| --- | --- | --- | --- |
| 1 | The memory preparation of the chip | Chip layer | SPH-PORT-095 |
| 2 | The controlled pins inactive, and the clocks | Chip layer | SPH-PORT-059 |
| 3 | The identity of the processor and of the chip | Chip layer | SPH-PORT-099 |
| 4 | March C- over each word of each RAM that the chip layer declares | Chip layer, with the routine of the shim core | SPH-PORT-085, SPH-PORT-086 |
| 5 | The copy of the kernel data, and the processor configuration | Kernel image | — |
| 6 | The CRC-32C of the image table, the kernel image and each task image | Shim core | SPH-SHIM-058 |
| 7 | The region plan, the memory set to zero, and the first context of each task | Shim core | SPH-SHIM-003 to SPH-SHIM-006 |
| 8 | The read-back of the configuration of each hardware safety mechanism, and a fault injection into each mechanism whose means of injection the kernel image can use, in the preparation of the peripherals | Chip layer | SPH-PORT-113, SPH-PORT-114 |
| 9 | The read-back of the memory protection unit, after the first task's regions are programmed | Shim core, with the architecture layer | SPH-SHIM-059 |

Steps 1 to 5 run in the reset handler of the kernel image, on the stack of the vector table. Steps 6
to 9 run in the first trap, when the shim core boots. The shim core sets the writable task memory to
zero before step 8, and the contexts of step 7 come after it. The [image check](image-check.md)
describes step 6.

## The identity of the chip

An image for another chip can program registers that do not exist, or that have another function. The
chip layer reads the identity register of the processor through the processor operation `identity`
of the architecture layer, because a chip layer holds no processor register (SPH-PORT-065). It reads
the identity register of the chip itself. It commands the safe state when the two do not name a chip
variant that it serves (SPH-PORT-058). The check runs before the RAM test, so that an image for
another chip writes no RAM.

| Chip layer | Processor | Chip register | Value that the check accepts |
| --- | --- | --- | --- |
| `qemu-mps2` | CPUID: Cortex-M4 or Cortex-M7 | SCC ID at 0x4002_FFFC | AN386 with a Cortex-M4, AN500 with a Cortex-M7 |
| `qemu-an524` | CPUID: Cortex-M33 | SCC ID at 0x5130_0FFC | AN524 |
| `s32k3` | CPUID: Cortex-M7 | SIUL2_MIDR1 | Letter K, part number 0x166 (S32K358) |
| `rp2350` | CPUID of core 0: Cortex-M33 | SYSINFO_CHIP_ID | Part 0x0004, manufacturer 0x493 |
| `stm32h7x3` | CPUID: Cortex-M7 | DBGMCU_IDC, after the debug clocks of D1 and D3 are set in DBGMCU_CR | DEV_ID 0x450: the STM32H742, H743/753 and H750 line (SPH-CHIP-H7-047) |
| `stm32u5` | CPUID: Cortex-M33 | DBGMCU_IDCODE at 0xE004_4000 | DEV_ID 0x482: the STM32U575 and STM32U585 (SPH-CHIP-U5-022) |
| `stm32l4` | CPUID: Cortex-M4 | DBGMCU_IDCODE at 0xE004_2000 | DEV_ID 0x435: the STM32L43xxx and STM32L44xxx line; zero for the emulated variant (SPH-CHIP-L4-007, SPH-CHIP-L4-008) |

The check ignores the revision fields, so that each revision of a variant runs. On the STM32H7 the
check names the chip line, not the variant: DEV_ID 0x450 is the same for the STM32H742, H743/753 and
H750 (RM0433, section 60.5.8), and the image serves the STM32H743 and the STM32H753. Two boards with the
same chip are the same to this check; the integrator installs an image only on its board
(SPH-AC-055).

QEMU models only the CPUID and the SCC ID register of these machines. The values come from the QEMU
machine models, because the Arm application notes are not in the document set.

The recipe `just demo-qemu` runs the image of `mps2-an386` on two machines that the chip layer does
not serve, and each stops in the safe state before the kernel starts. On `mps2-an385` the identity
check reads an SCC ID of another FPGA image and refuses it. That machine has a Cortex-M3, so the
recipe runs a build of the same kernel for the Cortex-M3 there. On `netduinoplus2`, a Cortex-M4
with no SCC, the read of the identity register faults, and the fault commands the safe state.

## The RAM test

The RAM test is March C-: ten accesses for each word, in six elements. The last write to each word is
zero. It detects each stuck-at fault, each transition fault, each address decoder fault and each
coupling fault between two words. It does not detect a coupling between two bits of one word, a soft
error after the test, or a fault that depends on the data pattern in a word.

| Element | Order | Accesses |
| --- | --- | --- |
| 1 | Up or down | Write 0 |
| 2 | Up | Read 0, write 1 |
| 3 | Up | Read 1, write 0 |
| 4 | Down | Read 0, write 1 |
| 5 | Down | Read 1, write 0 |
| 6 | Up or down | Read 0 |

The routine `march_c_minus` of the shim core holds the elements. A chip layer gives the access of one
word of its RAM, at the width that the RAM needs, through the trait `RamAccess`. A RAM with an ECC
over 64-bit words, for example the SRAM of the S32K3 and the AXI SRAM of the STM32H7, is tested with
64-bit accesses. The first element then writes each 64-bit word before any read, which also
initialises the ECC (SPH-CHIP-S32K3-003).

### Two passes around the reset stack

The reset handler runs on a stack in RAM, so one pass cannot test the words of that stack. The test
runs in two passes:

1. The first pass tests each word outside a window of at least 1024 bytes below the initial stack
   pointer, while the reset handler runs in the window.
2. The processor operation `continue_on_stack` moves the stack pointer to the base of the window,
   in RAM that the first pass tested, and does not return.
3. The second pass tests the window, and the reset continues.

No frame of the reset handler lives across the change of the stack, so the second pass destroys no
value that the code uses. On the QEMU machines the reset handler uses less than 200 bytes of the
window during the first pass.

### What survives a reset

When the RAM test passes, each word of each tested RAM holds zero. No data of the earlier run, for
example a key, is left for a task to read (SPH-PORT-086). The STM32H7 chip layer keeps one word over
a reset: the request word of the safe state of a debug build at the base of the DTCM. The reset
handler reads and clears it before the RAM test (SPH-CHIP-H7-009).

On QEMU, `scripts/check_qemu_ram_clear.py` loads a pattern into each word of the tested RAM before
the processor leaves reset, runs the system, and fails when a word keeps the pattern. The recipe
`just demo-qemu` runs it on each machine.

### The cost

On the QEMU machines, the instructions from the reset handler to the first trap:

| Machine | Tested RAM | Instructions |
| --- | --- | --- |
| `mps2-an386`, `mps2-an500` | 4 MiB of SSRAM2 and SSRAM3 | about 115 million |
| `mps3-an524` | 128 KiB of SRAM | about 2.8 million |

The time on a board is not measured. Before an integrator states a boot time, the integrator
measures it on a bench (SPH-AC-053).

## The read-back of the memory protection unit

A region register that does not take its value removes the isolation of a task without a fault.
After the shim core programs the regions of the first task, it calls the operation
`read_back_regions` of the architecture layer with the same region list. The operation reads each
region register and tells whether it holds the value that `program_regions` writes: each region of
the list in its slot, and each other slot disabled. The shim core commands the safe state on a
difference, before the task runs (SPH-SHIM-059).

| Architecture layer | Registers that the read-back compares |
| --- | --- |
| `armv7m` | MPU_CTRL, and RBAR and RASR of each slot; RBAR reads without its VALID bit |
| `armv8m` | MPU_CTRL, MPU_MAIR0, and RBAR and RLAR of each slot |
| `rv32` | pmpcfg0, pmpcfg1, and pmpaddr of each region that is on, with the covers of the hardwired regions |

The operation keeps no state, so a self-test step can call it later with the regions of the task
that calls it (SPH-SHIM-061).

## The hardware safety mechanisms

A hardware safety mechanism, for example the ECC of a RAM or the comparator of a lockstep pair, gives
diagnostic coverage only while it works. A mechanism with a fault of its own detects nothing, and the
fault stays hidden until a second fault gives a dangerous failure with no report.

Each chip layer states the mechanisms that it enables in the constant `Chip::SAFETY_MECHANISMS`
(SPH-PORT-112). The constant has no default, so a chip layer cannot omit it. For each mechanism it
gives:

- the faults that the mechanism detects;
- the reaction of the chip layer to a report;
- the start-up test, or the reason that the mechanism has none;
- the longest time from the start of the fault interrupt to the safe-state operation of the chip
  layer, which drives the controlled pins first, and the longest time to the fault pin when the chip
  has one (SPH-PORT-115).

A fault interrupt waits for the kernel entry that runs, so the time to the safe state is the stated
time plus the longest kernel entry of the system (SPH-AC-083). The integrator adds the diagnostic test
interval to it, and compares the sum with the process safety time (SPH-AC-054). The safe state of
the shim core reads no record of the image table before it calls the chip layer (SPH-SHIM-025). A
path with a decision that reads the table, such as the double flash error of the STM32U5
(SPH-SHIM-081), takes longer with a larger table, and its chip layer states this.

The recipe `just bench-s32k3` measures the time of the S32K3 chip layer with the cycle counter of
the processor, from a pending FCCU alarm interrupt to the start of the safe-state operation of the
chip layer, and fails when the time exceeds the stated time. No bench measures the time of the STM32H7,
STM32U5 and STM32L4 chip layers, so each states an estimate.

The shim core refuses to boot when a mechanism of the list has an empty text or a time of zero
(SPH-SHIM-083), so the list of a new chip layer cannot omit a fact.

Before the first task runs, the chip layer reads back the configuration of each mechanism, and of
each setting that the chip loads from its own configuration and that a mechanism needs (SPH-PORT-114).
It then injects a fault into each mechanism whose means of injection the kernel image can use, and
confirms the report on its path (SPH-PORT-113). Each test ends with the mechanism in its configured
state and no report pending. At a failure, the chip layer commands the safe state. The chip layer
does not test a mechanism whose means of injection needs code that the kernel image does not have,
and it states the reason. When the kernel image gets that code, the chip layer must add the test
(SPH-PORT-113).

The tests run only at start-up: a test while the tasks run would inject faults into the fault
reaction of the running system. A fault of a mechanism that occurs while the system runs stays
hidden until the next start, so the integrator starts the system again within the interval that the
safety analysis allows (SPH-AC-093).

| Chip layer | Mechanisms | Start-up test |
| --- | --- | --- |
| `s32k3` | The FCCU path, the lockstep comparator, the ECC of the SRAM, of the TCM and of the flash, the end-to-end EDC checks and the XBIC monitors, the monitors of the supplies, the clock monitors CMU_0, CMU_3 and CMU_4 | An injection through the EIM, XBIC EIR, NCFF and DCMRWF1 into each mechanism of the paths of core 0, and a run of each clock monitor outside its thresholds; a read-back of the lockstep mode, the FCCU, the ERM, ENEDC, the FCCU monitoring in DCM_GPR and the MSCR of the EOUT pads; a read of the levels that the FCCU drives on EOUT, of the levels of the EOUT pads and of the BIST results |
| `stm32h7x3` | The RAMECC monitors, the ECC of the flash, the clock security system on HSE | None: the chip has no means of injection. A read-back of the enables of each |
| `stm32u5` | The ECC of the flash | None: the chip has no means of injection, and the ECC is always on |
| `stm32l4` | The ECC of the flash | None: the chip has no means of injection, and the ECC is always on |
| `rp2350`, `qemu-mps2`, `qemu-an524` | None | — |

### The S32K3

The S32K3 chip layer runs its checks in this order:

1. The results of a run of LBIST and MBIST before the image, from STCU2.
2. The lockstep mode, the ERM, and the FCCU monitoring of the TCM, of the supplies and of the software
   notification in DCM_GPR.
3. The selection of the EOUT pads that the board declaration names.
4. The configuration of the FCCU and its fake faults, the injection tests, the enable of the
   end-to-end EDC checks, the interconnect tests and the software notification.
5. The lock of the FCCU and its read-back.
6. The test and the start of the clock monitors.
7. After the preparation of the peripherals of the tasks, the MSCR of each EOUT pad, the levels that
   the FCCU drives on EOUT (STAT.PhysicErrorPin), and the level of each EOUT pad.

A check of steps 1 and 2 that fails does not stop steps 3 to 5. The safe state that follows then
reaches EOUT through the configured FCCU (SPH-CHIP-S32K3-052). Step 7 comes after the last write to a
pad. On the FRDM-A-S32K358 the inputs of the FS26 hold the non-faulty levels, so a pad that drives
nothing reads those levels too. The read-back of MSCR and of PhysicErrorPin finds such a pad
(SPH-CHIP-S32K3-051).

The tests come before the chip layer routes the FCCU interrupt to CM7_0, so no injected fault
interrupts the core. Each test clears the status that it set within the alarm timeout, so EOUT does
not change.

| Mechanism | Injection | Report that the test needs |
| --- | --- | --- |
| Lockstep comparator | EIM_0 channel 16 | FCCU NCF[0] |
| ECC of SRAM0 to SRAM2 | EIM_2 channels 0 to 2, one bit then two bits | One corrected error in the ERM, then the non-correctable flag of the ERM and FCCU NCF[2] |
| ECC of the ITCM, D0TCM and D1TCM of CM7_0 | EIM_0 channels 10 to 12, one bit then two bits | As for the SRAM |
| Gasket monitors of PRAM0, PRAM1, PRAM2 and TCM_PRAM | EIM_2 channels 9, 10, 15 and 11, during a read of core 0 | FCCU NCF[1] |
| XBIC_0, XBIC_1 and XBIC_4 | EIR, for the transfers of core 0 | FCCU NCF[1], then a clear of ESR.VLD of the XBIC, so that ESR and EAR show no injected error |
| Software notification of the safe state | FCCU_SW_NCF0 of DCMRWF1 | FCCU NCF[7] |
| CMU_0, CMU_3 and CMU_4 | A high threshold below the count of the clock, then a low threshold above it | FHH, then FLL |

A read of a word with a double-bit error ends with a bus error. The architecture layer gives the
injected read (SPH-ARCH-V7M-022): the enable of the injection, the read and the disable, with no stack
access between them, and FAULTMASK and CCR.BFHFNMIGN set so that the bus fault is ignored. It then
clears the BusFault status that the ignored fault left. With the faults masked, any other fault of
these accesses locks up the processor, so the operation makes no access at an address that is not a
multiple of 4, and the chip layer stores a pattern only into a test word of its own list.

When a check fails, the chip layer writes its number to the word `SOPHRON_FAILED_CHECK` before the
safe state, if no earlier check failed; the module `checks` of the chip layer gives each number. The recipe `just bench-s32k3`
reads the word.

These mechanisms have no start-up test:

- The end-to-end EDC checks and the XBIC monitors of the paths of the eDMA, the HSE, the GMAC, the
  uSDHC, CM7_1 and CM7_2: an injection raises an alarm only for a transfer of that bus master.
- The go/no-go monitors of the supplies and the overvoltage monitor of the pads: the kernel image
  cannot make a supply unclean or a pad overvoltage. The fake fault tests the path from NCF[4].
- The ECC of the flash. The flash controller has an ECC logic check, an EDC after ECC logic check and
  an address encode logic check, but each needs code that runs from RAM with no other read of the
  flash (S32K3 reference manual, section 21.5.4). The kernel image runs no code from RAM. If a
  kernel image runs code from RAM, the chip layer must add these checks, with a requirement of the
  S32K3 chip layer (SPH-PORT-113).

The chip layer leaves the caches off, so the ECC of the caches detects nothing, and the list of
mechanisms does not state it.

### The reactions of the S32K3

A fault of an FCCU channel raises the alarm interrupt, which commands the safe state. When the
interrupt does not run, the FCCU enters the FAULT state after the alarm timeout. It then drives EOUT
and, for NCF[0] to NCF[4], raises the non-maskable interrupt, which commands the safe state. The safe
state itself sets FCCU_SW_NCF0, so EOUT signals each safe state after the configuration of the FCCU,
also one that a fault of a task commands. A system basis chip on the EOUT pads can then put the
outputs in the safe state with no processor (SPH-AC-094). A safe state of the reset handler, of the
start-up RAM test or of the boot checks of the shim core comes before that configuration. It does not
reach EOUT, and the external watchdog covers it (SPH-CHIP-S32K3-043, SPH-AC-011).

The safe state does not clear the status of a fault. So after a fault of NCF[0] to NCF[4] that the
alarm interrupt reports, the non-maskable interrupt still comes when the alarm timeout ends. The halt
operation then runs the safe-state operation again, nested in the first, which does not resume. Each
step writes a fixed value, so the second operation completes the safe state (SPH-CHIP-S32K3-041).

In the FAULT state, the chip puts each pad with MSCR.SMC clear at high impedance (S32K3 reference
manual, section 4.5.7). The EOUT pads set SMC, so they show the FAULT state; with SMC clear, the pads
of the FRDM-A-S32K358 read the non-faulty levels that the inputs of its FS26 hold. The controlled
pins keep SMC clear: after the alarm timeout of each safe state they float as at reset, and the board
holds them inactive (SPH-AC-050).

CMU_0 raises its interrupt on a frequency of FXOSC outside its thresholds. CMU_3 and CMU_4 raise
nothing, and the self-test step of the clock monitors reads all three. A monitor counts its window in
periods of its reference clock, so no monitor reports a stop of FIRC, the reference of CMU_0 and
CMU_4. The external watchdog covers that fault (SPH-AC-011).

#### Why no clock monitor resets the chip

The only reaction of CMU_3 and CMU_4 to an event is a destructive reset. The S32K3 can change only the
destructive reset of a loss of PLL lock into an interrupt (S32K3 reference manual, section 31.3.3,
Table 189). The chip layer does not use the reset of a monitor, for these reasons:

- The safe state of Sophron commands no reset (SPH-CHIP-S32K3-010). After more than eight functional
  or destructive resets in sequence, the boot ROM does not start the image and enters its recovery
  sequence (sections 32.2 and 32.12). A permanent clock fault gives a reset at each start, and so
  brings the chip to that sequence.
- The FCCU reactions also command no reset (SPH-CHIP-S32K3-024). Each fault then ends in the same safe
  state, with the same evidence: the safe-state word and EOUT.

So CMU_3 and CMU_4 run with no event enabled. The time to find a clock fault is the self-test interval,
which the integrator sets against the process safety time (SPH-AC-054). A clock fault that stops the
processor is a fault for the external watchdog (SPH-AC-011).

The loss of PLL lock keeps its destructive reset. NXP states that a successful operation of the chip
is not guaranteed when a destructive reset event does not reset the chip (section 31.4.2.2).

## Related pages

- [The image check and the boot path](image-check.md)
- [The safe state and controlled pins](safe-state.md)
- [Memory protection](memory-protection.md)
- [Porting to a new chip](../targets/porting.md)
