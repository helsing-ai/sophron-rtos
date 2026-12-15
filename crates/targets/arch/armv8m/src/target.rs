// @relation(SPH-ARCH-V8M-015, SPH-SHIM-047, SPH-ARCH-V8M-001, SPH-ARCH-V8M-002, SPH-ARCH-V8M-003, SPH-ARCH-V8M-004, SPH-ARCH-V8M-006, SPH-ARCH-V8M-009, SPH-ARCH-V8M-008, SPH-ARCH-V8M-010, SPH-ARCH-V8M-011, SPH-ARCH-V8M-012, SPH-SHIM-034, SPH-SHIM-039, SPH-SHIM-030, SPH-SHIM-031, SPH-SHIM-032, SPH-SHIM-038, SPH-SHIM-036, SPH-SHIM-037, SPH-SHIM-040, SPH-SHIM-041, SPH-ARCH-V8M-021, SPH-SHIM-056, SPH-ARCH-V8M-022, SPH-ARCH-V8M-023, SPH-PORT-095, SPH-SHIM-057, SPH-SHIM-059, SPH-PORT-099, SPH-PORT-085, SPH-SHIM-061, SPH-SHIM-071, SPH-SHIM-070, SPH-ARCH-V8M-016, SPH-ARCH-V8M-017, SPH-ARCH-V8M-018, SPH-ARCH-V8M-019, SPH-ARCH-V8M-020, SPH-ARCH-V8M-024, SPH-ARCH-V8M-025, SPH-ARCH-ARM-001, SPH-ARCH-V8M-026, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The part of the architecture layer that executes on the processor only.
//!
//! One trap entry serves the supervisor call and each device interrupt, at one priority, so entries
//! do not nest (SPH-ARCH-V8M-011). It saves the callee-saved registers and the process stack limit of the
//! interrupted context in kernel memory, calls `sophron_trap`, and resumes the context that the shim
//! core selected with its own stack limit (SPH-ARCH-V8M-009). The fault entry, at a higher priority,
//! passes a fault of an unprivileged task to the trap entry, and calls `sophron_halt` for each other
//! fault and for each SecureFault. The kernel image defines both functions. Each address is Secure,
//! and no code enters Non-secure state (SPH-ARCH-V8M-001). The soft-float variant serves a core
//! without a floating-point unit, as CPU0 of the SSE-200 subsystem is, and no context of it holds
//! floating-point state. The hard-float variant also saves s16 to s31 of a task that used the
//! floating-point unit, and clears the floating-point registers before it resumes a task that did
//! not (SPH-ARCH-V8M-016).
//!
//! The decisions are in the host-tested functions of the crate: the trap of an exception number,
//! the region encoding and the first frame. This file holds register access and the entries only.

#[cfg(target_abi = "eabihf")]
use crate::access::FPCCR_VALUE;
use crate::access::{
    CPACR_VALUE, EARLIER_STATE, ID_PFR1_SECURITY, ITNS_VALUE, NSACR_VALUE, NVIC_WORDS, SCR_VALUE,
    SHCSR_BUSFAULTPENDED, SHCSR_SVCALLPENDED, ccr_value, clear_pending_write, demcr_value,
};
#[cfg(target_abi = "eabihf")]
use crate::frame::EXC_RETURN_NO_FP;
use crate::frame::{BASIC_FRAME_WORDS, FIRST_FRAME_BYTES, SavedContext, first_frame};
use crate::mpu::{
    CachePolicy, MAIR0, MpuRegion, accepts_pmsav8, encode_region_with, holds_region_with,
};
#[cfg(target_abi = "eabihf")]
use crate::registers::FPCCR;
use crate::registers::{
    AIRCR, AIRCR_SYSRESETREQ, CCR, CFSR, CPACR, CPUID, DEMCR, DFSR, FAULT_PRIORITY, ICSR, ICTR,
    ID_PFR1_ADDRESS, MPU_CTRL, MPU_ENABLE_PRIVDEFENA, MPU_MAIR0, MPU_RBAR, MPU_RLAR, MPU_RNR,
    MPU_TYPE, NSACR, NVIC_ICER, NVIC_ICPR, NVIC_IPR, NVIC_ISER, NVIC_ISPR, NVIC_ITNS, SAU_CTRL,
    SCR, SHCSR, SHCSR_ADDRESS, SHCSR_FAULTS_ENABLED, SHPR, SYST_CSR, TRAP_PRIORITY, VTOR,
};
use crate::trap::{EntryStatus, repend_after, trap_for};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use hs_sophron_register::RegisterArray;
use hs_sophron_shim_core::{Arch, Processor, SelfTestStep, Stack, Trap};
use hs_sophron_table::RegionEntry;
use hs_sophron_task::Start;
use hs_sophron_task::{CallWords, MAX_TASKS, ReturnWords, TaskIndex};

