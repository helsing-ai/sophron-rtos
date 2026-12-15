// @relation(SPH-SHIM-001, SPH-SHIM-058, SPH-SHIM-046, SPH-SHIM-047, SPH-PORT-063, SPH-PORT-065, SPH-MC-006, SPH-PORT-077, SPH-PORT-078, SPH-SHIM-056, SPH-SHIM-059, SPH-PORT-099, SPH-PORT-085, SPH-PORT-091, SPH-SHIM-060, SPH-PORT-100, SPH-PORT-101, SPH-SHIM-063, SPH-SHIM-064, SPH-SHIM-072, SPH-PORT-105, SPH-PORT-107, SPH-PORT-108, SPH-SHIM-081, SPH-PORT-112, SPH-PORT-115, SPH-PORT-113, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The operations that a target gives to the shim core (SPH-SHIM-001). They hold no decision.

use crate::mechanisms::Mechanism;
use crate::sources::Sources;
use crate::steps::SelfTestStep;
use hs_sophron_table::RegionEntry;
use hs_sophron_task::{CallWords, DeviceId, ReturnWords, Start, TaskIndex};

/// The largest number of regions that one task can hold in the shim core.
pub const MAX_REGIONS: usize = 16;

/// An area of the address space: its base and its size in bytes (SPH-SHIM-072).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    /// The lowest address of the area.
    pub base: u32,
    /// The size of the area in bytes.
    pub size: u32,
}

/// The stack of a task: its lowest address and the address above its highest byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stack {
    /// The lowest address of the stack: the base of the data region of the task.
    pub base: u32,
    /// The initial stack pointer: the base plus the stack size.
    pub top: u32,
}

/// The operations of an architecture: the processor and its memory protection unit.
pub trait Arch {
    /// The number of regions that the memory protection unit can hold at one time.
    fn region_slots(&self) -> u8;

    /// Tells whether the memory protection unit obeys the region rules that the MPU flags of the
    /// image table state (SPH-SHIM-003).
    fn accepts_region_rules(&self, mpu_flags: u8) -> bool;

    /// Tells whether the memory protection unit can hold a region record as one region with the
    /// base, the size and the access of the record (SPH-SHIM-003).
    fn can_program(&self, region: &RegionEntry) -> bool;

    /// Programs the regions of one task, and disables each other region slot.
    fn program_regions(&mut self, regions: &[RegionEntry]);

    /// Reads each region register of the memory protection unit, and tells whether each register
    /// holds the value that [`Arch::program_regions`] writes for `regions`: each region of `regions`
    /// in its slot, and each other slot disabled (SPH-SHIM-059). The operation changes no region and
    /// keeps no state, so that the shim core can call it at any time.
    fn read_back_regions(&mut self, regions: &[RegionEntry]) -> bool;

    /// Reads the system call words from the saved context of a task.
    fn call_words(&self, task: TaskIndex) -> CallWords;

    /// Writes the result words into the saved context of a task.
    fn write_result(&mut self, task: TaskIndex, words: &ReturnWords);

    /// The number of bytes that [`Arch::reset_context`] writes below the top of the stack of a task
    /// (SPH-SHIM-006).
    fn frame_bytes(&self) -> u32;

    /// Sets the context of a task to start at address `entry`, with its stack pointer at the top
    /// of `stack` and no other register value (SPH-SHIM-024). An architecture with a stack limit
    /// sets it to the base of `stack`. The shim core gives each address from the image table
    /// (SPH-SHIM-006).
    fn reset_context(&mut self, task: TaskIndex, entry: u32, stack: Stack, start: Start);

    /// Selects the task whose context the processor resumes, or none to wait for an interrupt.
    fn select(&mut self, task: Option<TaskIndex>);

    /// Enables an interrupt when `enabled` is true, and disables it otherwise.
    fn set_irq(&mut self, irq: u8, enabled: bool);

    /// Clears the pending state of interrupt `irq` in the interrupt controller of the processor, and
    /// changes no other interrupt. A controller that latches no interrupt changes nothing
    /// (SPH-SHIM-056).
    fn clear_pending(&mut self, irq: u8);

