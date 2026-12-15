<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Porting to a new chip

This guide tells you how to port Sophron to a new chip. Most ports add a chip layer only. A port to a
new processor architecture also adds an architecture layer. The kernel core and the shim core do not
change in either case.

Each layer is a Safety crate. Write its requirements before you write its code:

- An architecture layer refines each rule of the architecture layer contract (`SPH-SHIM`, in
  `docs/requirements/81-shim-core.sdoc`). Write the refinements in
  `docs/requirements/targets/` with the prefix `SPH-ARCH-<architecture>`.
- A chip layer refines each rule of the chip layer contract (`SPH-PORT`, in
  `docs/requirements/40-portability.sdoc`). Write the refinements in `docs/requirements/targets/`
  with the prefix `SPH-CHIP-<chip>`.
- For a board, write the facts of its wiring in `docs/requirements/boards/` with the prefix
  `BOARD-<board>`.

Each refinement has a `Parent` relation to the contract rule that it refines. A code marker names
the refinement and the contract rule.

## Decide which layers the port needs

Use this table to find the work:

| The new chip has | Add |
| --- | --- |
| A board that a chip layer serves | A board declaration only. Follow [Add a board](../guides/add-a-board.md). |
| A core of an architecture layer that has a crate, but other peripherals | A chip layer, a board family or a board, and a kernel binary. |
| A core of an architecture layer that has no crate | An architecture layer crate, then a chip layer. |
| A core of an architecture that has no layer | An architecture layer with a new name, then a chip layer. |

The architecture layers with a crate are `armv7m-hf` (`crates/targets/arch/armv7m`), `armv8m` and
`armv8m-hf` (`crates/targets/arch/armv8m`), `rv32` (`crates/targets/arch/rv32`) and `host`
(`crates/host`). The layer `armv7m` is a name with no crate.

A new layer, chip layer, board, driver or demonstration starts at support level 0. Give it level 1
when it ran on its hardware on a recorded date, and level 2 when the full check builds and tests it
and a release runs it on its hardware. A board states the level as `support` in its declaration. A
crate states it as `support` in `[package.metadata.helsing]`:

```toml
[package.metadata.helsing]
layer = "chip"
profile = "safety"
support = 1
```

`just support-levels` refuses a component with no level, and a level above the level of a part that
the component runs on. Run `just support-matrix` to write the new level into
[the support matrix](../support-matrix.md). The full check excludes a crate of level 0. A failure of
a crate of level 1, 2 or 3 fails the full check, and names the crate (SPH-PROC-042).

## Add a chip layer

A chip layer gives the time base, the alarm and the safe state to the shim core. It also prepares
the peripherals of the tasks. Use `crates/targets/chip/qemu-mps2` as the example of a small chip layer. Use
`crates/targets/chip/stm32h7x3` as the example of a chip with clocks, pins and controlled pins.

### Make the crate

1. Make the directory `crates/targets/chip/<platform>`.
2. Write its `Cargo.toml`. Give the package the name `hs-sophron-chip-<platform>`.
3. In `[package.metadata.helsing]`, state these keys:

   ```toml
   [package.metadata.helsing]
   layer = "chip"
   profile = "safety"
   arithmetic = "total"
   unsafe_budget = 1
   ```

   Set `unsafe_budget` to the number of `unsafe` sites in the crate. Each site needs a `// SAFETY:`
   comment. The one site of a chip layer is its declaration of the register areas.

4. Make the crate depend on `hs-sophron-shim-core`, `hs-sophron-task` and `hs-sophron-register`, and
   nothing else.
5. Put the register access in a module that builds for the target only, behind
   `#[cfg(target_os = "none")]`. Put the arithmetic in modules that the host tests reach.

### Declare the registers

A chip layer accesses each peripheral register through `hs_sophron_register::Register`. It holds no
volatile access and no other `unsafe` code for registers (SPH-PORT-098).

1. Declare the address areas that hold the registers of the chip, from its memory map. Name only
   areas that hold registers, never RAM that Rust or a task uses:

   ```rust,ignore
   struct Areas;

   // SAFETY: each area holds registers only (RM0433, table 8), and no Rust allocation.
   #[allow(unsafe_code)]
   unsafe impl RegisterAreas for Areas {
       const AREAS: &'static [Range<usize>] = &[0x4000_0000..0x6000_0000];
   }
   ```

2. Declare each register as a constant. The build stops when the address is not aligned to the
   width, or is outside each area (SPH-PORT-096):

   ```rust,ignore
   const RCC_AHB4ENR: Register<u32> = Register::new::<Areas, RCC, 0x0E0>();
   ```

