<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Targets and board families

This page lists the boards that run Sophron, the board families that group them, and the layers
that each board uses. The [support matrix](../support-matrix.md) gives the support level of each
target component.

## Support levels

Each board, layer, driver, device core and demonstration system states a support level from 0 to 3
(SPH-PROC-040). The [support matrix](../support-matrix.md) gives what Helsing commits to do at each
level, and the level of each component.

Some targets are Helsing internal, and this release does not include them.

## Boards

[The support matrix](../support-matrix.md) gives the declaration, the layers and the level of each
board.

| Board | Board declaration | Core | State |
| --- | --- | --- | --- |
| POSIX host (macOS, Linux) | `boards/host/posix.toml` | host | Runs; no spatial isolation |
| QEMU `mps2-an386` | `boards/mps-cmsdk/qemu-an386.toml` | Cortex-M4 | Runs |
| QEMU `mps2-an500` | `boards/mps-cmsdk/qemu-an500.toml` | Cortex-M7 | Runs |
| QEMU `mps3-an524` | `boards/mps3-sse200/qemu-an524.toml` | Cortex-M33, Secure state | Runs |
| ST NUCLEO-H753ZI | `boards/nucleo-h7/nucleo-h753zi.toml` | Cortex-M7 | Ran on its hardware; Ethernet verified on its hardware |
| QEMU `b-l475e-iot01a` | `boards/qemu-l4/qemu-b-l475e-iot01a.toml` | Cortex-M4 with FPU | Not run; the tests of the chip layer check the declaration |
| ST NUCLEO-L433RC-P | `boards/nucleo-l4/nucleo-l433rc-p.toml` | Cortex-M4 with FPU | Each check of the bench recipe passed |
| ST B-U585I-IOT02A | `boards/disco-u5/b-u585i-iot02a.toml` | Cortex-M33 with FPU, Secure state | Each check of the bench recipe passed |
| NXP FRDM-A-S32K358 | `boards/frdm-s32k3/frdm-a-s32k358.toml` | Cortex-M7, CM7_0 lockstep pair | Ran on its hardware; bench recipe verified with the RTT console; Ethernet verified on its hardware |
| Waveshare RP2350-PiZero (RP2350B) | `boards/rp2350-arm/rp2350-pizero.toml` | Cortex-M33, cores 0 and 1, Secure state | Ran on its hardware; each demonstration verified on its hardware |
| Waveshare RP2350-PiZero, RISC-V core 1 | `boards/rp2350-hybrid/rp2350-pizero.toml` | Cortex-M33 core 0, Hazard3 core 1 | The compound USB demonstration verified on its hardware |

The board `test-board` in `boards/test-v7m/` is a check fixture, not a target. It has no chip
layer, and never runs. Its declaration states `fixture = true` and no level, so the support matrix
does not list it. The check image `target-image` is a fixture too.

### The host port

The host port runs each task as a thread of one process. It gives the scheduling, the budgets and
the fault policy, with the same kernel decisions as a target. It gives no spatial isolation: all
tasks share one address space. Its budgets include the jitter of the host operating system, so they
are not evidence for a target.

The system starts at the boot event, after each task thread is ready. On an alarm or an injected
interrupt, the port stops the executing task first and then reads the time. The time that the host
takes to stop a thread is therefore charged to the task of that thread, not to the next task. The
time base stops while the port starts a task thread, so the start of a restarted task is not charged
to the supervisor that restarted it. The tests that run tasks on the host port run one at a time
(SPH-PROC-065), because a host that runs other work stretches each budget.

A stall of the host process is charged to the task that runs, because the time base is the clock of
the host. Other jobs on a host of continuous integration can stall the process for longer than a
short budget. So a test that does not test a budget gives each task a budget, a period budget and a
period as long as the limit of its run.