/// The number of device interrupt vectors of the vector table. ARMv8-M permits 480; an interrupt
/// number of the image table is one byte, so the layer serves the first 240.
const MAX_IRQS: usize = 240;
/// The index of the idle context in the context table (SPH-ARCH-V8M-012).
const IDLE: usize = MAX_TASKS;

/// A value that only the trap path reads and writes.
pub struct TrapCell<T>(UnsafeCell<T>);

// SAFETY: the trap entry is the only code that reaches the value. Each trap exception has one
// priority and the fault entry passes only faults of thread mode to it, so two accesses never
// overlap (SPH-ARCH-V8M-011).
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

/// The context that the trap entry saves into and resumes. The trap entry reads it as a plain
/// pointer; `AtomicPtr` has the same layout.
static CURRENT: AtomicPtr<SavedContext> = AtomicPtr::new(core::ptr::null_mut());

/// True after [`take_with`] gave the architecture layer.
static TAKEN: AtomicBool = AtomicBool::new(false);

/// The values that the hard-float trap entry loads into s0 to s31 before it resumes a context with
/// no floating-point frame (SPH-ARCH-V8M-016).
#[cfg(target_abi = "eabihf")]
static FP_ZEROS: [u32; 32] = [0; 32];

fn contexts() -> &'static mut [SavedContext; MAX_TASKS + 1] {
    // SAFETY: each caller is a method of `ArmV8m`, which only the shim core calls on the trap path,
    // and no caller keeps the reference. The trap entry reads the contexts only before and after
    // the shim core runs, so no other reference exists while this one lives.
    unsafe { &mut *CONTEXTS.as_ptr() }
}

fn context_pointer(index: usize) -> *mut SavedContext {
    CONTEXTS.as_ptr().cast::<SavedContext>().wrapping_add(index)
}

fn task_pointer(address: u32) -> *mut u8 {
    core::ptr::with_exposed_provenance_mut(usize::try_from(address).unwrap_or(0))
}

/// Writes a word of task memory at an address that the shim core checked.
fn write_task_word(address: u32, value: u32) {
    // SAFETY: the shim core checked that the word is in a writable region of the task, and aligned
    // (SPH-SHIM-010). No Rust reference points into task memory.
    unsafe { task_pointer(address).cast::<u32>().write_volatile(value) }
}

fn read_byte(address: u32) -> u8 {
    // SAFETY: the shim core checked that the byte is in a region of a task (SPH-SHIM-010), or it
    // reads the kernel image or a task code region that the image table names (SPH-SHIM-058).
    // Both are memory outside each Rust allocation whose read does not trap.
    unsafe { task_pointer(address).read_volatile() }
}

fn write_byte(address: u32, value: u8) {
    // SAFETY: the shim core checked that the byte is in a writable region of a task.
    unsafe { task_pointer(address).write_volatile(value) }
}

/// Writes priority byte `index` of the byte registers in `array`, which are in words of four.
fn write_priority(array: RegisterArray<u32>, index: u32, priority: u8) {
    let Ok(word) = usize::try_from(index >> 2) else {
        return;
    };
    let Some(register) = array.get(word) else {
        return;
    };
    let shift = (index & 3).saturating_mul(8);
    let mask = 0xFF_u32.checked_shl(shift).unwrap_or(0);
    let value = u32::from(priority).checked_shl(shift).unwrap_or(0);
    register.modify(mask, value);
}

/// Writes `value` to the word of an NVIC bank at `offset` bytes from its first register.
fn write_nvic(array: RegisterArray<u32>, offset: u32, value: u32) {
    let Ok(word) = usize::try_from(offset >> 2) else {
        return;
    };
    if let Some(register) = array.get(word) {
        register.write(value);
    }
}

/// The architecture layer for ARMv8-M with PMSAv8, in Secure state.
pub struct ArmV8m {
    /// The cache policy of task code (SPH-ARCH-V8M-019).
    policy: CachePolicy,
}

/// Gives the architecture layer one time, with task code not cached. A second call gives `None`.
pub fn take() -> Option<ArmV8m> {
    take_with(CachePolicy::NotCached)
}

/// Gives the architecture layer one time, with `policy` for each region that is normal memory,
/// executable and not writable (SPH-ARCH-V8M-019). A second call gives `None`.
pub fn take_with(policy: CachePolicy) -> Option<ArmV8m> {
    let taken = TAKEN.swap(true, Ordering::Relaxed);
    if taken {
        return None;
    }
    Some(ArmV8m { policy })
}