3. Select a register at run time only from a constant table, for example the registers of each GPIO
   port. An index outside the table gives no register:

   ```rust,ignore
   static PORTS: [Port; 11] = [port::<GPIOA>(), port::<GPIOB>(), /* to GPIOK */];
   if let Some(port) = PORTS.get(index) {
       port.moder.modify(mask, bits);
   }
   ```

The workspace builds `hs-sophron-register` without debug assertions, so that no access holds a check
that can call the panic handler (SPH-PORT-097). The crate does not build when a workspace leaves that
setting out, and `just register-guard` shows that. `scripts/check-register-access.sh` checks each
linked kernel image: each access function calls no other code. Add the kernel of a new chip to the
image script of its demonstration system, in each profile that the script builds.

### Implement the `Chip` trait

Implement the trait `hs_sophron_shim_core::Chip` on the chip type. The trait holds no decision. Each
method does one hardware operation:

| Method | Operation |
| --- | --- |
| `alarm_irq` | Give the interrupt of the alarm. The shim core asks the architecture layer to enable it, so the chip layer writes no register of the interrupt controller (SPH-SHIM-046). |
| `prepare_peripherals` | Prepare the peripherals of the tasks: their resets, clocks, pins and bus permission. The shim core calls it once at boot with each region record of the image table (SPH-PORT-063). |
| `now_us` | Read the monotonic time in microseconds. |
| `device_id` | Read the unique ID that the chip manufacturer programs, or give `None` when the chip holds no unique ID that the processor can read. Never give a constant or a part number. The shim core calls it once at boot, before `prepare_peripherals` (SPH-PORT-077, SPH-PORT-078, SPH-SHIM-050). |
| `set_alarm` | Set the one-shot alarm to a time, or clear it. The kernel is tickless, so this alarm is its only timer interrupt. |
| `enter_safe_state` | Make each controlled pin inactive, stop each declared peripheral, set each byte of each secret region that the shim core gives to zero, and stop the processor. Give the steps to `apply_safe_state` of the shim core, which keeps the outputs first (SPH-PORT-100). |
| `acknowledge` | Clear the pending state of an interrupt in a shared controller, on a trap and at a restart of its owner (SPH-SHIM-055). A chip with no shared controller does nothing. |
| `reset_peripherals` | Reset each peripheral of a restarted QM task, and set its clock and pins again. A chip with no per-peripheral reset does nothing. |
| `SELF_TEST_STEPS` | The steps of the self-test list of the chip layer. The section below gives the rules (SPH-PORT-091). |
| `run_chip_step` | Run step `n` of the kind `StepKind::Chip(n)`, and give true when it found no fault. A chip layer with no such step keeps the default. |
| `SAFETY_MECHANISMS` | Each hardware safety mechanism that the chip layer enables, with its faults, its reaction, its start-up test or the reason for none, and the times to the safe state and to a fault pin. The constant has no default. Before the first task, the chip layer reads back the configuration of each mechanism and injects a fault into each one whose means of injection the kernel image can use, in `prepare_peripherals` (SPH-PORT-112 to SPH-PORT-115). [The start-up tests](../kernel/start-up-tests.md) gives the rules. |
| `TASK_PERIPHERAL_AREAS` | The register block of each peripheral that a task may own, from the reference manual of the chip. No area holds a register that only the chip layer writes. The shim core refuses at boot a device region of a task outside each area. The default is empty, so each device region is refused (SPH-SHIM-072). |
| `SAFETY_TASK_AREAS` | The register blocks that a safety task only may own: each holds a control with an effect outside its peripheral, which the chip layer writes before the first task runs and at no later time. The shim core refuses at boot a device region of another task that shares a byte with one of them, whatever other area holds the region. The default is empty (SPH-PORT-105, SPH-SHIM-072). |
| `READ_ONLY_AREAS` | The areas that hold only values that the chip manufacturer programs, such as calibration values. The shim core refuses at boot a device region with write access that shares a byte with one of them, whatever other area holds the region. The default is empty (SPH-PORT-107, SPH-SHIM-072). |
| `FAULT_IRQS` | The interrupts that report an uncorrectable memory error or a fault of a fault collection unit. The shim core enables them at boot and refuses a table that names one (SPH-SHIM-063). |
| `fault_report` | Read and clear the report of a fault interrupt, and give true for an uncorrectable fault, which commands the safe state; count a corrected error and give false (SPH-SHIM-064). |
| `crc32c_of` | Compute the CRC-32C of SPH-BLD-049 over a range of the flash with the CRC unit of the chip, or give `None`. The section below gives the rules (SPH-PORT-101). |

