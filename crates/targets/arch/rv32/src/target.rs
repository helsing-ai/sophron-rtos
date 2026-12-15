// @relation(SPH-ARCH-RV32-002, SPH-ARCH-RV32-003, SPH-ARCH-RV32-004, SPH-ARCH-RV32-005, SPH-ARCH-RV32-007, SPH-ARCH-RV32-009, SPH-ARCH-RV32-010, SPH-ARCH-RV32-011, SPH-ARCH-RV32-012, SPH-ARCH-RV32-013, SPH-ARCH-RV32-014, SPH-SHIM-047, SPH-ARCH-RV32-015, SPH-SHIM-056, SPH-ARCH-RV32-016, SPH-PORT-095, SPH-SHIM-059, SPH-PORT-099, SPH-PORT-085, SPH-SHIM-061, SPH-SHIM-071, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The part of the RV32 architecture layer that executes on the hart only.
//!
//! One trap entry serves each exception and each interrupt. mtvec points to it in direct mode, and
//! mstatus.MIE is clear in the entry, so traps do not nest (SPH-ARCH-RV32-010). mscratch holds the top
//! of the trap stack in kernel memory. The entry swaps sp with mscratch, saves x1 to x31, mepc and
//! mstatus into the current context, and calls `sophron_trap` with mcause and the claimed interrupt.
//! It then loads the context that the shim core selected and returns with `mret`
//! (SPH-ARCH-RV32-003). A trap from machine mode calls `sophron_halt` (SPH-ARCH-RV32-009). The kernel
//! image defines both functions.
//!
//! The decisions are in the host-tested functions of the crate. This file holds the CSR access, the
//! memory access of the copies and the entries only.

use crate::frame::{CALL_WORDS, SavedContext};
use crate::pmp::{
    BitOrder, DYNAMIC_REGIONS_USIZE, OFF, PmpRead, TASK_REGIONS, accepts_napot, covers,
    encode_region, holds_regions,
};
use crate::trap::{MCAUSE_INTERRUPT, exception_trap, interrupt_trap};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use hs_sophron_shim_core::{Arch, Processor, SelfTestStep, Stack, Trap};
use hs_sophron_table::RegionEntry;
use hs_sophron_task::{CallWords, MAX_TASKS, ReturnWords, Start, TaskIndex};

/// The index of the idle context in the context table (SPH-ARCH-RV32-011).
const IDLE: usize = MAX_TASKS;

/// The bit order of the configuration bytes of the hart: the Hazard3 core of the RP2350 swaps R and X
/// (erratum RP2350-E6).
const BIT_ORDER: BitOrder = BitOrder::ReadExecuteSwapped;
/// The external interrupt lines of the hart: windows of 16 enables in meiea.
const IRQ_WINDOWS: u32 = 4;
/// The priority of each enabled interrupt (SPH-ARCH-RV32-010): one level for each.
const IRQ_PRIORITY: u32 = 1;
/// meinext bit 31: no interrupt is pending.
const MEINEXT_NOIRQ: u32 = 1 << 31;
/// mie.MEIE: the external interrupt enable.
const MIE_MEIE: u32 = 1 << 11;
/// The value of a claimed interrupt that gives no interrupt: the trap was an exception.
const NO_IRQ: u32 = u32::MAX;

/// A value that only the trap path reads and writes.
pub struct TrapCell<T>(UnsafeCell<T>);

// SAFETY: the trap entry is the only code that reaches the value, and traps do not nest because
// mstatus.MIE is clear in the entry (SPH-ARCH-RV32-010).
unsafe impl<T> Sync for TrapCell<T> {}

impl<T> TrapCell<T> {
    /// Creates the cell.
    pub const fn new(value: T) -> TrapCell<T> {
        TrapCell(UnsafeCell::new(value))
    }

    fn as_ptr(&self) -> *mut T {
        self.0.get()
    }
}

/// The saved context of each task, and of the idle context at index `MAX_TASKS`.
static CONTEXTS: TrapCell<[SavedContext; MAX_TASKS + 1]> =
    TrapCell::new([SavedContext::EMPTY; MAX_TASKS + 1]);

/// The context that the trap entry saves into and resumes.
static CURRENT: AtomicPtr<SavedContext> = AtomicPtr::new(core::ptr::null_mut());