/// Replaces the processor state that earlier code left, makes every address and every interrupt
/// Secure, sets the coprocessor access of the variant, closes STIR to unprivileged code, sets the
/// exception priorities, enables the fault exceptions, and enables the memory protection unit with
/// the default memory map for privileged code only (SPH-ARCH-V8M-001, SPH-ARCH-V8M-006,
/// SPH-ARCH-V8M-011, SPH-ARCH-V8M-013, SPH-ARCH-V8M-014, SPH-ARCH-V8M-017, SPH-ARCH-V8M-018,
/// SPH-ARCH-V8M-020, SPH-ARCH-V8M-024, SPH-SHIM-071). Every device interrupt stays disabled and is not
/// pending.
pub fn configure() {
    replace_earlier_state();
    SAU_CTRL.write(0);
    for word in 0..NVIC_WORDS {
        write_nvic(NVIC_ITNS, word.saturating_mul(4), ITNS_VALUE);
    }
    // Each value replaces the value that earlier code left, so no read comes first.
    SCR.write(SCR_VALUE);
    CPACR.write(CPACR_VALUE);
    NSACR.write(NSACR_VALUE);
    #[cfg(target_abi = "eabihf")]
    FPCCR.write(FPCCR_VALUE);
    CCR.write(ccr_value(CCR.read()));
    // SHPR1 to SHPR3 hold the priority bytes of system handlers 4 to 15: MemManage, BusFault,
    // UsageFault and SecureFault are bytes 0 to 3, SVCall byte 7, PendSV byte 10 and SysTick byte 11.
    for fault in 0..4 {
        write_priority(SHPR, fault, FAULT_PRIORITY);
    }
    // The DebugMonitor, byte 8, takes a breakpoint of a task as a fault (SPH-SHIM-070).
    write_priority(SHPR, 8, FAULT_PRIORITY);
    write_priority(SHPR, 7, TRAP_PRIORITY);
    write_priority(SHPR, 10, TRAP_PRIORITY);
    write_priority(SHPR, 11, TRAP_PRIORITY);
    for irq in 0..irq_count() {
        write_priority(NVIC_IPR, irq, TRAP_PRIORITY);
    }
    // The debug events and the fault status that earlier code left would change the trap of the
    // first fault of a task (SPH-SHIM-070); each bit clears on a write of 1.
    DFSR.write(u32::MAX);
    CFSR.write(u32::MAX);
    if let Some(demcr) = demcr_value(DEMCR.read()) {
        DEMCR.write(demcr);
    }
    SHCSR.modify(0, SHCSR_FAULTS_ENABLED);
    MPU_MAIR0.write(MAIR0);
    MPU_CTRL.write(MPU_ENABLE_PRIVDEFENA);
}

/// Sets the vector table, the stack limits and the interrupt masks, stops the SysTick timer, and
/// clears each pending system exception and device interrupt, so that no value that earlier code
/// left applies (SPH-ARCH-V8M-014).
fn replace_earlier_state() {
    VTOR.write(vector_table());
    clear_interrupts();
    // SAFETY: each write sets a special register of the processor to a value that checks nothing
    // (MSPLIM, PSPLIM) or that opens the traps (BASEPRI, FAULTMASK, PRIMASK); none reads or writes
    // memory.
    unsafe {
        core::arch::asm!(
            "msr msplim, {limit}",
            "msr psplim, {limit}",
            "msr basepri, {basepri}",
            "msr faultmask, {faultmask}",
            "msr primask, {mask}",
            "isb",
            limit = in(reg) EARLIER_STATE.msplim,
            basepri = in(reg) EARLIER_STATE.basepri,
            faultmask = in(reg) EARLIER_STATE.faultmask,
            mask = in(reg) EARLIER_STATE.primask,
            options(nomem, nostack, preserves_flags),
        );
    }
}

/// Stops the SysTick timer, clears a pending SysTick, PendSV, SVCall and configurable fault, and
/// disables and clears each device interrupt (SPH-ARCH-V8M-014, SPH-ARCH-V8M-015).
fn clear_interrupts() {
    SYST_CSR.write(EARLIER_STATE.syst_csr);
    ICSR.write(EARLIER_STATE.icsr);
    SHCSR.modify(EARLIER_STATE.shcsr_pended, 0);
    for word in 0..NVIC_WORDS {
        let offset = word.saturating_mul(4);
        write_nvic(NVIC_ICER, offset, EARLIER_STATE.clear);
        write_nvic(NVIC_ICPR, offset, EARLIER_STATE.clear);
    }
    barrier();
}