A chip layer writes no processor register: not the vector table, the stack limits, the interrupt
mask or the interrupt controller. The architecture layer sets each of them, and does not depend on
what a boot ROM left (SPH-SHIM-045). A chip layer also executes no processor instruction outside its memory preparation, so that one
chip layer serves each architecture of its chip (SPH-PORT-065). The memory preparation may also
write the TCM control registers of a Cortex-M7, because whether the stack is in a TCM depends on the
chip. The repository test `no_chip_layer_holds_a_processor_register_or_instruction` refuses a chip
layer that does otherwise. It permits assembly only in `prepare.rs`, and the TCM control addresses
only in `prepare.rs` and `tcm.rs`.

### State the self-test steps

A chip layer states its self-test steps in a module `selftest.rs`, and gives them to the `Chip`
implementation as `SELF_TEST_STEPS` (SPH-PORT-091). The page [Processor self-tests](../kernel/self-test.md)
describes the call and the list.

1. State the image CRC step, which the shim core runs. Choose the part size `CRC_PART_BYTES`, a
   multiple of 64 bytes, so that one part fits in the budget of the task that makes the calls.
2. State the bound of one part, `CRC_PART_BOUND_US`, from the processor clock and the flash of the
   chip. Write the basis of the bound in its comment.
3. Add a step of the kind `StepKind::Chip(n)` for each test that the chip layer runs, for example a
   count of corrected memory errors, and run it in `run_chip_step`.
4. Give each step its part, its technique and the table of IEC 61508-2 Annex A of the technique.
5. Add a host test that calls `chip_steps_are_valid` on the list and checks each step.

The shim core refuses to boot with a list that breaks a rule. An architecture layer states its own
steps in `Arch::SELF_TEST_STEPS`. A layer with a memory protection unit states the read-back step
`StepKind::MpuReadBack`, which the shim core runs with `Arch::read_back_regions` (SPH-SHIM-061). A
step of the kind `StepKind::Arch(n)` runs in `Arch::run_arch_step` with the regions of the caller.

### Give the CRC operation

A chip whose CRC unit takes a programmable polynomial can compute CRC-32C. The chip layer then gives
`crc32c_of(start, length) -> Option<u32>`, and the boot image check uses it for the kernel image and
each task image (SPH-PORT-101). A unit with the fixed polynomial of IEEE 802.3 does not serve. A
chip layer with no such unit keeps the default, which gives `None`, and the shim core computes the
CRC in software.

1. Give `None` for a range that is empty or not in the flash, so that each read of the operation is
   a read of the flash.
2. Set the unit for each range: the polynomial 0x1EDC6F41, a size of 32 bits, the initial value
   0xFFFFFFFF, a reflected input and a reflected output. Apply the final XOR with 0xFFFFFFFF in
   software when the unit has none.
3. Write the bytes in their order in memory. A word write reads an aligned word, and a byte write
   takes the bytes before the first word boundary and after the last one.
4. Put the value and the write order in pure functions. Add a host test that runs the writes on a
   model of the unit, and compares the result with `hs_sophron_table::crc32c` for each start
   alignment and many lengths.

The CRC unit is a shared peripheral. The shim core uses it only at boot, before the first task, and
no task owns it. The image CRC step keeps the software CRC, because it carries the CRC state from
one call to the next.

### Use the processor operations

A chip layer that needs the processor at reset or in its safe state takes a type parameter
`P: hs_sophron_shim_core::Processor`. The kernel image gives the processor type of its architecture
layer, for example `ArmV7mProcessor` (SPH-SHIM-047):

| Operation | Use |
| --- | --- |
| `use_kernel_vectors` | Point the vector table at the kernel, before a step that can fault, for example the clock setting. |
| `enable_caches` | Invalidate and enable each disabled cache of the processor. A processor with no cache does nothing. |
| `reset_system` | Reset the processor and the system, for example to start a ROM bootloader after the reset. |
| `start_code` | Start other code, for example a ROM bootloader, with its stack pointer and its entry. |
| `continue_on_stack` | Continue at a function on another stack, with no return. The start-up RAM test uses it to test the RAM of the reset stack (SPH-PORT-085). |
| `identity` | Read the identity register of the processor: CPUID on Arm, marchid on RISC-V (SPH-PORT-099). |
| `semihost` | Make a semihosting call. An emulator or an attached debugger, such as a J-Link, serves it. |