/// True after [`take`] gave the architecture layer.
static TAKEN: AtomicBool = AtomicBool::new(false);

fn contexts() -> &'static mut [SavedContext; MAX_TASKS + 1] {
    // SAFETY: each caller is a method of `Rv32`, which only the shim core calls on the trap path, and
    // no caller keeps the reference. The trap entry reads the contexts only before and after the
    // shim core runs, so no other reference exists while this one lives.
    unsafe { &mut *CONTEXTS.as_ptr() }
}

fn context_pointer(index: usize) -> *mut SavedContext {
    CONTEXTS.as_ptr().cast::<SavedContext>().wrapping_add(index)
}

fn pointer(address: u32) -> *mut u8 {
    core::ptr::with_exposed_provenance_mut(usize::try_from(address).unwrap_or(0))
}

fn read_byte(address: u32) -> u8 {
    // SAFETY: the shim core checked that the byte is in a region of a task (SPH-SHIM-010), or it
    // reads the kernel image or a task code region that the image table names (SPH-SHIM-058).
    // Both are memory outside each Rust allocation whose read does not trap.
    unsafe { pointer(address).read_volatile() }
}

fn write_byte(address: u32, value: u8) {
    // SAFETY: the shim core checked that the byte is in a writable region of a task.
    unsafe { pointer(address).write_volatile(value) }
}

/// Writes the address register and the configuration byte of dynamic region `slot` of the physical
/// memory protection unit. The configuration byte of a region is byte `slot % 4` of pmpcfg0 or
/// pmpcfg1. The region is turned off before its address changes, so it never holds a new address
/// with an old access.
fn write_pmp(slot: u8, address: u32, config: u8) {
    let shift = u32::from(slot & 3).saturating_mul(8);
    let clear = 0xFF_u32.checked_shl(shift).unwrap_or(0);
    let set = u32::from(config).checked_shl(shift).unwrap_or(0);
    // SAFETY: each instruction writes a CSR of the physical memory protection unit of machine mode;
    // none reads or writes memory, and the regions apply to user mode only, so the kernel keeps its
    // access while they change.
    unsafe {
        if slot < 4 {
            core::arch::asm!("csrc pmpcfg0, {0}", in(reg) clear, options(nomem, nostack));
        } else {
            core::arch::asm!("csrc pmpcfg1, {0}", in(reg) clear, options(nomem, nostack));
        }
        write_pmp_address(slot, address);
        if slot < 4 {
            core::arch::asm!("csrs pmpcfg0, {0}", in(reg) set, options(nomem, nostack));
        } else {
            core::arch::asm!("csrs pmpcfg1, {0}", in(reg) set, options(nomem, nostack));
        }
    }
}

/// Writes pmpaddr`slot`. A CSR number is part of the instruction, so each slot has its own
/// instruction.
fn write_pmp_address(slot: u8, address: u32) {
    // SAFETY: as for `write_pmp`.
    unsafe {
        if slot == 0 {
            core::arch::asm!("csrw pmpaddr0, {0}", in(reg) address, options(nomem, nostack));
        } else if slot == 1 {
            core::arch::asm!("csrw pmpaddr1, {0}", in(reg) address, options(nomem, nostack));
        } else if slot == 2 {
            core::arch::asm!("csrw pmpaddr2, {0}", in(reg) address, options(nomem, nostack));
        } else if slot == 3 {
            core::arch::asm!("csrw pmpaddr3, {0}", in(reg) address, options(nomem, nostack));
        } else if slot == 4 {
            core::arch::asm!("csrw pmpaddr4, {0}", in(reg) address, options(nomem, nostack));
        } else if slot == 5 {
            core::arch::asm!("csrw pmpaddr5, {0}", in(reg) address, options(nomem, nostack));
        } else if slot == 6 {
            core::arch::asm!("csrw pmpaddr6, {0}", in(reg) address, options(nomem, nostack));
        } else {
            core::arch::asm!("csrw pmpaddr7, {0}", in(reg) address, options(nomem, nostack));
        }
    }
}