/// The address of the vector table of the kernel image, which the linker script places at the base
/// of the kernel code.
fn vector_table() -> u32 {
    u32::try_from((&raw const VECTORS).addr()).unwrap_or(0)
}

fn irq_count() -> u32 {
    let groups = (ICTR.read() & 0xF).saturating_add(1);
    groups.saturating_mul(32).min(240)
}

/// Gives the trap of an exception number with the fault state of the entry (SPH-SHIM-070), and
/// discards a pending supervisor call of a task that faulted, so that no other context executes it.
/// The trap entry masked each fault and completed each memory access of the interrupted context
/// before it stored anything. An imprecise BusFault that is pending is cleared, and replaces the trap
/// with a memory access fault of the task, and the interrupt of a replaced trap is pending again, so
/// that its owner keeps its event. Each debug event is cleared, so that the next DebugMonitor sees its
/// own events only. No barrier comes before the read: a store of the trap path that fails then
/// reports its BusFault after the trap entry unmasks the faults, in handler mode, which halts.
pub fn trap_of(exception: u32, alarm_irq: u8) -> Trap {
    let status = EntryStatus::from_registers(CFSR.read(), DFSR.read());
    DFSR.write(status.dfsr);
    if status.imprecise {
        CFSR.write(crate::trap::CFSR_IMPRECISERR);
        SHCSR.modify(SHCSR_BUSFAULTPENDED, 0);
    }
    if let Some(irq) = repend_after(exception, status.imprecise) {
        let write = clear_pending_write(irq);
        write_nvic(NVIC_ISPR, write.offset, write.value);
    }
    let trap = trap_for(exception, status, alarm_irq);
    if let Trap::TaskFault(_) = trap {
        SHCSR.modify(SHCSR_SVCALLPENDED, 0);
    }
    trap
}

/// Makes the reset context the idle context, with its stack at `idle_stack_top`, and enters the
/// first trap. The kernel image boots the shim core in that trap (SPH-ARCH-V8M-012). `main_stack_top`
/// becomes the stack of each trap.
pub fn start(idle_stack_top: u32, main_stack_top: u32) -> ! {
    CURRENT.store(context_pointer(IDLE), Ordering::Relaxed);
    start_idle(idle_stack_top, main_stack_top)
}

/// Switches thread mode to the process stack, sets the main stack, makes the first supervisor
/// call, and then waits for interrupts: this is the idle context.
// SAFETY: the function is complete assembly; it changes the stack of thread mode before it uses a
// stack, and it never returns.
#[unsafe(naked)]
extern "C" fn start_idle(_idle_stack_top: u32, _main_stack_top: u32) -> ! {
    core::arch::naked_asm!(
        "msr psp, r0",
        "movs r0, #2",
        "msr control, r0",
        "isb",
        "msr msp, r1",
        "svc #0",
        "2:",
        "wfi",
        "b 2b",
    )
}

/// Completes each memory access and each change of a system register before the next instruction.
fn barrier() {
    // SAFETY: the barriers change no register or memory.
    unsafe { core::arch::asm!("dsb", "isb", options(nostack, preserves_flags)) }
}

/// The processor operations of ARMv8-M that a chip layer uses (SPH-ARCH-V8M-015, SPH-SHIM-047).
pub struct ArmV8mProcessor;

impl Processor for ArmV8mProcessor {
    fn use_kernel_vectors() {
        VTOR.write(vector_table());
        barrier();
    }

    /// The Cortex-M33 has no cache, so nothing is enabled.
    fn enable_caches() {}

    fn reset_system() -> ! {
        barrier();
        AIRCR.write(AIRCR_SYSRESETREQ);
        barrier();
        // HA-ALLOW(HA-BOUNDED-LOOP): the reset takes effect after the write; nothing follows it.
        loop {
            core::hint::spin_loop();
        }
    }

    /// Gives the other code the interrupt state of a reset and no stack limit (SPH-ARCH-V8M-015).
    /// Earlier code can have left device interrupts enabled or pending, and VTOR holds the kernel
    /// vector table, so each device interrupt and system exception is cleared, and BASEPRI and
    /// FAULTMASK are cleared, before PRIMASK, which the reset entry set.
    fn start_code(stack: u32, entry: u32) -> ! {
        clear_interrupts();
        // SAFETY: the other code takes the processor with its own stack and no stack limit; nothing
        // returns here, and no Rust value of the kernel is used after the branch. No device interrupt
        // is enabled when PRIMASK clears.
        unsafe {
            core::arch::asm!(
                "msr basepri, {zero}",
                "msr faultmask, {zero}",
                "msr msplim, {zero}",
                "cpsie i",
                "msr msp, {stack}",
                "isb",
                "bx {entry}",
                zero = in(reg) 0_u32,
                stack = in(reg) stack,
                entry = in(reg) entry,
                options(noreturn),
            );
        }
    }