```rust,ignore
pub fn reset<P: Processor>(controlled: &[ControlledPin]) {
    pins_inactive(controlled);
    P::use_kernel_vectors();
    configure_clocks();
}
```

The kernel image calls `reset::<ArmV7mProcessor>(...)`, and names the chip type as
`Stm32h7x3<ArmV7mProcessor>`. The chip layer does not depend on the architecture layer.

### Give the start-up tests

Before the reset handler copies the kernel data, the chip layer checks the identity of the chip and
tests its RAM (SPH-PORT-099, SPH-PORT-085). [The start-up tests](../kernel/start-up-tests.md) explains
both. Give them in a function `start_up<P: Processor, K: AfterRamTest>(stack_top: u32) -> !`:

1. Read the identity register of the chip, and call `K::failed()` when it and `P::identity()` do not
   name a variant of the chip layer. Write the decision as a pure function with a host test.
2. Declare each RAM that holds the kernel data, the reset stack or the task data as a `Ram`
   constant, with a host test against the board declaration.
3. Implement `RamPlan` with `test_rams` for each group of RAMs of one access width, and `RamAccess`
   for each width. Use the width of the ECC word of the RAM.
4. Call `start_up_ram_test::<P, YourRam, K>(stack_top)`.

A step that must follow the RAM test, for example the cache enable of the STM32H7, goes into a type
that implements `AfterRamTest` and then calls `K`. State each word that the chip layer keeps over a
reset (SPH-PORT-086). The kernel image gives `K`: its `tested` copies the kernel data and starts the
kernel, and its `failed` commands the safe state.

### Give the constant functions of the build

The kernel build evaluates the board declaration against the chip layer in constants. A board
declaration that the chip layer does not support stops the build. The chip layer gives these items
at its crate root:

| Item | Purpose |
| --- | --- |
| `TaskPeripheral` and `task_peripheral(name)` | The description of each peripheral that a task can own, with its clock. `None` for an unsupported name. |
| `BoardPin`, `board_pin(port, pin, function, output)` and `with_pins(peripheral, pins)` | A pin of a peripheral that the board states, and the peripheral with the pins of the board. `None` for a pin that the chip does not have, or pins that do not carry the signals of the peripheral (SPH-BLD-037). |
| `with_vbus_detect`, `with_card_detect` | The peripheral with the VBUS sensing or the card detect switch of the board. `None` when the chip cannot give it. |
| `InterruptLine` and `interrupt_line(...)` | The setting of a line of a shared interrupt controller. `None` for an unsupported line. |
| `CHIP_NAME` | The name of the chip layer, as a board declaration names it. The kernel build stops when the board names another chip layer than the binary links (SPH-BLD-034). |
| `pin_count(port)` | The number of pins of a GPIO port or bank, or 0 for a name that is not one. The kernel build checks each pin of the manifest against it (SPH-BLD-033). |
| `is_peripheral_pin(...)` | Whether a pin is a pin of a task peripheral. The build stops when a chip select or an interrupt line uses one. |
| `ControlledPin` and `controlled_pin(port, pin, level, pull)` | A controlled pin of the board. `None` for an unsupported port, pin, level or pull. |
| `Oscillator` and `oscillator(frequency_hz, mode)` | The external oscillator of the board. `None` for a frequency or a mode that the chip layer does not serve (SPH-BLD-041). |
| `STARTS_ROM_BOOTLOADER` | True when the chip layer can end the safe state of a debug build in the ROM bootloader. The kernel build reads it only for a board that states `debug_safe_state = "bootloader"` (SPH-BLD-038). |
| `Stop` and `safe_state_stop(name)` | A peripheral that the safe state stops. `None` for a peripheral that the chip layer cannot stop. |
| `ISOLATES_EACH_PIN` and `port_pins(...)` | Whether the chip layer isolates each pin of a GPIO port, and the pins of a port that the peripherals use, as a mask of 64 bits. |