/// Reads pmpcfg0, pmpcfg1 and pmpaddr0 to pmpaddr7. A CSR number is part of the instruction, so
/// each register has its own instruction.
fn read_pmp() -> PmpRead {
    let mut read = PmpRead {
        config: [0; 2],
        address: [0; DYNAMIC_REGIONS_USIZE],
    };
    let [config0, config1] = &mut read.config;
    let [a0, a1, a2, a3, a4, a5, a6, a7] = &mut read.address;
    // SAFETY: each instruction reads a CSR of the physical memory protection unit of machine mode
    // into a register; none reads or writes memory or changes a CSR.
    unsafe {
        core::arch::asm!(
            "csrr {c0}, pmpcfg0",
            "csrr {c1}, pmpcfg1",
            "csrr {a0}, pmpaddr0",
            "csrr {a1}, pmpaddr1",
            "csrr {a2}, pmpaddr2",
            "csrr {a3}, pmpaddr3",
            "csrr {a4}, pmpaddr4",
            "csrr {a5}, pmpaddr5",
            "csrr {a6}, pmpaddr6",
            "csrr {a7}, pmpaddr7",
            c0 = out(reg) * config0,
            c1 = out(reg) * config1,
            a0 = out(reg) * a0,
            a1 = out(reg) * a1,
            a2 = out(reg) * a2,
            a3 = out(reg) * a3,
            a4 = out(reg) * a4,
            a5 = out(reg) * a5,
            a6 = out(reg) * a6,
            a7 = out(reg) * a7,
            options(nomem, nostack, preserves_flags),
        );
    }
    read
}

/// Covers the hardwired regions 8 to 10 of the Hazard3 core, which give user mode access to the boot
/// ROM, the peripherals and the SIO and whose configuration is read only, with dynamic regions of no
/// access above the regions of the tasks (SPH-ARCH-RV32-005).
fn cover_hardwired_regions() {
    for (offset, cover) in (0_u8..).zip(covers().iter()) {
        write_pmp(
            TASK_REGIONS.saturating_add(offset),
            cover.address,
            cover.config,
        );
    }
}

/// Gives the architecture layer one time. A second call gives `None`.
pub fn take() -> Option<Rv32> {
    let taken = TAKEN.swap(true, Ordering::Relaxed);
    if taken {
        return None;
    }
    Some(Rv32 { _private: () })
}

/// Replaces the state that the boot ROM or an earlier image left: the trap vector, the interrupt
/// enables and the regions, and closes each hardwired region that gives user mode access
/// (SPH-ARCH-RV32-012, SPH-ARCH-RV32-005). Each external interrupt gets one priority
/// (SPH-ARCH-RV32-010), and stays disabled until the shim core enables it. User mode has no access
/// to set an interrupt pending, so the layer has no such access to reset (SPH-SHIM-071): the force
/// array meifa and the pending array meipa are CSRs of machine mode, which trap in user mode, and
/// the layer never enables the software interrupt in mie.
pub fn configure() {
    // SAFETY: each instruction writes a CSR of machine mode and touches no memory; interrupts stay
    // disabled until the first trap.
    unsafe {
        core::arch::asm!(
            "csrci mstatus, 8",
            "csrw mie, zero",
            "la {vector}, {entry}",
            "csrw mtvec, {vector}",
            "csrw pmpcfg0, zero",
            "csrw pmpcfg1, zero",
            vector = out(reg) _,
            entry = sym trap_entry,
            options(nomem, nostack),
        );
    }
    for window in 0..IRQ_WINDOWS {
        // SAFETY: writes meiea (0xbe0) with an enable window of zero, and touches no memory.
        unsafe { core::arch::asm!("csrw 0xbe0, {0}", in(reg) window, options(nomem, nostack)) };
    }
    let priorities = IRQ_PRIORITY * 0x1111;
    for window in 0..(IRQ_WINDOWS * 4) {
        let value = (priorities << 16) | window;
        // SAFETY: writes meipra (0xbe3) with the priorities of four interrupts, and touches no memory.
        unsafe { core::arch::asm!("csrw 0xbe3, {0}", in(reg) value, options(nomem, nostack)) };
    }
    cover_hardwired_regions();
    // SAFETY: enables the external interrupt in mie; mstatus.MIE stays clear until the idle context.
    unsafe { core::arch::asm!("csrs mie, {0}", in(reg) MIE_MEIE, options(nomem, nostack)) };
}