    /// Copies `len` bytes from address `from` to address `to`. The shim core checked both ranges.
    fn copy(&mut self, from: u32, to: u32, len: u16);

    /// Sets the `size` bytes from address `base` to zero. The range is a writable region of the
    /// image table (SPH-SHIM-004).
    fn zero(&mut self, base: u32, size: u32);

    /// Copies the bytes from address `address` into `bytes`. The range is part of the kernel image
    /// or of the code region of a task, which the image table names (SPH-SHIM-058, SPH-SHIM-062).
    fn read_bytes(&mut self, address: u32, bytes: &mut [u8]);

    /// The steps of the self-test list that the architecture layer runs, each of the kind
    /// `StepKind::Arch` (SPH-PORT-091). They come before the steps of the chip layer.
    const SELF_TEST_STEPS: &'static [SelfTestStep];

    /// Runs step `step` of the architecture layer, with the region plan of the calling task, which
    /// the memory protection unit holds, and gives true when it found no fault (SPH-SHIM-060). An
    /// architecture layer whose list holds no step keeps this default, which fails each step.
    fn run_arch_step(&mut self, _step: u8, _regions: &[RegionEntry]) -> bool {
        false
    }
}

/// The operations of a chip: its time base, its alarm, its safe state and its self-test list.
pub trait Chip {
    /// The steps of the self-test list that the chip layer states, after the steps of the
    /// architecture layer (SPH-PORT-091): the image CRC step, which the shim core runs, and the steps
    /// of the chip layer. The shim core refuses to boot with a list that `lists_are_valid` refuses.
    const SELF_TEST_STEPS: &'static [SelfTestStep];

    /// Runs step `step` of the chip layer, and gives true when it found no fault (SPH-SHIM-060). The
    /// shim core calls it only for a step of [`Chip::SELF_TEST_STEPS`] of the kind
    /// `StepKind::Chip(step)`. A chip layer whose list holds no such step keeps this default, which
    /// fails each step that it does not hold.
    fn run_chip_step(&mut self, _step: u8) -> bool {
        false
    }

    /// Each hardware safety mechanism of the chip that the chip layer enables, with the faults that
    /// it detects, the reaction of the chip layer, its start-up test and the time to the safe state
    /// (SPH-PORT-112, SPH-PORT-115). A chip layer that enables no mechanism states an empty list.
    /// The constant has no default, so that each chip layer states its list.
    const SAFETY_MECHANISMS: &'static [Mechanism];

    /// The register blocks of each peripheral that the chip layer permits a task to own, as given by
    /// the reference manual of the chip. The shim core refuses at boot a device region of a task that
    /// lies outside each of them (SPH-SHIM-072). A block holds no register that only the chip layer
    /// writes. A chip layer that permits no peripheral to a task keeps this default.
    const TASK_PERIPHERAL_AREAS: &'static [Area] = &[];

    /// The register blocks that the chip layer permits a safety task only to own: each holds a
    /// control with an effect outside its peripheral, which the chip layer writes before the first
    /// task runs and at no later time (SPH-PORT-105). The shim core refuses at boot a device region
    /// of another task that shares a byte with one of them, whatever other area holds the region
    /// (SPH-SHIM-072). A chip layer that permits no such block keeps this default.
    const SAFETY_TASK_AREAS: &'static [Area] = &[];

    /// The areas that hold only values that the chip manufacturer programs, which the chip layer
    /// permits a task to read and not to write (SPH-PORT-107). The shim core refuses at boot a device
    /// region with write access that shares a byte with one of them, whatever other area holds the
    /// region (SPH-SHIM-072). A chip layer that permits no such area keeps this default.
    const READ_ONLY_AREAS: &'static [Area] = &[];

    /// The fault interrupts of the chip: each interrupt that reports an uncorrectable memory error or
    /// a fault of a fault collection unit (SPH-SHIM-063, SPH-PORT-087). The shim core clears and
    /// enables each of them at boot, after [`Chip::prepare_peripherals`], and refuses a table whose
    /// interrupt records or alarm name one. A chip layer with no fault interrupt keeps this default.
    const FAULT_IRQS: &'static [u8] = &[];