Each chip layer also gives `sophron_prepare_memory`, for each architecture of its cores
(SPH-PORT-095). The reset entry of the architecture layer calls it before the first use of a stack,
and then calls the reset handler of the kernel image. On ARMv7-M and ARMv8-M the reset entry first
sets PRIMASK, so that an interrupt that earlier code left enabled cannot push onto the stack of the
RAM test. It then loads the main stack pointer from the vector table and selects the main stack, and
on ARMv8-M clears the main stack limit first (SPH-ARCH-V7M-019, SPH-ARCH-V8M-023). The chip layer
of a chip whose memory needs a write before its first narrow write, for example RAM with an
error-correcting code, writes that memory here. The chip layer of a chip whose stack is in a TCM
enables the TCM here, because earlier code that starts the image with no reset can leave it disabled
(SPH-CHIP-H7-049). The chip layers of other chips give a function that only returns. The function
uses no stack, reads no RAM and changes no register that the architecture saves for the caller. It
is the one part of a chip layer that holds assembly of one architecture (SPH-PORT-065).
`scripts/check-reset-entry.sh` checks the reset path of a linked kernel image.

The chip layer of a chip whose boot ROM needs a block of its own format in the first bytes of flash
gives the block in the section `.sophron.boot_block`. The kernel linker script places the section
directly after the image metadata record. The board declaration states `boot_area`, and the link
fails when the block ends past it (SPH-BLD-032).

Each function is a `const fn`. A failed lookup in a constant stops the build with a message that
names the board entry.

### Support controlled pins

A controlled pin is a pin whose level can cause an effect outside the processor, for example a servo
output or an arming output. The board declaration states each controlled pin with its port, its pin
number, its inactive level and the pull that holds the level (SPH-PORT-054). The board declaration
also names each peripheral that the safe state stops.

The chip layer of a board with controlled pins must do these steps:

1. Give `controlled_pin` for each port, level and pull that the chip has.
2. Give `safe_state_stop` for each peripheral that the chip layer can stop, for example an output
   timer or a CAN controller.
3. Make each controlled pin inactive in the reset handler, before any other initialisation. Write
   the order of the reset steps as a function over a trait of steps, outside the target module, as
   `reset_sequence` of the `stm32h7x3` and `s32k3` layers does. A host test then records the order
   with a recording implementation of the trait.
4. In `enter_safe_state`, make each controlled pin inactive, stop each declared peripheral, then stop
   the processor with interrupts disabled.

The build tool gives the kernel build the controlled pins and the stops of the board. The build
stops when the chip layer does not support a pin, a level, a pull or a stop. It also stops when two
entries name one pin (SPH-BLD-031). The chip layer of a chip with no such pin, as an emulated
machine, gives `None` from each function. A board of that chip then cannot declare a controlled pin.

### State the pin isolation

Set `ISOLATES_EACH_PIN` to tell the build how the memory protection unit covers a GPIO port
(SPH-BLD-027):

- `true` when a task can change only its own pins. The chip layer of a chip whose tasks own no GPIO
  port also gives `true`.
- `false` when the memory protection unit gives a task all the pin registers of a port. The STM32H7
  chip layer gives `false`.

With `false`, the kernel build can stop. It stops when the manifest gives a port to a task, and the
port holds a pin of a task of a higher band. The message names the port. A safety task can own a
port that holds the pins of a QM peripheral, because a QM task can depend on a safety task. A QM
task cannot own a port that holds a pin of a safety task.

### Register the crate

1. Add the crate to `safety_crates`, `measured_crates` and `coverage_packages` in the `justfile`.
2. Add the crate to the `cross` recipe, for the Rust target of the chip.
3. Add the crate to `kani_crates` when it holds Kani harnesses.

## Add the kernel binary

Each system package holds one kernel binary for each board. A kernel binary names its chip layer as
`chip`, and includes the kernel code that each board of the package shares.
[Add a board](../guides/add-a-board.md) gives the steps. The kernel binary includes the board file
`board_<board>.rs` of the build output. The build fails when a board has no kernel binary, or when
the binary links another chip layer than the board declares (SPH-BLD-034).

Seal the kernel executable after the link with `scripts/seal-images.sh`, before the image runs. At
boot, the shim core commands the safe state for an image that the build did not seal (SPH-SHIM-058).
The page [The image check and the boot path](../kernel/image-check.md) explains the step.

The kernel code defines two functions that the architecture layer calls:

- `sophron_trap` handles one trap through the shim core.
- `sophron_halt` commands the safe state, and does not return.

The kernel code holds the state of the shim core in a static, from `CoreState::INITIAL`. At the
first trap, the kernel code gives `ShimCore::boot` a reference to the state, with
`SOPHRON_BOOT_AREAS` of the board file (the task memory areas of the family and of the board).
`ShimCore::boot` fills the state in place. The kernel code keeps the shim core that `boot` gives,
for each later trap. The boot then puts no copy of the state on the kernel stack (SPH-SHIM-082,
SPH-KRN-089), and the kernel stack needs only a few kilobytes.