/// Makes the reset context the idle context, sets the trap stack, and enters the first trap through
/// an `ecall` of machine mode. The kernel image boots the shim core in that trap
/// (SPH-ARCH-RV32-011). `main_stack_top` becomes the stack of each trap.
pub fn start(idle_stack_top: u32, main_stack_top: u32) -> ! {
    CURRENT.store(context_pointer(IDLE), Ordering::Relaxed);
    start_idle(idle_stack_top, main_stack_top)
}

/// Sets sp to the idle stack and mscratch to the trap stack, makes the first trap, and then waits for
/// interrupts with interrupts enabled: this is the idle context.
// SAFETY: the function is complete assembly; it changes the stack before it uses one, and it never
// returns.
#[unsafe(naked)]
extern "C" fn start_idle(_idle_stack_top: u32, _main_stack_top: u32) -> ! {
    core::arch::naked_asm!(
        "mv sp, a0",
        "csrw mscratch, a1",
        "li t0, 0x1800",
        "csrs mstatus, t0",
        "ecall",
        "csrsi mstatus, 8",
        "2:",
        "wfi",
        "j 2b",
    )
}

/// Disables each interrupt. The halt path calls this before the safe state of the chip layer.
pub fn disable_interrupts() {
    // SAFETY: clears mstatus.MIE and touches no memory.
    unsafe { core::arch::asm!("csrci mstatus, 8", options(nomem, nostack)) }
}

/// Gives the trap of one entry: an exception from mcause and mstatus, or the interrupt that the entry
/// claimed (SPH-ARCH-RV32-004, SPH-ARCH-RV32-010). The first `ecall` of the idle context is from
/// machine mode, and boots the shim core: it is a system call of no task.
pub fn trap_of(mcause: u32, mstatus: u32, irq: u32, alarm_irq: u8) -> Trap {
    if mcause & MCAUSE_INTERRUPT != 0 {
        let Ok(irq) = u8::try_from(irq) else {
            return Trap::PrivilegedFault;
        };
        return interrupt_trap(irq, alarm_irq);
    }
    exception_trap(mcause, mstatus)
}

/// Claims the next pending external interrupt in the controller of the hart, or gives [`NO_IRQ`]
/// (SPH-ARCH-RV32-010).
pub fn claim() -> u32 {
    let next: u32;
    // SAFETY: reads meinext (0xbe4) and sets its UPDATE bit in one instruction; touches no memory.
    unsafe { core::arch::asm!("csrrsi {0}, 0xbe4, 1", out(reg) next, options(nomem, nostack)) };
    if next & MEINEXT_NOIRQ != 0 {
        return NO_IRQ;
    }
    (next >> 2) & 0x1FF
}

// SAFETY: the kernel image defines these functions with these signatures: `sophron_trap` handles one
// trap through the shim core, `sophron_halt` commands the safe state and does not return, and
// `sophron_reset` is the first code of the kernel.
unsafe extern "C" {
    safe fn sophron_trap(mcause: u32, mstatus: u32, irq: u32);
    safe fn sophron_halt() -> !;
    safe fn sophron_reset() -> !;
    safe fn sophron_prepare_memory();
}

/// The entry of the kernel: the memory preparation of the chip layer, then the reset handler of the
/// kernel image (SPH-ARCH-RV32-016, SPH-PORT-095).
// SAFETY: the function is complete assembly and uses no stack. The memory preparation uses no stack
// and keeps each callee-saved register, so the jump to the reset handler starts it with the stack
// pointer that the core was given.
#[unsafe(naked)]
extern "C" fn reset_entry() -> ! {
    core::arch::naked_asm!(
        "call {prepare}",
        "tail {reset}",
        prepare = sym sophron_prepare_memory,
        reset = sym sophron_reset,
    )
}

/// The words of the kernel image after its initial stack pointer: the entry of the kernel. The
/// kernel linker script places the section after the stack pointer at the base of the image, so the
/// first two words of an image are the stack pointer and the entry on each architecture, and a chip
/// that starts the core reads them there (SPH-CHIP-RP2350-021).
#[repr(C)]
pub struct Vectors {
    reset: extern "C" fn() -> !,
}

/// The entry of the kernel image.
// SAFETY: the linker script of the kernel image places this section directly after the initial stack
// pointer at the base of the image.
#[unsafe(link_section = ".sophron.vectors")]
#[used]
pub static VECTORS: Vectors = Vectors { reset: reset_entry };