The host port does not initialise the static variables of a task again when the supervisor restarts
the task. It starts the entry function on a new thread of the same process, and the old thread
executes no more task code (SPH-HOST-005). Each static variable thus keeps the value of the earlier
run. This differs from a target, where the task runtime initialises each static variable at each
start (SPH-TGT-010). The [faults chapter](../kernel/faults.md#restart) states the consequence for
task code.

### The QEMU boards

The QEMU boards run in continuous integration. The recipe `just demo-qemu` runs the same task
executables on `mps2-an386` and on `mps2-an500`. Each of the two boards has its own kernel
executable. The `mps3-an524` board runs its own task executables, because its family has another
instruction set. The safe state of each QEMU board stops the emulator with a non-zero exit status.

### The RP2350-PiZero

The RP2350 has two Cortex-M33 cores and two Hazard3 RISC-V cores. The RP2350 targets have level 1
or 0: they show two kernels and a RISC-V core, and no product uses them. The chip layer runs the
system on Arm core 0 in Secure state. The boot ROM enters the kernel image through an IMAGE_DEF block, which
the chip layer gives in the section `.sophron.boot_block`.

When the manifest gives a task to core 1, Arm core 1 runs a kernel of its own. Before the first task
starts, core 0 does these steps:

1. It starts the tick of TIMER1 and copies the count of TIMER0 into it.
2. It writes the domain of core 1 into ACCESSCTRL: the boot ROM, the flash memory, SRAM4 to SRAM8 and
   TIMER1, with Non-secure access only.
3. It sets FORCE_CORE_NS for core 1, clears GPIO_NSMASK, locks ACCESSCTRL for core 1 and reads each
   register back.
4. It gives core 1 the launch sequence of the boot ROM through the Non-secure mailbox.

In the family `rp2350-hybrid`, core 1 is a Hazard3 RISC-V core with the `rv32` layer. The chip layer
selects the architecture of core 1 at each start, because a reset of core 0 keeps the selection.

When a step fails, the chip layer of core 0 commands the safe state (SPH-CHIP-RP2350-013,
SPH-CHIP-RP2350-014). A task of each core rings the other core through the
Non-secure doorbell of the SIO, on interrupt 28. The safe state of core 0 holds core 1 in reset. The
safe state of core 1 stops core 1 only. Helsing claims no fault detection of the safety core of the
RP2350 and no bound on the interference of core 1, so the RP2350 demonstrates two kernels and is not
a safety target.

TIMER0 counts microseconds in 64 bits from the crystal, and its alarm 0 is the kernel alarm. When
the shim core boots, the chip layer opens each peripheral that a task owns to unprivileged code in
ACCESSCTRL, closes each other peripheral, and locks ACCESSCTRL for core 1 and the DMA. A task that
the memory protection unit lets through thus still reaches only its own peripherals at the bus.

The GPIO bank of the RP2350B has 48 pins. A task owns a window of four control registers, for
example `gpio40_43`, and drives a pin of it with the output override. The board has no serial
adapter: the console task writes into an RTT buffer in its own data region (`hs-sophron-rtt`), and a
debugger reads it over SWD. The safe state writes a word that a debugger reads.
The `rp2350` chip layer claims no DMA isolation.

When a task owns the USB controller, the chip layer runs clk_usb from PLL_USB at 48 MHz, clk_peri from
PLL_USB, and clk_sys from PLL_SYS at 150 MHz. clk_sys shall run at least 10 % faster than clk_usb
(RP2350 datasheet, erratum RP2350-E12). Without the USB controller, each clock runs from the
crystal, except clk_sys, which stays on the ring oscillator.

A reset of the core by a debugger resets neither the clocks nor the PLLs, and can boot through
BOOTSEL, which leaves clk_sys on PLL_USB. The boot code of the chip layer therefore moves clk_sys and
clk_ref to the crystal before it changes a PLL. The bench recipes use a SEGGER J-Link through
`JLinkExe`, which flashes each image and resets the core.

## Board families

A board family groups the boards that run the same task executables. The family fixes the
instruction set, the floating-point ABI, the region rules, the region count of a task, and the task
code and data areas.

| Family | Instruction set | Floating-point ABI | Region rules | Regions for each task | Boards |
| --- | --- | --- | --- | --- | --- |
| `host` | `host` | `native` | none | 0 | `posix` |
| `mps-cmsdk` | `thumbv7em` | `hard` | PMSAv7 | 8 | `qemu-an386`, `qemu-an500` |
| `mps3-sse200` | `thumbv8m` | `soft` | PMSAv8 | 8 | `qemu-an524` |
| `rp2350-arm` | `thumbv8m` | `soft` | PMSAv8 | 8 | `rp2350-pizero` |
| `rp2350-hybrid` | `thumbv8m` core 0, `riscv32imac` core 1 | `soft` | PMSAv8 core 0, NAPOT core 1 | 8 core 0, 5 core 1 | `rp2350-pizero` |
| `nucleo-h7` | `thumbv7em` | `hard` | PMSAv7 | 8 | `nucleo-h753zi` |
| `disco-u5` | `thumbv8m` | `hard` | PMSAv8 | 8 | `b-u585i-iot02a` |
| `frdm-s32k3` | `thumbv7em` | `hard` | PMSAv7 | 8 | `frdm-a-s32k358` |
| `qemu-l4` | `thumbv7em` | `hard` | PMSAv7 | 8 | `qemu-b-l475e-iot01a` |
| `test-v7m` | `thumbv7em` | `hard` | PMSAv7 | 8 | `test-board`, a fixture |

A manifest names one family and its boards. The build tool builds the task executables once for the
family, and one kernel executable for each board.
[Board declarations](../reference/boards.md) gives each key of a declaration.

## Layers

A kernel executable holds the kernel core, the shim core, one architecture layer and one chip layer.
A task executable holds the task runtime and the task.

| Layer | Contents | Crate |
| --- | --- | --- |
| Kernel core | Each kernel decision, as a pure state machine. | `crates/kernel/kernel` |
| Shim core | The decisions of the shim: traps to events, outcomes to operations, the checks of each address. | `crates/kernel/shim-core` |
| Architecture layer | The processor and its memory protection unit: context switch, traps, fault classification, region encoding. | `crates/targets/arch/*`, `crates/host` |
| Chip layer | The time base, the alarm, the safe state, and the clocks and pins of the task peripherals. | `crates/targets/chip/*` |
| Task runtime | The start code of a task executable, and the task interface over the system call instruction. | `crates/kernel/task-rt` |

The kernel core and the shim core are the same on each target. A port to a new chip adds a chip
layer. A port to a new processor architecture also adds an architecture layer.

### Architecture layers

An architecture layer names the instruction set and the floating-point ABI. The build tool refuses a
board whose architecture layer does not agree with its family.

| Architecture layer | Instruction set | Floating-point ABI | Crate |
| --- | --- | --- | --- |
| `armv7m` | `thumbv7m` or `thumbv7em` | soft | none |
| `armv7m-hf` | `thumbv7em` | hard | `crates/targets/arch/armv7m` |
| `armv8m` | `thumbv8m` | soft | `crates/targets/arch/armv8m` |
| `armv8m-hf` | `thumbv8m` | hard | `crates/targets/arch/armv8m` |
| `rv32` | `riscv32imac` | soft | `crates/targets/arch/rv32` |
| `host` | `host` | native | `crates/host` |

A layer without a crate is part of the taxonomy, and gets a crate with its first target. The
`armv7m` crate holds the hard-float variant only, and a build for the soft-float ABI stops with an
error. The `armv8m` crate holds both variants. The floating-point ABI of the Rust target selects the
variant. The recipe `just layer-abi` shows both rules.

The hard-float variant enables the floating-point unit for each task, and saves registers s16 to
s31 of a task that used them. Before it resumes a task that did not use them, it writes zero to each
floating-point register. The soft-float variant leaves the floating-point unit disabled, so a
floating-point instruction of a task is a task fault.

The `armv8m` layer runs in Secure state only. No code enters Non-secure state. The reset entry stops
on a processor without the Security Extension, for example an STM32U5 with TrustZone disabled, and
each interrupt targets Secure state.

A kernel image of the `armv8m` layer can select a cache policy for task code with `take_with`. The
write-through policy lets a cache outside the processor, such as the instruction cache of the
STM32U5, cache the fetches of a task. With `take`, task code is not cached.

Both Arm layers write the Configuration and Control Register (CCR) at boot from the value that
earlier code left (SPH-SHIM-071). The write clears USERSETMPEND, so no task can set an interrupt
pending. It sets STKALIGN and DIV_0_TRP, and keeps each other bit. The `rv32` layer needs no such
write, because user mode cannot set an interrupt pending.

The `rv32` layer runs the kernel in machine mode and each task in user mode. It encodes each region
in NAPOT mode of the physical memory protection unit. On the RP2350 it covers the hardwired regions
of the Hazard3 core with regions of no access, so a task has 5 regions.

### Chip layers

| Chip layer | Crate | Time base and alarm | Safe state |
| --- | --- | --- | --- |
| `qemu-mps2` | `crates/targets/chip/qemu-mps2` | CMSDK dual timer | Semihosting exit |
| `qemu-an524` | `crates/targets/chip/qemu-an524` | SSE-200 dual timer | Semihosting exit |
| `stm32h7x3` | `crates/targets/chip/stm32h7x3` | TIM2 | Controlled pins inactive, declared peripherals stopped |
| `stm32u5` | `crates/targets/chip/stm32u5` | TIM2 | Controlled pins inactive, declared peripherals stopped |
| `stm32l4` | `crates/targets/chip/stm32l4` | TIM2 | Controlled pins inactive, declared peripherals stopped |
| `s32k3` | `crates/targets/chip/s32k3` | STM_0 | Controlled pins inactive |
| `rp2350` | `crates/targets/chip/rp2350` | TIMER0, and TIMER1 for core 1 | Controlled pins inactive, core 1 held in reset |

Before the kernel data is copied, each chip layer runs its start-up tests (SPH-STK-054). The
[start-up tests](../kernel/start-up-tests.md) page gives the identity register and the tested RAM of
each layer. The memory preparation of the `stm32h7x3` layer writes CM7_DTCMCR with the value of a
reset, because a bootloader that starts the image with no reset can leave the DTCM disabled
(SPH-CHIP-H7-049). The layer checks DBGMCU_IDC.DEV_ID 0x450 after it enables the debug clocks
(SPH-CHIP-H7-047), and tests the DTCM and the AXI SRAM. The `s32k3`
layer tests the DTCM and the SRAM; the first element of March C- writes each double word of the SRAM
with a 64-bit store, which initialises its ECC (SPH-CHIP-S32K3-003). The `rp2350` layer tests SRAM0
to SRAM9 from core 0 while core 1 is held in reset, after it opens each bank to core 0 again.

The SRAM of the RP2350 holds no error-correcting code and no parity, so the `rp2350` chip layer gives
no memory error report and no memory error step. Its DMA sniffer computes only the CRC of IEEE 802.3,
so the layer gives no CRC operation, and the shim core computes CRC-32C in software
(SPH-CHIP-RP2350-027).

The `stm32h7x3` chip layer also sets the clocks and the pins of the task peripherals, and asks the
architecture layer to enable the caches after the RAM test (SPH-PORT-065). It derives PLL1 from the HSE oscillator of
the board, a crystal or an external clock (SPH-CHIP-H7-019), and checks the pins that the board
states for each peripheral against the signals of the peripheral (SPH-CHIP-H7-022). Its kernel
takes the architecture layer with write-back task memory, because a load from write-through memory
can return wrong data (ES0392, erratum 2.1.1; SPH-CHIP-H7-023). It isolates only whole GPIO ports.
The build stops when a port of a task holds a pin of a task of a higher band (SPH-BLD-027).

The safe state of the `stm32h7x3` chip layer sets each secret region to zero after the outputs are
inactive (SPH-PORT-100), and does not clean the data cache. Because task memory is write-back
cached, the zeros can stay in the data cache while the RAM keeps the earlier bytes until a reset.
This is a known limitation. The page [The safe state and controlled pins](../kernel/safe-state.md)
describes the secret regions.

The STM32H7 has no bus-level access controller. The `stm32h7x3` chip layer claims no DMA isolation,
so no STM32H7x3 board is a target for a safety function (SPH-CHIP-H7-012).

After the clock setting, the `stm32h7x3` chip layer sets RCC_CR.HSECSSON. A failure of HSE then
switches the processor to HSI and raises the non-maskable interrupt. The layer gives no address for
it, so it goes to the safe state (SPH-CHIP-H7-046, SPH-SHIM-081). The layer gives the CRC operation of the porting contract with the general CRC
unit, set to CRC-32C (SPH-CHIP-H7-045). The CRC unit of the flash interface computes only the
polynomial of IEEE 802.3, so the layer does not use it. When it starts, the chip layer enables the
double-error interrupt of each RAMECC monitor and the ECC interrupts of each flash bank. It names the
flash interrupt (11) and the RAMECC interrupt (152) as its fault interrupts: a double error gives the
safe state, and a single error is counted for a self-test step (SPH-CHIP-H7-043, SPH-CHIP-H7-044).

The `stm32u5` chip layer serves the STM32U575 and the STM32U585 with TrustZone enabled, and reaches
each peripheral through its Secure alias (SPH-CHIP-U5-001, SPH-CHIP-U5-003). Its memory preparation
sets the clock of SRAM1, SRAM2 and SRAM3, because earlier code that starts the image with no reset can
leave one off (SPH-CHIP-U5-002). The reset handler sets the system clock to 160 MHz from PLL1 and
HSI16 at voltage range 1 with the EPOD booster, with the flash prefetch off (SPH-CHIP-U5-006,
SPH-CHIP-U5-012). The layer serves no external oscillator. It then enables the ICACHE, and its kernel
takes the architecture layer with write-through task code, so that the ICACHE caches the fetches of a
task (SPH-CHIP-U5-011). Each wait for a ready flag of the clocks or for the end of an ICACHE
invalidation has a bound, and a flag that does not come within the bound gives the safe state.

Before the first task, the `stm32u5` chip layer makes each block of SRAM1 to SRAM3 Secure, and
unprivileged only in the task data area. It makes each securable peripheral Secure, and unprivileged
only when a task owns it. It then locks each MPCBB super-block, both TZSC, the SAU, VTOR_S and AIRCR
(SPH-CHIP-U5-008 to SPH-CHIP-U5-010). An unprivileged access to a privileged block or peripheral reads
zero with no fault, so a defect in these attributes gives a task wrong data, not a fault. The layer
isolates only whole GPIO ports, and claims no DMA isolation (SPH-CHIP-U5-015, SPH-CHIP-U5-019). A task
can own GPIOB to GPIOI, USART1, I2C2 and the IWDG. USART1 and I2C2 run from HSI16, so their divider
and timing values do not depend on PLL1 (SPH-CHIP-U5-018, SPH-CHIP-U5-026). The layer accepts an I2C2
pin only with an open-drain output. The self-test step of the layer reads and clears the flag
of a corrected flash error. A double error raises the non-maskable interrupt: the layer reads the
address from FLASH_ECCR and the bank layout from FLASH_OPTR, clears the flags, and invalidates the
ICACHE (SPH-CHIP-U5-024, SPH-PORT-108). The
layer gives the CRC operation with the CRC unit, set to CRC-32C (SPH-CHIP-U5-025). The safe state halts
in each build, so that the on-board debug probe reads it (SPH-CHIP-U5-020).

The `stm32l4` chip layer is a QM crate. It serves the STM32L431, the STM32L433 and the emulated
machine QEMU `b-l475e-iot01a`, and the kernel image of a board selects the variant: the chip or the
emulated machine (SPH-CHIP-L4-001). It starts
from each state that earlier code, such as a bootloader, can leave: it resets TIM2 and each task
peripheral, and sets the clocks whether SYSCLK comes from the MSI, the HSI16 or the PLL
(SPH-CHIP-L4-006). Its memory preparation makes one dummy access to each 16 KB SRAM instance, the
workaround of ES0318 erratum 2.2.14: a read of each SRAM1 instance, and a write of the SRAM2
instance, so that SRAM2 with its parity check on raises no parity error (SPH-CHIP-L4-002). The reset handler sets SYSCLK to 80 MHz from the PLL on a
24 MHz crystal (SPH-CHIP-L4-009, SPH-CHIP-L4-010), or on the HSI16 for a board that states no
oscillator (SPH-CHIP-L4-036). The layer refuses each other oscillator at build time. It turns the
flash prefetch on with the wait states, so that the processor cannot execute an unreachable
instruction after a wake-up from WFI while a debugger is attached (ES0318, erratum 2.2.16;
SPH-CHIP-L4-037). The HSI16
drifts by up to 2 % over temperature, so a board that carries CAN states its crystal. The
first 256 bytes of SRAM1 hold the bootloader records: the RAM test does not write them, and one task
can own them (SPH-CHIP-L4-003, SPH-CHIP-L4-004).

A task can own GPIOA to GPIOC and GPIOH, USART1, USART2, DMA1, I2C1, CAN1, the IWDG and the ADC. The RTC and
the flash interface go to a safety task only, because each holds a control of the whole chip
(SPH-CHIP-L4-032, SPH-CHIP-L4-033). A task can read the factory data of system memory, which holds
VREFINT_CAL, and cannot write it (SPH-CHIP-L4-034). The board states an analog pin of the ADC with
the function 0 (SPH-CHIP-L4-026). The layer gives the report of a double flash error to the shim
core (SPH-CHIP-L4-035, SPH-PORT-108), isolates only whole GPIO ports, and claims no DMA isolation
(SPH-CHIP-L4-029, SPH-CHIP-L4-027). The emulated variant accepts the DBGMCU_IDCODE of zero that QEMU
reads, gives no device ID, and skips the read-back of the wait states and the wait for HSERDY, which
QEMU does not model (SPH-CHIP-L4-008, SPH-CHIP-L4-009, SPH-CHIP-L4-012, SPH-CHIP-L4-020).

The `stm32l4` chip layer has level 1: it ran on the NUCLEO-L433RC-P, and the full check builds it
and runs its host tests, which also check the declarations of the QEMU board and of the
NUCLEO-L433RC-P. `just bench-nucleo-l433rc-p <serial> [seconds] [host]` runs the layer on the
NUCLEO-L433RC-P (see [the demonstrations](../demos/demos.md)).

`just bench-b-u585i-iot02a <serial> [seconds] [host]` runs the bench checks of the B-U585I-IOT02A.
The checks run on the machine that holds the STLINK-V3E. That machine needs `probe-rs`, `python3`
and `uv`, and no Rust toolchain and no `gdb`. The recipe reads each Secure register through the
`probe-rs` gdb server, because `probe-rs read` gives zero for a Secure peripheral while the
processor runs.

The `s32k3` chip layer runs the system on the CM7_0 lockstep pair of the S32K358. It sets the XRDC
domain of each DMA master, so that a master reaches only its DMA buffers (SPH-PORT-076). The
Ethernet MAC and the SD host controller share one XRDC domain (SPH-CHIP-S32K3-011). The family
`frdm-s32k3` names them as one `[[dma_domain]]`, so one task owns both (SPH-BLD-056). The
FRDM-A-S32K358 has level 2. `just bench-s32k3` reads the console, the memory protection unit, the
fault status, the controlled pins, the safe-state word and STM_0 through the on-board PEmicro probe,
with no other instrument. The console task writes into an RTT buffer in its own data region, as on
the RP2350, so the bench needs no serial port.

Before the first task, the `s32k3` chip layer configures the FCCU. NCF[0] to NCF[3] (the lockstep
pair, the interconnect, the ECC of the RAM and the caches, and the flash) enter the ALARM state with
its interrupt and then the FAULT state with the EOUT signal. No channel resets the chip, because the
safe state commands no reset (SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-010). NXP recommends a functional
reset for these channels, and states that a weaker reaction "is not guaranteed". The layer then
injects a fake fault on each channel with NCFF, waits for the ALARM state, clears it, and sets
PERMNT_LOCK (SPH-CHIP-S32K3-026, SPH-CHIP-S32K3-027). A step that fails gives the safe state. The
layer then enables ERM_0 and ERM_1 for the memories of CM7_0 and the shared memories, after it
clears the flags of the RAM initialisation. Its fault interrupts are the ERM non-correctable
interrupt (37) and the FCCU ALARM interrupt (189), each routed to CM7_0 and locked; each gives the
safe state (SPH-CHIP-S32K3-025). The layer gives the CRC operation with the CRC module, set to
CRC-32C (SPH-CHIP-S32K3-029). LBIST and MBIST are not available: the NXP sequences are not in the
document set (SPH-CHIP-S32K3-028).

A task can own the GMAC as `eth`. The chip layer selects RMII in `DCM_GPR.DCMRWF1`, enables REQ33 of
partition 2, gives the RMII pins their functions, and switches MC_CGM mux 7 and mux 8 to the 50 MHz
clock on PTC19 with the divider of the link of the board (SPH-CHIP-S32K3-016 to
SPH-CHIP-S32K3-022). A mux whose switch fails stays on FIRC, and the start continues: the network task
then reports the missing clock, and the safety tasks run. The chip layer exports `AIPS_PLAT_HZ`, the
bus clock of the GMAC.

The DTCM holds an error-correcting code that no reset initialises, and the stack of the reset
handler is in it. The memory preparation of the chip layer writes each word of the DTCM with a
32-bit write before the first stack use (SPH-CHIP-S32K3-023). The ITCM of CM7_0 holds no code or
data of the image, but the Cortex-M7 reads a TCM speculatively, and an uncorrectable error of the
ITCM commands the safe state. The memory preparation therefore also writes each doubleword of the
ITCM with a 64-bit store of two registers (SPH-CHIP-S32K3-030). The system therefore starts after a
power-on reset, after the reset switch and after a reset by the PEmicro server.

The PEmicro server programs the whole image when it is started with `-flashobjectfile=<file>`
and `-programmingtype=0`. A `load` through its gdb connection leaves some ranges of the image
unwritten. A connection with a reset runs the reset script of the server, which writes the SRAM, so
a recipe reads the system in the session that started it. A connection with `-attachonly` does not
reset the chip and runs no script, so it reads a running system. The server reads no memory while
the core runs. The chip layer can have no higher level than the `armv7m` layer.