## Add an architecture layer

An architecture layer holds the processor and its memory protection unit. Use `crates/targets/arch/armv8m`
as the example. Its file `src/target.rs` holds the register access and the exception entries. The
other files hold pure functions that the host tests and the Kani harnesses reach.

### Name the layer

The build tool holds a table of the architecture layers: the name of each layer, and the instruction
set and the floating-point ABI that it agrees with. To add a name:

1. Add a requirement for the name to `docs/requirements/40-portability.sdoc` (SPH-PORT-025).
2. Add the name to `ARCHITECTURE_LAYERS` in `crates/tools/build/src/validate.rs`.
3. Add the instruction set, the floating-point ABI and the region rules to `FAMILY_KINDS` in the same
   file.

A layer that takes a name from the existing table, such as `armv7m`, needs only the crate.

### Select the floating-point variant

The floating-point ABI of the target selects the variant of a crate (SPH-ARCH-ARM-001). A crate that
holds one variant stops a build for the other ABI with a `compile_error!`:

```rust
#[cfg(all(target_os = "none", not(target_abi = "eabihf")))]
compile_error!(
    "the ARMv7-M layer holds the hard-float variant only: build for thumbv7em-none-eabihf"
);
```

A crate that holds both variants selects each difference with `#[cfg(target_abi = "eabihf")]`: the
saved context, the coprocessor access and the trap entry. The `armv8m` crate does this. Its host
tests reach the values of both variants.

Add a line for the new crate to `scripts/check-layer-abi.sh`. The recipe `just layer-abi` then shows
that the crate refuses an ABI that it does not hold, or builds for each ABI that it holds.

### Implement the `Arch` trait

Implement the trait `hs_sophron_shim_core::Arch`. The trait holds no decision:

| Method | Operation |
| --- | --- |
| `region_slots` | Give the number of regions of the memory protection unit. |
| `accepts_region_rules`, `can_program` | Tell whether the unit obeys the region rules of the image table, and can hold a region record as one region. |
| `program_regions` | Program the regions of one task, and disable each other slot. |
| `read_back_regions` | Read each region register, and tell whether it holds what `program_regions` writes for the same regions. The shim core calls it after the regions of the first task (SPH-SHIM-059). Write the comparison as a pure function with a host test and a proof. |
| `call_words`, `write_result` | Read the system call words from the saved context of a task, and write the result words into it. |
| `frame_bytes`, `reset_context` | Give the size of the first frame, and set a task to start at its entry with an empty stack. |
| `select` | Select the task that the processor resumes, or none to wait for an interrupt. |
| `set_irq` | Enable or disable an interrupt. |
| `clear_pending` | Clear the pending state of one interrupt in the interrupt controller of the processor. A controller that latches no interrupt does nothing (SPH-SHIM-056). |
| `copy`, `zero` | Copy the bytes of a request or a reply, and set a region to zero. The shim core checked each range. |
| `read_bytes` | Read the bytes of an address range of the kernel image or of a task code region, for the image check at boot (SPH-SHIM-058). |

Also give a type that implements `hs_sophron_shim_core::Processor`, with the processor operations
that a chip layer uses (SPH-SHIM-047). Refer to [Use the processor operations](#use-the-processor-operations).

### Obey the target rules

The layer must obey the architecture layer contract (`SPH-SHIM-029` to `SPH-SHIM-041`). In short:

- Each task executes unprivileged. The kernel and the shim execute privileged.
- One trap entry serves the system call and each device interrupt, at one priority, so that kernel
  entries do not nest.
- The fault entry has a higher priority. It passes a fault of a task to the trap entry, and calls
  `sophron_halt` for each privileged fault.
- A stack overflow of a task is a fault of that task.
- With no task selected, the processor waits for an interrupt.

### Extend the tools

These tools read the executables of a target, and need a change for a new instruction set:

- The task runtime, `crates/kernel/task-rt`, executes the system call instruction in `src/svc.rs`.
- The debug proxy, `crates/tools/gdb`, holds the context layout of each layer in `src/layout.rs`.

A RISC-V layer needs each of these changes. The RISC-V physical memory protection unit has other
region rules than the Arm memory protection unit. The build tool also needs these rules.

## Check the port

1. Run `just cross` to build the new crates for the target.
2. Run `just layer-abi` when you added an architecture layer.
3. Build a system for a board of the chip.
4. Run `just check`.