    fn continue_on_stack(stack_top: u32, function: extern "C" fn(u32) -> !, argument: u32) -> ! {
        continue_with_stack(stack_top, function, argument)
    }

    /// Reads CPUID (SPH-PORT-099).
    fn identity() -> u32 {
        CPUID.read()
    }

    fn send_event() {
        // SAFETY: the barrier and the event change no register or memory.
        unsafe { core::arch::asm!("dsb", "sev", options(nostack, preserves_flags)) }
    }

    fn semihost(operation: u32, argument: u32) -> u32 {
        let result: u32;
        // SAFETY: `bkpt 0xab` traps to the debugger or the emulator, which reads r0 and r1 and writes
        // r0; the argument is a value or the address of memory that lives for the call.
        unsafe {
            core::arch::asm!(
                "bkpt 0xab",
                inout("r0") operation => result,
                in("r1") argument,
                options(nostack, preserves_flags),
            );
        }
        result
    }
}

/// Continues at `function` with `argument` and the main stack pointer at `stack_top`
/// (SPH-PORT-085).
// SAFETY: the function is complete assembly and does not return. It moves the argument to r0, sets
// the main stack pointer, and branches to the function, which does not return either. The sequence
// MSR MSP, ISB, BX marks the stack hand-off as the end of a call path.
#[unsafe(naked)]
extern "C" fn continue_with_stack(
    _stack_top: u32,
    _function: extern "C" fn(u32) -> !,
    _argument: u32,
) -> ! {
    core::arch::naked_asm!("mov r3, r0", "mov r0, r2", "msr msp, r3", "isb", "bx r1",)
}

/// Disables each interrupt. The halt path calls this before the safe state of the chip layer.
pub fn disable_interrupts() {
    // SAFETY: `cpsid i` sets PRIMASK and changes no register or memory.
    unsafe { core::arch::asm!("cpsid i", options(nomem, nostack, preserves_flags)) }
}

// SAFETY: the kernel image defines both functions with these signatures: `sophron_trap` handles one
// trap through the shim core, and `sophron_halt` commands the safe state and does not return.
unsafe extern "C" {
    safe fn sophron_trap(exception: u32);
    safe fn sophron_halt() -> !;
    safe fn sophron_reset() -> !;
    safe fn sophron_prepare_memory();
    /// The top of the main stack, which the linker script places in word 0 of the vector table.
    static __sophron_main_stack_top: u32;
}

/// The reset entry: the interrupt mask, the check of the Security Extension, the main stack of a
/// reset with no limit, the memory preparation of the chip layer, then the reset handler of the
/// kernel image (SPH-ARCH-V8M-022, SPH-ARCH-V8M-023, SPH-ARCH-V8M-025, SPH-PORT-095). Earlier code
/// can leave device interrupts enabled, a stack limit, another stack or the process stack, so the
/// entry masks the interrupts, writes MSPLIM with zero, loads MSP with the stack top of the vector
/// table and selects the main stack, as a reset does. A processor whose ID_PFR1 shows no Security
/// Extension stops in a loop before any other write, because no Secure register would then protect
/// anything (`has_security_extension` states the same decision for the host tests).
// SAFETY: the function is complete assembly and uses no stack. The check reads ID_PFR1, a register
// of the system control space, and writes only r0 and the flags. It writes MSPLIM with zero before MSP,
// so that no limit of earlier code faults the new stack, then MSP with the stack top that the linker
// script also places in word 0 of the vector table, and CONTROL with zero, then an ISB. The memory
// preparation uses no stack and keeps each callee-saved register, so the branch to the reset handler
// starts it as the processor would after a reset.
#[unsafe(naked)]
extern "C" fn reset_entry() -> ! {
    core::arch::naked_asm!(
        "cpsid i",
        "movw r0, #{id_pfr1_low}",
        "movt r0, #{id_pfr1_high}",
        "ldr r0, [r0]",
        "tst r0, #{security}",
        "bne 3f",
        "2:",
        "b 2b",
        "3:",
        "movs r0, #0",
        "msr msplim, r0",
        "movw r0, :lower16:{stack_top}",
        "movt r0, :upper16:{stack_top}",
        "msr msp, r0",
        "movs r0, #0",
        "msr control, r0",
        "isb",
        "bl {prepare}",
        "b {reset}",
        stack_top = sym __sophron_main_stack_top,
        prepare = sym sophron_prepare_memory,
        reset = sym sophron_reset,
        id_pfr1_low = const ID_PFR1_ADDRESS & 0xFFFF,
        id_pfr1_high = const ID_PFR1_ADDRESS >> 16,
        security = const ID_PFR1_SECURITY,
    )
}