/// The trap entry of each exception and interrupt (SPH-ARCH-RV32-003).
// SAFETY: the function is complete assembly. It swaps sp with mscratch, so it runs on the trap stack.
// An exception from machine mode jumps to `sophron_halt` on the trap stack before it stores a
// context (SPH-ARCH-RV32-009), except the first `ecall` of the idle context, which it moves past and
// saves like a task. It stores x1 to
// x31 of the interrupted context, with the sp of that context, mepc and mstatus into the current
// context in the order of `SavedContext`, calls `sophron_trap(mcause, mstatus, irq)`, loads the
// context that is current after the call, and returns with `mret`.
#[unsafe(naked)]
#[allow(
    clippy::too_many_lines,
    reason = "the entry stores and loads each of the 31 registers with one instruction each: RV32 has \
              no store-multiple instruction"
)]
extern "C" fn trap_entry() {
    core::arch::naked_asm!(
        ".align 2",
        "csrrw sp, mscratch, sp",
        "addi sp, sp, -16",
        "sw t0, 0(sp)",
        "sw t1, 4(sp)",
        // An interrupt is a trap of the shim core.
        "csrr t0, mcause",
        "bltz t0, 5f",
        "csrr t1, mstatus",
        "srli t1, t1, 11",
        "andi t1, t1, 3",
        "beqz t1, 6f",
        // From machine mode, only the `ecall` of the idle context, which boots the shim core, is a
        // trap; each other exception halts (SPH-ARCH-RV32-009).
        "li t1, 11",
        "bne t0, t1, {halt}",
        "j 7f",
        // From user mode, an `ecall` resumes after the instruction, whenever its result comes
        // (SPH-ARCH-RV32-002).
        "6:",
        "li t1, 8",
        "bne t0, t1, 5f",
        "7:",
        "csrr t1, mepc",
        "addi t1, t1, 4",
        "csrw mepc, t1",
        "5:",
        "la t0, {current}",
        "lw t0, 0(t0)",
        "sw ra, 0(t0)",
        "csrr t1, mscratch",
        "sw t1, 4(t0)",
        "sw gp, 8(t0)",
        "sw tp, 12(t0)",
        "lw t1, 0(sp)",
        "sw t1, 16(t0)",
        "lw t1, 4(sp)",
        "sw t1, 20(t0)",
        "sw t2, 24(t0)",
        "sw s0, 28(t0)",
        "sw s1, 32(t0)",
        "sw a0, 36(t0)",
        "sw a1, 40(t0)",
        "sw a2, 44(t0)",
        "sw a3, 48(t0)",
        "sw a4, 52(t0)",
        "sw a5, 56(t0)",
        "sw a6, 60(t0)",
        "sw a7, 64(t0)",
        "sw s2, 68(t0)",
        "sw s3, 72(t0)",
        "sw s4, 76(t0)",
        "sw s5, 80(t0)",
        "sw s6, 84(t0)",
        "sw s7, 88(t0)",
        "sw s8, 92(t0)",
        "sw s9, 96(t0)",
        "sw s10, 100(t0)",
        "sw s11, 104(t0)",
        "sw t3, 108(t0)",
        "sw t4, 112(t0)",
        "sw t5, 116(t0)",
        "sw t6, 120(t0)",
        "csrr t1, mepc",
        "sw t1, 124(t0)",
        "csrr t1, mstatus",
        "sw t1, 128(t0)",
        "addi sp, sp, 16",
        "csrr a0, mcause",
        "mv a1, t1",
        "li a2, -1",
        "bgez a0, 3f",
        "csrrsi a2, 0xbe4, 1",
        "bltz a2, 4f",
        "srli a2, a2, 2",
        "andi a2, a2, 0x1ff",
        "j 3f",
        "4:",
        "li a2, -1",
        "3:",
        "call {trap}",
        "la t0, {current}",
        "lw t0, 0(t0)",
        "lw t1, 124(t0)",
        "csrw mepc, t1",
        "lw t1, 128(t0)",
        "csrw mstatus, t1",
        "lw t1, 4(t0)",
        "csrw mscratch, sp",
        "mv sp, t1",
        "lw ra, 0(t0)",
        "lw gp, 8(t0)",
        "lw tp, 12(t0)",
        "lw t2, 24(t0)",
        "lw s0, 28(t0)",
        "lw s1, 32(t0)",
        "lw a0, 36(t0)",
        "lw a1, 40(t0)",
        "lw a2, 44(t0)",
        "lw a3, 48(t0)",
        "lw a4, 52(t0)",
        "lw a5, 56(t0)",
        "lw a6, 60(t0)",
        "lw a7, 64(t0)",
        "lw s2, 68(t0)",
        "lw s3, 72(t0)",
        "lw s4, 76(t0)",
        "lw s5, 80(t0)",
        "lw s6, 84(t0)",
        "lw s7, 88(t0)",
        "lw s8, 92(t0)",
        "lw s9, 96(t0)",
        "lw s10, 100(t0)",
        "lw s11, 104(t0)",
        "lw t3, 108(t0)",
        "lw t4, 112(t0)",
        "lw t5, 116(t0)",
        "lw t6, 120(t0)",
        "lw t1, 20(t0)",
        "lw t0, 16(t0)",
        "mret",
        current = sym CURRENT,
        trap = sym sophron_trap,
        halt = sym sophron_halt,
    )
}