    /// Reads and clears the report of fault interrupt `irq`, and gives true when it is an
    /// uncorrectable fault, which commands the safe state. Gives false for a corrected error, which
    /// the chip layer counts for its self-test step (SPH-SHIM-064, SPH-PORT-087). The shim core calls
    /// it only for an interrupt of [`Chip::FAULT_IRQS`], and gives the kernel core no event. The
    /// default gives true, so that an interrupt that a chip layer names and does not decide commands
    /// the safe state.
    fn fault_report(&mut self, _irq: u8) -> bool {
        true
    }

    /// Reads and clears the report of the non-maskable interrupt, and gives the address of a double
    /// error of the flash ECC only when the chip flagged one and recorded its address for that
    /// error (SPH-PORT-108). Gives `None` for each other cause. The shim core calls it on a trap of
    /// the non-maskable interrupt, and decides the result (SPH-SHIM-081). The default gives `None`,
    /// so that the interrupt commands the safe state on a chip layer that does not decide it.
    fn nmi_report(&mut self) -> Option<u32> {
        None
    }

    /// The interrupt of the alarm, which the architecture layer enables at the priority of each
    /// trap when the shim core boots (SPH-SHIM-046).
    fn alarm_irq(&self) -> u8;

    /// Prepares the peripherals of the tasks: their resets, their clocks, their pins and their bus
    /// permission. `regions` holds each region record of the image table; a device region names a
    /// peripheral of a task (SPH-PORT-063, SPH-PORT-064).
    fn prepare_peripherals(&mut self, regions: &[RegionEntry]);

    /// Gives the index of the core that runs this kernel, 0 for the first core. A chip with one
    /// core gives 0 (SPH-MC-006).
    fn core(&self) -> u8;

    /// Reads the monotonic time in microseconds (SPH-SHIM-013).
    fn now_us(&mut self) -> u64;

    /// Reads the unique ID of the device, or gives `None` when the chip holds no unique ID that the
    /// processor can read (SPH-PORT-077, SPH-PORT-078). The shim core calls it one time at boot,
    /// before [`Chip::prepare_peripherals`] (SPH-SHIM-050).
    fn device_id(&mut self) -> Option<DeviceId>;

    /// Sets the alarm to a time in microseconds, or clears it.
    fn set_alarm(&mut self, at_us: Option<u64>);

    /// Drives the outputs to the safe state that the integrator declares (SPH-SHIM-025), then sets
    /// each byte of each region of `secrets` to zero (SPH-PORT-100). `apply_safe_state` gives the
    /// order. `secrets` holds the regions of the image table with the secret attribute.
    fn enter_safe_state(&mut self, secrets: &[RegionEntry]);

    /// Clears the pending state of interrupt `irq` in its shared controller, when it has one: on a
    /// trap, and for a restarted owner (SPH-SHIM-027, SPH-SHIM-055). An interrupt with no shared
    /// controller needs nothing.
    fn acknowledge(&mut self, irq: u8);

    /// Resets each peripheral of task `task` that the system task layout permits, and sets its clock
    /// and its pins again (SPH-SUP-011). A chip layer whose peripherals need no reset does nothing.
    fn reset_peripherals(&mut self, task: TaskIndex);

    /// Reads and clears the pending sources of interrupt line `line`, or gives `None` when the chip
    /// layer does not divide the line into sources (SPH-PORT-066, SPH-SHIM-049). A chip layer that
    /// divides no line keeps this default.
    fn pending_sources(&mut self, _line: u8) -> Option<Sources> {
        None
    }

    /// Gives the interrupt line of source number `irq` and the bit of the source in the pending
    /// sources of the line, or `None` when `irq` is not a source (SPH-PORT-066). A chip layer that
    /// divides no line keeps this default.
    fn source_of(&self, _irq: u8) -> Option<(u8, u8)> {
        None
    }