/// The trap entry of the soft-float variant: the supervisor call and each device interrupt
/// (SPH-ARCH-V8M-003, SPH-ARCH-V8M-004).
// SAFETY: the function is complete assembly. It stores r4 to r11, the process stack pointer,
// CONTROL, the process stack limit and EXC_RETURN into the current context in the order of
// `SavedContext`, calls `sophron_trap` with the exception number on the 8-byte aligned main stack,
// and loads the context that is current after the call. It clears the stack limit before it loads
// the process stack pointer, so that the limit of the old context never applies to the stack
// pointer of the new one (SPH-ARCH-V8M-009). The core has no floating-point unit, so a context holds no
// floating-point register to save.
// The entry first masks each fault with PRIMASK and completes each memory access of the interrupted
// context, so that an imprecise BusFault of that context is pending before the entry stores
// anything; `trap_of` reads it (SPH-SHIM-070). The exit completes each access of the trap path
// before it unmasks the faults, so that a BusFault of the trap path is taken in handler mode.
#[cfg(not(target_abi = "eabihf"))]
#[unsafe(naked)]
extern "C" fn trap_entry() {
    core::arch::naked_asm!(
        "cpsid i",
        "dsb",
        "movw r12, :lower16:{current}",
        "movt r12, :upper16:{current}",
        "ldr r12, [r12]",
        "mrs r0, psp",
        "mrs r1, control",
        "mrs r2, psplim",
        "stmia r12!, {{r4-r11}}",
        "stmia r12!, {{r0, r1, r2, lr}}",
        "mrs r0, ipsr",
        "bl {trap}",
        "movw r12, :lower16:{current}",
        "movt r12, :upper16:{current}",
        "ldr r12, [r12]",
        "ldmia r12!, {{r4-r11}}",
        "ldmia r12!, {{r0, r1, r2, lr}}",
        "movs r3, #0",
        "msr psplim, r3",
        "msr psp, r0",
        "msr psplim, r2",
        "msr control, r1",
        "dsb",
        // The trap of the non-maskable interrupt halts when a BusFault of the trap is pending: it
        // cannot preempt the trap, and it would be taken in thread mode after the return.
        "mrs r12, ipsr",
        "cmp r12, #2",
        "bne 4f",
        "movw r12, :lower16:{shcsr}",
        "movt r12, :upper16:{shcsr}",
        "ldr r12, [r12]",
        "tst r12, #{busfault_pended}",
        "bne {halt}",
        "4:",
        "cpsie i",
        "isb",
        "bx lr",
        current = sym CURRENT,
        trap = sym sophron_trap,
        halt = sym sophron_halt,
        shcsr = const SHCSR_ADDRESS,
        busfault_pended = const SHCSR_BUSFAULTPENDED,
    )
}