/// The architecture layer for an RV32IMAC hart with machine and user modes.
pub struct Rv32 {
    _private: (),
}

impl Arch for Rv32 {
    /// The read-back of the region registers, which the shim core runs with `read_back_regions`
    /// (SPH-SHIM-061).
    const SELF_TEST_STEPS: &'static [SelfTestStep] = &crate::selftest::SELF_TEST_STEPS;

    /// The dynamic regions below the covers of the hardwired regions (SPH-ARCH-RV32-005).
    fn region_slots(&self) -> u8 {
        TASK_REGIONS
    }

    /// Accepts an image table whose regions obey the NAPOT rules (SPH-ARCH-RV32-005).
    fn accepts_region_rules(&self, mpu_flags: u8) -> bool {
        accepts_napot(mpu_flags)
    }

    fn can_program(&self, region: &RegionEntry) -> bool {
        encode_region(region, BIT_ORDER).is_some()
    }

    /// Programs each region record of the running task as one NAPOT region below the covers, and turns
    /// each other region below the covers off (SPH-ARCH-RV32-005).
    fn program_regions(&mut self, regions: &[RegionEntry]) {
        for slot in 0..TASK_REGIONS {
            let Some(region) = regions.get(usize::from(slot)) else {
                write_pmp(slot, 0, OFF);
                continue;
            };
            let Some(encoded) = encode_region(region, BIT_ORDER) else {
                write_pmp(slot, 0, OFF);
                continue;
            };
            write_pmp(slot, encoded.address, encoded.config);
        }
    }

    /// Reads the dynamic regions and compares them with the regions of `regions` below the covers,
    /// and with the covers of the hardwired regions (SPH-SHIM-059).
    fn read_back_regions(&mut self, regions: &[RegionEntry]) -> bool {
        holds_regions(regions, BIT_ORDER, &read_pmp())
    }

    fn call_words(&self, task: TaskIndex) -> CallWords {
        let Some(context) = contexts().get(task.as_usize()) else {
            return [u32::MAX; CALL_WORDS];
        };
        context.call_words()
    }

    fn write_result(&mut self, task: TaskIndex, words: &ReturnWords) {
        if let Some(context) = contexts().get_mut(task.as_usize()) {
            context.write_result(words);
        }
    }

    /// The first context of a task is in kernel memory, so no frame is on its stack.
    fn frame_bytes(&self) -> u32 {
        0
    }

    fn reset_context(&mut self, task: TaskIndex, entry: u32, stack: Stack, start: Start) {
        let Some(context) = contexts().get_mut(task.as_usize()) else {
            return;
        };
        *context = SavedContext::first(entry, stack.top, start.word());
    }

    fn select(&mut self, task: Option<TaskIndex>) {
        let mut index = IDLE;
        if let Some(task) = task {
            index = task.as_usize().min(IDLE);
        }
        CURRENT.store(context_pointer(index), Ordering::Relaxed);
    }