    /// Gives the CRC-32C of SPH-BLD-049 of the `length` bytes from `start`, computed with the CRC
    /// unit of the chip, or `None` when the chip has no CRC unit that computes CRC-32C, or when the
    /// unit does not serve the range (SPH-PORT-101). The range is part of the kernel image or of the
    /// code region of a task. The value equals the software CRC-32C of the range. The shim core calls
    /// it only in the image check at boot, before the first task, so no task can use the unit
    /// between two of its accesses. A chip layer with no CRC unit keeps this default.
    fn crc32c_of(&mut self, _start: u32, _length: u32) -> Option<u32> {
        None
    }
}

/// The processor operations that a chip layer asks of the architecture layer: at reset before the
/// shim core boots, and in its safe state (SPH-SHIM-047). A chip layer holds no processor register
/// and no processor instruction of its own (SPH-PORT-065), so that one chip layer serves each
/// architecture of its chip.
pub trait Processor {
    /// Points the vector table of the processor at the vector table of the kernel image.
    fn use_kernel_vectors();

    /// Invalidates and enables each cache of the processor that is disabled. An enabled cache stays
    /// as it is, because it can hold writes that are not yet in memory.
    fn enable_caches();

    /// Resets the processor and the system. Each memory write before the call completes first.
    fn reset_system() -> !;

    /// Starts other code, for example a ROM bootloader, with its stack pointer at `stack` and its
    /// first instruction at `entry`. The interrupt state stays as it is.
    fn start_code(stack: u32, entry: u32) -> !;

    /// Continues at `function` with `argument`, with the stack pointer at `stack_top`. Nothing
    /// returns to the caller, so the code after the call may destroy each frame of the caller: the
    /// reset code tests the RAM of its own stack from a stack in RAM that it tested before
    /// (SPH-PORT-085). `stack_top` is aligned to 16 bytes, and the stack below it holds no value
    /// that the caller uses.
    fn continue_on_stack(stack_top: u32, function: extern "C" fn(u32) -> !, argument: u32) -> !;

    /// Reads the identity register of the processor, for the identity check of the chip layer
    /// (SPH-PORT-099): CPUID on Arm, and marchid on RISC-V.
    fn identity() -> u32;

    /// Signals an event to each other core of the chip, after each earlier memory write completes. A
    /// core that waits for an event wakes.
    fn send_event();

    /// Makes a semihosting call with an operation number and its argument word, and gives the
    /// result word. An emulator or an attached debugger, such as a J-Link, serves the call. With no
    /// debugger attached, the call is a debug event that the processor does not serve, so only a
    /// build for a debug session uses it.
    fn semihost(operation: u32, argument: u32) -> u32;
}

/// A 32-bit write of `value` to the device register or reserved word at `address`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WordWrite {
    /// The address of the word.
    pub address: u32,
    /// The value that the write gives the word.
    pub value: u32,
}

/// The injected read that a chip layer asks of the architecture layer for a start-up test of an ECC
/// (SPH-PORT-113, SPH-ARCH-V7M-022). Only an architecture layer whose processor can complete a load
/// that ends with a bus error, with no fault, gives it, and only a chip layer with such a test needs
/// it.
pub trait InjectedRead {
    /// Makes the write `enable`, reads the word at `address`, and makes the write `disable`, in this
    /// order, with no other memory access between the two writes. A bus error of the read takes no
    /// fault, and the read then gives a value that the caller must not use. The chip layer reads
    /// the report of the mechanism, not the value.
    ///
    /// The caller gives three addresses that are multiples of 4. The two writes go to device
    /// registers, and the read goes to a device register or to a word that the chip layer reserved
    /// for the test, which holds no value that other code uses. The accesses run with the faults
    /// masked, so a fault other than the bus error of the read does not reach the safe state. The
    /// operation makes no access, and gives zero, when an address is not a multiple of 4; the
    /// mechanism then reports nothing, and the start-up test fails.
    fn injected_read(enable: WordWrite, address: u32, disable: WordWrite) -> u32;
}