/// The trap entry of the hard-float variant: the supervisor call and each device interrupt
/// (SPH-ARCH-V8M-003, SPH-ARCH-V8M-004, SPH-ARCH-V8M-016).
// SAFETY: the function is complete assembly. It is the soft-float trap entry with two additions. It
// stores s16 to s31 after EXC_RETURN in the current context when bit 4 of EXC_RETURN is zero, the
// order of `HardFloatContext`. Before it resumes a context, it loads s16 to s31 from that context
// when bit 4 of its EXC_RETURN is zero, and else loads zero into s0 to s31 and FPSCR from
// `FP_ZEROS`, so that a task never reads the floating-point registers of another task
// (SPH-ARCH-V8M-016). The processor stacked s0 to s15 and FPSCR of the interrupted task at the entry
// (SPH-ARCH-V8M-017), and unstacks those of the resumed task at the return. r3 holds the address of
// `FP_ZEROS`, because r0 to r2 hold the process stack pointer, CONTROL and the stack limit.
// The `.fpu` directive names the floating-point unit of the Cortex-M33: rustc assembles a naked
// function of `thumbv8m.main-none-eabihf` without the `fp-armv8d16sp` feature of the target, and the
// assembler then refuses each floating-point instruction.
#[cfg(target_abi = "eabihf")]
#[unsafe(naked)]
extern "C" fn trap_entry() {
    core::arch::naked_asm!(
        ".fpu fpv5-sp-d16",
        "cpsid i",
        "dsb",
        "movw r12, :lower16:{current}",
        "movt r12, :upper16:{current}",
        "ldr r12, [r12]",
        "mrs r0, psp",
        "mrs r1, control",
        "mrs r2, psplim",
        "stmia r12!, {{r4-r11}}",
        "stmia r12!, {{r0, r1, r2, lr}}",
        "tst lr, #{no_fp}",
        "it eq",
        "vstmiaeq r12, {{s16-s31}}",
        "mrs r0, ipsr",
        "bl {trap}",
        "movw r12, :lower16:{current}",
        "movt r12, :upper16:{current}",
        "ldr r12, [r12]",
        "ldmia r12!, {{r4-r11}}",
        "ldmia r12!, {{r0, r1, r2, lr}}",
        "tst lr, #{no_fp}",
        "bne 2f",
        "vldmia r12, {{s16-s31}}",
        "b 3f",
        "2:",
        "movw r3, :lower16:{zeros}",
        "movt r3, :upper16:{zeros}",
        "vldmia r3, {{s0-s31}}",
        "movs r3, #0",
        "vmsr fpscr, r3",
        "3:",
        "movs r3, #0",
        "msr psplim, r3",
        "msr psp, r0",
        "msr psplim, r2",
        "msr control, r1",
        "dsb",
        // The trap of the non-maskable interrupt halts when a BusFault of the trap is pending: it
        // cannot preempt the trap, and it would be taken in thread mode after the return.
        "mrs r12, ipsr",
        "cmp r12, #2",
        "bne 4f",
        "movw r12, :lower16:{shcsr}",
        "movt r12, :upper16:{shcsr}",
        "ldr r12, [r12]",
        "tst r12, #{busfault_pended}",
        "bne {halt}",
        "4:",
        "cpsie i",
        "isb",
        "bx lr",
        current = sym CURRENT,
        zeros = sym FP_ZEROS,
        trap = sym sophron_trap,
        no_fp = const EXC_RETURN_NO_FP,
        halt = sym sophron_halt,
        shcsr = const SHCSR_ADDRESS,
        busfault_pended = const SHCSR_BUSFAULTPENDED,
    )
}

/// The fault entry of MemManage, BusFault, UsageFault, the DebugMonitor and the non-maskable
/// interrupt (SPH-SHIM-070, SPH-ARCH-V8M-005, SPH-ARCH-V8M-010, SPH-ARCH-V8M-026). An exception of
/// an unprivileged task goes to the trap entry. An exception of handler mode or of the idle context
/// halts. SecureFault goes to the halt entry, not here.
// SAFETY: the function is complete assembly; it reads EXC_RETURN and CONTROL, changes no register
// that the trap entry saves, and branches to the trap entry or to `sophron_halt`.
#[unsafe(naked)]
extern "C" fn fault_entry() {
    core::arch::naked_asm!(
        "tst lr, #4",
        "beq 2f",
        "mrs r12, control",
        "tst r12, #1",
        "beq 2f",
        "b {trap_entry}",
        "2:",
        "b {halt}",
        trap_entry = sym trap_entry,
        halt = sym sophron_halt,
    )
}

/// The halt entry: HardFault, SecureFault and each exception that is not a trap
/// (SPH-ARCH-V8M-005).
extern "C" fn halt_entry() {
    sophron_halt()
}

/// An exception handler.
type Handler = extern "C" fn();

/// The exception vectors after the initial stack pointer, which the linker script of the kernel
/// image writes at the base of the table.
#[repr(C)]
pub struct Vectors {
    reset: extern "C" fn() -> !,
    system: [Handler; 14],
    irqs: [Handler; MAX_IRQS],
}

/// The exception vectors: the reset handler of the kernel image, the fault entry, the trap entry,
/// and the halt entry for each other exception.
// SAFETY: the linker script of the kernel image places this section directly after the initial
// stack pointer at the base of the vector table.
#[unsafe(link_section = ".sophron.vectors")]
#[used]
pub static VECTORS: Vectors = Vectors {
    reset: reset_entry,
    system: [
        fault_entry, // NMI: from a task to the trap entry, else the halt (SPH-ARCH-V8M-026)
        halt_entry,  // HardFault
        fault_entry, // MemManage
        fault_entry, // BusFault
        fault_entry, // UsageFault, which includes a stack limit violation
        halt_entry,  // SecureFault
        halt_entry,
        halt_entry,
        halt_entry,
        trap_entry,  // SVCall
        fault_entry, // DebugMonitor: a breakpoint of a task (SPH-SHIM-070)
        halt_entry,
        halt_entry, // PendSV
        halt_entry, // SysTick
    ],
    irqs: [trap_entry; MAX_IRQS],
};