    /// Enables or disables an external interrupt in meiea: window `irq / 16`, bit `irq % 16`
    /// (SPH-ARCH-RV32-010).
    fn set_irq(&mut self, irq: u8, enabled: bool) {
        let window = u32::from(irq >> 4);
        let bit = 1_u32.checked_shl(u32::from(irq & 15)).unwrap_or(0);
        let value = (bit << 16) | window;
        // SAFETY: sets or clears one enable of meiea (0xbe0) and touches no memory.
        unsafe {
            if enabled {
                core::arch::asm!("csrs 0xbe0, {0}", in(reg) value, options(nomem, nostack));
            } else {
                core::arch::asm!("csrc 0xbe0, {0}", in(reg) value, options(nomem, nostack));
            }
        }
    }

    /// Changes nothing: meipa follows the signal of each line, and the layer sets no bit of meifa
    /// (SPH-ARCH-RV32-015).
    fn clear_pending(&mut self, _irq: u8) {}

    fn copy(&mut self, from: u32, to: u32, len: u16) {
        for offset in 0..u32::from(len) {
            let byte = read_byte(from.saturating_add(offset));
            write_byte(to.saturating_add(offset), byte);
        }
    }

    fn zero(&mut self, base: u32, size: u32) {
        for offset in 0..size {
            write_byte(base.saturating_add(offset), 0);
        }
    }

    fn read_bytes(&mut self, address: u32, bytes: &mut [u8]) {
        let mut at = address;
        for slot in bytes {
            *slot = read_byte(at);
            at = at.saturating_add(1);
        }
    }
}

/// Continues at `function` with `argument` and the stack pointer at `stack_top` (SPH-PORT-085).
// SAFETY: the function is complete assembly and does not return. It sets the stack pointer, moves the
// argument to a0, and jumps to the function, which does not return either.
#[unsafe(naked)]
extern "C" fn continue_with_stack(
    _stack_top: u32,
    _function: extern "C" fn(u32) -> !,
    _argument: u32,
) -> ! {
    core::arch::naked_asm!("mv sp, a0", "mv a0, a2", "jr a1")
}

/// The processor operations of RV32 that a chip layer uses (SPH-ARCH-RV32-013, SPH-SHIM-047).
pub struct Rv32Processor;

impl Processor for Rv32Processor {
    fn use_kernel_vectors() {
        // SAFETY: writes mtvec with the trap entry and touches no memory.
        unsafe {
            core::arch::asm!(
                "la {vector}, {entry}",
                "csrw mtvec, {vector}",
                vector = out(reg) _,
                entry = sym trap_entry,
                options(nomem, nostack),
            );
        }
    }

    /// The hart has no cache (SPH-ARCH-RV32-006).
    fn enable_caches() {}

    /// The hart has no reset of the system of its own: the chip resets through its safety core, so
    /// the hart enters the safe state (SPH-ARCH-RV32-013).
    fn reset_system() -> ! {
        sophron_halt()
    }

    fn start_code(stack: u32, entry: u32) -> ! {
        // SAFETY: the other code takes the hart with its own stack; nothing returns here, and no Rust
        // value of the kernel is used after the jump.
        unsafe {
            core::arch::asm!(
                "mv sp, {stack}",
                "jr {entry}",
                stack = in(reg) stack,
                entry = in(reg) entry,
                options(noreturn),
            );
        }
    }

    fn continue_on_stack(stack_top: u32, function: extern "C" fn(u32) -> !, argument: u32) -> ! {
        continue_with_stack(stack_top, function, argument)
    }

    /// Reads marchid (SPH-PORT-099).
    fn identity() -> u32 {
        let marchid: u32;
        // SAFETY: reads the read-only CSR marchid into a register; touches no memory.
        unsafe { core::arch::asm!("csrr {0}, marchid", out(reg) marchid, options(nomem, nostack)) };
        marchid
    }

    /// The hart is woken by the chip; it has no event instruction (SPH-ARCH-RV32-013).
    fn send_event() {}

    fn semihost(operation: u32, argument: u32) -> u32 {
        let result: u32;
        // SAFETY: the RISC-V semihosting sequence traps to the debugger, which reads a0 and a1 and
        // writes a0; the argument is a value or the address of memory that lives for the call.
        unsafe {
            core::arch::asm!(
                ".option push",
                ".option norvc",
                "slli zero, zero, 0x1f",
                "ebreak",
                "srai zero, zero, 7",
                ".option pop",
                inout("a0") operation => result,
                in("a1") argument,
                options(nostack),
            );
        }
        result
    }
}