impl Arch for ArmV8m {
    /// The read-back of the region registers, which the shim core runs with `read_back_regions`
    /// (SPH-SHIM-061).
    const SELF_TEST_STEPS: &'static [SelfTestStep] = &crate::selftest::SELF_TEST_STEPS;

    fn region_slots(&self) -> u8 {
        let slots = (MPU_TYPE.read() >> 8) & 0xFF;
        u8::try_from(slots).unwrap_or(0)
    }

    /// Accepts an image table whose regions obey the PMSAv8 rules (SPH-ARCH-V8M-006).
    fn accepts_region_rules(&self, mpu_flags: u8) -> bool {
        accepts_pmsav8(mpu_flags)
    }

    fn can_program(&self, region: &RegionEntry) -> bool {
        encode_region_with(region, self.policy).is_some()
    }

    /// Disables each slot before it changes, so that no slot holds a new base with an old limit
    /// (SPH-ARCH-V8M-006).
    fn program_regions(&mut self, regions: &[RegionEntry]) {
        for slot in 0..self.region_slots() {
            MPU_RNR.write(u32::from(slot));
            MPU_RLAR.write(0);
            let Some(region) = regions.get(usize::from(slot)) else {
                continue;
            };
            let Some(encoded) = encode_region_with(region, self.policy) else {
                continue;
            };
            MPU_RBAR.write(encoded.rbar);
            MPU_RLAR.write(encoded.rlar);
        }
    }

    /// Reads MPU_CTRL, MPU_MAIR0 and the RBAR and RLAR of each slot, and compares them with the
    /// values that [`Arch::program_regions`] and [`configure`] write (SPH-SHIM-059).
    fn read_back_regions(&mut self, regions: &[RegionEntry]) -> bool {
        let slots = self.region_slots();
        let fits = regions.len() <= usize::from(slots);
        let enabled = MPU_CTRL.read() == MPU_ENABLE_PRIVDEFENA;
        let attributes = MPU_MAIR0.read() == MAIR0;
        if !(fits && enabled && attributes) {
            return false;
        }
        for slot in 0..slots {
            MPU_RNR.write(u32::from(slot));
            let read = MpuRegion {
                rbar: MPU_RBAR.read(),
                rlar: MPU_RLAR.read(),
            };
            if !holds_region_with(regions.get(usize::from(slot)), self.policy, read) {
                return false;
            }
        }
        true
    }

    fn call_words(&self, task: TaskIndex) -> CallWords {
        let Some(context) = contexts().get(task.as_usize()) else {
            return [u32::MAX; 8];
        };
        context.r4_r11
    }

    fn write_result(&mut self, task: TaskIndex, words: &ReturnWords) {
        if let Some(context) = contexts().get_mut(task.as_usize()) {
            context.r4_r11 = *words;
        }
    }

    fn frame_bytes(&self) -> u32 {
        FIRST_FRAME_BYTES
    }

    /// Sets the process stack limit of the task to the base of its stack (SPH-ARCH-V8M-009).
    fn reset_context(&mut self, task: TaskIndex, entry: u32, stack: Stack, start: Start) {
        let Some(context) = contexts().get_mut(task.as_usize()) else {
            return;
        };
        *context = SavedContext::first(stack.base, stack.top);
        let mut address = context.psp;
        for word in first_frame(entry, start.word())
            .iter()
            .take(BASIC_FRAME_WORDS)
        {
            write_task_word(address, *word);
            address = address.saturating_add(4);
        }
    }

    fn select(&mut self, task: Option<TaskIndex>) {
        let mut index = IDLE;
        if let Some(task) = task {
            index = task.as_usize().min(IDLE);
        }
        CURRENT.store(context_pointer(index), Ordering::Relaxed);
    }

    fn set_irq(&mut self, irq: u8, enabled: bool) {
        let bank = if enabled { NVIC_ISER } else { NVIC_ICER };
        let word = u32::from(irq >> 5).saturating_mul(4);
        let bit = 1_u32.checked_shl(u32::from(irq & 31)).unwrap_or(0);
        write_nvic(bank, word, bit);
    }

    /// Writes the bit of `irq` to its NVIC_ICPR word (SPH-ARCH-V8M-021).
    fn clear_pending(&mut self, irq: u8) {
        let write = clear_pending_write(irq);
        write_nvic(NVIC_ICPR, write.offset, write.value);
    }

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
